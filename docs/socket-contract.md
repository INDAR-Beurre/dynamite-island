# Control-socket contract (do not break)

`$XDG_RUNTIME_DIR/dynamite-rust.sock` — AF_UNIX **SOCK_DGRAM**, one word per
datagram. A separate live binary depends on these exact literals, so a fixer
must treat them as a frozen public API.

## Lock screen and power

* Both `lock` and `lockscreen` start the authenticated desktop locker. Never send them in panel benchmarks.
* `lock-preview` shows the visual preview for six seconds. `unlock` only dismisses that preview. It has no effect on the authenticated locker.
* `caffeine8-on` and `caffeine8-off` request a session-only lid and idle override. Read `$XDG_RUNTIME_DIR/dynamite-caffeine8.status` for `off`, `starting`, `on` or `unavailable`. `caffeine8-status` refreshes the file. The island releases its inhibitors on exit.

## Appearance

* `theme:<name>`, `accent:<#rrggbb|clear>` and `style:<id|next|previous>` change the look. From a shell: `dynamite-rust theme|accent|style VALUE`.
* `wallpaper:<file>` applies a wallpaper of the library by its file name, as if it was picked in the wallpaper menu. The name is looked up in the library and never used as a path. From a shell: `dynamite-rust wallpaper FILE`.
* `dynamite-rust render [--pill WxH] [--12h|--24h] pill:STYLE|menu:STYLE …` is not a socket word. It draws previews without a running island and writes, for each, a line `NAME WIDTH HEIGHT` and then premultiplied BGRA pixels at 2x to stdout.

## The external producer

`tools/dictation/` builds `static-dictation`, the dictation tool the user asked
to have "embedded nicely into the package". It is a **separate process** that
talks to the panel only through this socket. It now lives in `tools/dictation/`
in this repo; the old `~/.t3/scratch/…` path is gone and is **not** a fallback.

| literal | producer | note |
|---|---|---|
| `dictation_start` | `tools/dictation/src/main.rs:38` `dynamite_send("dictation_start")` | on hotkey press |
| `dictation_end` | `tools/dictation/src/main.rs:42` `dynamite_send("dictation_end")` | on release |
| `dictation_loading` | island shows an animated spinner while transcription is pending |
| `dictation_done` | island shows a green tick for 1.4 s, then collapses |
| `dictation_failed` | island shows a red cross for 1.4 s, then collapses |
| `dictation_bars:<v> <v> …` | `tools/dictation/src/main.rs:132` | **one datagram per microphone frame**, values formatted `{v:.3}`, space-separated |
| `collapsed` | `tools/dictation/src/pill/tsar.rs:129` | **DEAD CODE — not emitted by the shipped binary.** `src/main.rs:67` sets `pill = None` and `try_spawn()` is `#[cfg(test)]`-only; `grep -ac collapsed target/release/static-dictation` → 0. Kept in this table so nobody revives it by accident; the panel owns its own collapsed state. |

The bar payload is built as
`format!("dictation_bars:{}", sim.bars().iter().map(|v| format!("{v:.3}")).collect::<Vec<_>>().join(" "))`.

## Consequences for any performance work

1. **`dictation_bars:` arrives at microphone frame rate**, not at display rate.
   Redrawing the whole stage per datagram is the lag the user reported. The
   fix must coalesce to the display's frame callback, not drop the word.
2. The word list is **not** extensible unilaterally: renaming or reparsing
   these literals silently breaks dictation, which is a user-visible feature.
3. `DBG morph A -> B` stderr lines are also a contract — the stress harness's
   effect witness (`scripts/stress/stress.py`) reads them to time transitions.
   The per-packet `DBG socket word=` line is *not* a contract and should go.
