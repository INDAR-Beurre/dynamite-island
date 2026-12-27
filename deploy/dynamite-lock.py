#!/usr/bin/env python3
"""Dynamite background with Hyprlock's real session lock and PAM input.

--check and --prepare never lock or authenticate. --lock is deliberately explicit.
"""
import argparse
import ctypes
import fcntl
import json
import os
from pathlib import Path
import shutil
import signal
import stat
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
_BINARY_CANDIDATES = (
    ROOT / "target/release/dynamite-rust",
    ROOT / "dynamite-rust",
    HERE / "dynamite-rust",
)
BINARY = next((p for p in _BINARY_CANDIDATES if p.is_file()), _BINARY_CANDIDATES[0])
PAM = Path("/etc/pam.d/dynamite-lock")
PAM_SOURCE = (ROOT / "deploy/dynamite-lock.pam"
              if (ROOT / "deploy/dynamite-lock.pam").is_file()
              else HERE / "dynamite-lock.pam")


def check():
    if not BINARY.is_file() or not os.access(BINARY, os.X_OK):
        raise RuntimeError("build the panel first: cargo build --release --locked")
    if not shutil.which("hyprlock") or not shutil.which("mmsg"):
        raise RuntimeError("hyprlock and MangoWM's mmsg are required")
    if PAM.is_symlink() or not PAM.is_file():
        raise RuntimeError(f"install the dedicated PAM service: sudo install -o root -g root -m 644 {PAM_SOURCE} {PAM}")
    mode = PAM.stat()
    if mode.st_uid != 0 or mode.st_mode & (stat.S_IWGRP | stat.S_IWOTH):
        raise RuntimeError("the dedicated PAM service must be root-owned and not writable by other users")
    if PAM.read_bytes() != PAM_SOURCE.read_bytes():
        raise RuntimeError("the dedicated PAM service differs from deploy/dynamite-lock.pam; review it before locking")
    if not Path("/usr/lib/security/pam_howdy.so").is_file():
        raise RuntimeError("Howdy's PAM module is missing; install/configure Howdy first")
    try:
        ctypes.CDLL("/usr/lib/security/pam_howdy.so").pam_sm_authenticate
    except (OSError, AttributeError) as error:
        raise RuntimeError("Howdy's PAM module is unusable; repair its missing dependencies or authentication entry point") from error


def monitors():
    result = subprocess.run(["mmsg", "get", "all-monitors"], check=True,
                            capture_output=True, text=True, timeout=5)
    outputs = json.loads(result.stdout)["monitors"]
    outputs = [m for m in outputs if m.get("active") and m["width"] > 0 and m["height"] > 0]
    if not outputs:
        raise RuntimeError("no awake output; wake the monitor before locking")
    return outputs


def config_value(value):
    value = str(value)
    if any(c in value for c in "\n\r#$;{}"):
        raise ValueError("unsupported character in lock configuration path or output name")
    return value


def lock_settings():
    values = {
        "lock_dim": 52,
        "lock_clock_size": 196,
        "lock_show_date": True,
        "lock_show_hint": True,
        "clock_24h": True,
    }
    path = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "dynamite-rust/config.conf"
    try:
        for raw in path.read_text(encoding="utf-8").splitlines():
            line = raw.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            key, _, value = line.partition("=")
            key, value = key.strip(), value.strip()
            if key in ("lock_dim", "lock_clock_size"):
                try:
                    number = int(value)
                    values[key] = (min(88, max(0, number)) if key == "lock_dim"
                                   else min(280, max(112, number)))
                except ValueError:
                    pass
            elif key in ("lock_show_date", "lock_show_hint", "clock_24h"):
                values[key] = value in ("1", "true")
    except OSError:
        pass
    return values


def configuration(outputs, images, settings=None):
    settings = settings or lock_settings()
    sections = ["""general {
    hide_cursor = true
    ignore_empty_input = false
    immediate_render = true
    disable_screencopy = true
    fractional_scaling = 2
}
auth {
    pam {
        enabled = true
        module = dynamite-lock
    }
    fingerprint {
        enabled = false
    }
}
animations {
    enabled = false
}
"""]
    for output, image in zip(outputs, images):
        image = config_value(image)
        sections.append(f"""background {{
    monitor = {config_value(output['name'])}
    path = {image}
    blur_passes = 0
    noise = 0
    brightness = 1
    contrast = 1
    vibrancy = 0
    crossfade_time = 0
}}
""")
    for output in outputs:
        monitor = config_value(output["name"])
        h = output["height"]
        scale = h / 1002
        # Reserve space for AM/PM and keep the date below even the largest clock.
        width_factor = 3.9 if settings["clock_24h"] else 6.2
        clock_size = min(round(settings["lock_clock_size"] * scale),
                         round(output["width"] * 0.9 / width_factor))
        date_y = round(82 * scale - clock_size * 0.5 - 40 * scale)
        date_size = max(13, round(20 * scale))
        # Native Hyprlock labels stay crisp at every fractional scale and
        # never require a full-screen PNG to be regenerated every minute.
        time_var = "$TIME" if settings["clock_24h"] else "$TIME12"
        sections.append(f"""label {{
    monitor = {monitor}
    text = {time_var}
    font_size = {clock_size}
    font_family = Noto Sans
    color = rgba(255, 255, 255, 0.97)
    shadow_passes = 2
    shadow_size = {max(4, round(8 * scale))}
    shadow_color = rgba(0, 0, 0, 0.55)
    position = 0, {round(82 * scale)}
    halign = center
    valign = center
}}
""")
        if settings["lock_show_date"]:
            sections.append(f"""label {{
    monitor = {monitor}
    text = cmd[update:60000] date '+%A, %B %-d'
    font_size = {date_size}
    font_family = Noto Sans
    color = rgba(240, 243, 248, 0.88)
    shadow_passes = 1
    shadow_size = {max(3, round(5 * scale))}
    shadow_color = rgba(0, 0, 0, 0.50)
    position = 0, {date_y}
    halign = center
    valign = center
}}
""")
        placeholder = "Unlock Surface" if settings["lock_show_hint"] else ""
        sections.append(f"""input-field {{
    monitor = {monitor}
    size = {round(360 * scale)}, {round(56 * scale)}
    position = 0, {round(60 * scale)}
    halign = center
    valign = bottom
    outline_thickness = {max(1, round(1 * scale))}
    rounding = {round(28 * scale)}
    inner_color = rgba(14, 16, 20, 0.86)
    outer_color = rgba(245, 248, 255, 0.18)
    font_color = rgba(244, 246, 250, 0.94)
    dots_size = 0.22
    dots_spacing = 0.78
    dots_rounding = -1
    fade_on_empty = false
    placeholder_text = {placeholder}
    swap_font_color = false
    check_color = rgba(14, 16, 20, 0.86)
    check_text =
    fail_color = rgba(14, 16, 20, 0.86)
    fail_text = Try again
}}
""")
    return "\n".join(sections)


def render(outputs, images, dim):
    for output, image in zip(outputs, images):
        width = round(output["width"] * output["scale"])
        height = round(output["height"] * output["scale"])
        subprocess.run([str(BINARY), "--render-lock-background", str(image),
                        str(width), str(height), str(dim)], check=True, timeout=45)


def prepare(directory, outputs):
    images = [directory / f"background-{i}.png" for i in range(len(outputs))]
    prefs = lock_settings()
    settings = configuration(outputs, images, prefs)
    directory.mkdir(parents=True, mode=0o700)
    render(outputs, images, prefs["lock_dim"])
    config = directory / "hyprlock.conf"
    config.write_text(settings)
    return config, images


def run_lock(outputs):
    interrupted = False

    def defer_shutdown(_signum, _frame):
        nonlocal interrupted
        interrupted = True

    for signum in (signal.SIGHUP, signal.SIGINT, signal.SIGTERM):
        signal.signal(signum, defer_shutdown)

    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    with (runtime / "dynamite-lock.lock").open("a") as guard:
        try:
            fcntl.flock(guard, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise RuntimeError("Dynamite's locker is already running") from None
        with tempfile.TemporaryDirectory(prefix="dynamite-lock-", dir=runtime) as temp:
            config, images = prepare(Path(temp) / "rendered", outputs)
            if interrupted:
                return 1
            child = subprocess.Popen(["hyprlock", "--config", str(config), "--grace", "0"], start_new_session=True)
            # Never forward shutdown to a session-lock client. Keep its files
            # and the instance guard until Hyprlock completes authentication.
            try:
                while not interrupted:
                    try:
                        return child.wait(timeout=1)
                    except subprocess.TimeoutExpired:
                        pass
            finally:
                child.wait()
            return child.returncode


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true", help="check dependencies only; no authentication")
    mode.add_argument("--prepare", type=Path, metavar="NEW_DIRECTORY", help="render/configure only; never lock")
    mode.add_argument("--lock", action="store_true", help="lock this session; requires face or password authentication")
    args = parser.parse_args()
    try:
        check()
    except (OSError, RuntimeError) as error:
        if not args.lock or not shutil.which("swaylock"):
            raise
        print(f"dynamite-lock: {error}. Using the password locker.", file=sys.stderr)
        os.execlp("swaylock", "swaylock", "-f", "-c", "000000")
    if args.check:
        print("Dynamite lock dependencies ready. Face and password still require an attended test.")
        return 0
    outputs = monitors()
    if args.prepare:
        config, _ = prepare(args.prepare.resolve(), outputs)
        print(config)
        return 0
    return run_lock(outputs)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, RuntimeError, subprocess.SubprocessError) as error:
        print(f"dynamite-lock: {error}", file=sys.stderr)
        sys.exit(1)
