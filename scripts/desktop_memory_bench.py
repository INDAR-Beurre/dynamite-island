#!/usr/bin/env python3
"""Reusable full-desktop memory & wakeup benchmark for Dynamite Island.

Reads /proc/PID/smaps_rollup (PSS, RSS, USS, SwapPSS) and /proc/PID/stat + status
for every persistent graphical desktop process on Artix / MangoWM.
"""
import argparse
import glob
import os
import time

CORE_KEYS = (
    "mango",
    "dynamite-rust",
    "dynamite_autost",
    "swaync",
    "mako",
    "dunst",
    "fnott",
    "swaybg",
    "swww",
    "awww",
    "wl-paste",
    "cliphist",
    "static-dictation",
    "dictation_supervisor",
    "swayidle",
    "idle.sh",
    "polkit-gnome",
    "xdg-desktop-portal",
)


def read_mem(pid):
    d = {}
    with open(f"/proc/{pid}/smaps_rollup") as f:
        for line in f:
            for k in ("Rss:", "Pss:", "Private_Clean:", "Private_Dirty:", "SwapPss:"):
                if line.startswith(k):
                    d[k[:-1]] = int(line.split()[1]) * 1024
    d["USS"] = d.get("Private_Clean", 0) + d.get("Private_Dirty", 0)
    return d


def read_cpu(pid):
    with open(f"/proc/{pid}/stat") as f:
        st = f.read().split()
    vol = nonvol = 0
    with open(f"/proc/{pid}/status") as f:
        for line in f:
            if line.startswith("voluntary_ctxt_switches:"):
                vol = int(line.split()[1])
            elif line.startswith("nonvoluntary_ctxt_switches:"):
                nonvol = int(line.split()[1])
    return int(st[13]) + int(st[14]), vol, nonvol


def find_core():
    out = []
    for p in sorted(glob.glob("/proc/[0-9]*"), key=lambda x: int(x.split("/")[-1])):
        try:
            comm = open(f"{p}/comm").read().strip()
            cmd = open(f"{p}/cmdline", "rb").read().replace(b"\x00", b" ").decode("utf-8", "replace").strip()
        except Exception:
            continue
        low = (comm + " " + cmd).lower()
        if any(k in low for k in CORE_KEYS):
            out.append((int(p.split("/")[-1]), comm))
    return out


def sample_once(verbose=True):
    procs = find_core()
    tot_pss = tot_rss = tot_uss = tot_sp = 0
    if verbose:
        print(f"{'PID':>6} {'Comm':<20} {'PSS':>10} {'RSS':>10} {'USS':>10} {'SwapPSS':>10}")
        print("-" * 72)
    for pid, comm in procs:
        try:
            m = read_mem(pid)
        except Exception:
            continue
        pss, rss, uss, sp = m.get("Pss", 0), m.get("Rss", 0), m.get("USS", 0), m.get("SwapPss", 0)
        tot_pss += pss
        tot_rss += rss
        tot_uss += uss
        tot_sp += sp
        if verbose:
            print(f"{pid:>6} {comm:<20} {pss/1e6:7.2f} MB {rss/1e6:7.2f} MB {uss/1e6:7.2f} MB {sp/1e6:7.2f} MB")
    if verbose:
        print("-" * 72)
        print(f"{'CORE':>6} {'(desktop stack)':<20} {tot_pss/1e6:7.2f} MB {tot_rss/1e6:7.2f} MB {tot_uss/1e6:7.2f} MB {tot_sp/1e6:7.2f} MB")
        print(f"Committed (PSS + SwapPSS): {(tot_pss + tot_sp)/1e6:.2f} MB")
        verdict = "PASS" if tot_pss < 100_000_000 else "FAIL"
        print(f"100 MB (100,000,000 B) PSS budget: {verdict}")
    return tot_pss, tot_rss, tot_uss, tot_sp


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--cpu-secs", type=float, default=5.0)
    ap.add_argument("--samples", type=int, default=1)
    ap.add_argument("--interval", type=float, default=5.0)
    args = ap.parse_args()

    for i in range(args.samples):
        if args.samples > 1:
            print(f"\n[sample {i+1}/{args.samples}]")
        sample_once(verbose=(i == 0 or i == args.samples - 1))
        if i + 1 < args.samples:
            time.sleep(args.interval)

    if args.cpu_secs > 0:
        procs = find_core()
        clk = os.sysconf("SC_CLK_TCK")
        t0 = time.monotonic()
        s0 = {}
        for pid, comm in procs:
            try:
                s0[pid] = (comm, *read_cpu(pid))
            except Exception:
                pass
        time.sleep(args.cpu_secs)
        dt = time.monotonic() - t0
        print(f"\nIdle CPU & context switches ({dt:.1f}s):")
        for pid in sorted(s0):
            try:
                comm, c0, v0, n0 = s0[pid]
                c1, v1, n1 = read_cpu(pid)
                print(f"  {pid:>6} {comm:<20} CPU={((c1-c0)/clk)/dt*100:5.2f}%  vol_sw/s={(v1-v0)/dt:6.1f}  nonvol/s={(n1-n0)/dt:5.1f}")
            except Exception:
                pass


if __name__ == "__main__":
    main()
