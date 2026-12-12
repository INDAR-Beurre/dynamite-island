# static-dictation

Super-lightweight, always-on dictation for Linux. Hold-to-talk or toggle,
speech goes to Google's `gemini-transcribe-1`, and the transcription is typed
directly into the focused window. Pure Rust, no UI
by default.

## Build

```sh
cargo build --release
```

Requires Linux with evdev access to the keyboard devices and a
`/dev/uinput` the user can write (the `input` group). Audio via PulseAudio/
PipeWire. `wtype` (Wayland) or `xdotool` (X11) delivers the typed text. GNU
coreutils `timeout` bounds keyboard and notification helpers.

## API key

```sh
mkdir -p ~/.config/static-dictation
chmod 700 ~/.config/static-dictation
read -rs -p 'Google AI Studio API key: ' GEMINI_KEY
printf '%s' "$GEMINI_KEY" > ~/.config/static-dictation/gemini_api_key
unset GEMINI_KEY
chmod 600 ~/.config/static-dictation/gemini_api_key
```

`GEMINI_API_KEY` in the environment overrides the file. Get a key from
[Google AI Studio](https://aistudio.google.com/api-keys). The old Groq key file
is not used. Gemini API usage has its own project quota and billing, separate
from a Google AI Pro subscription.

Audio is sent as inline WAV to the Gemini Interactions API with `store: false`,
so interactions are not retained for later retrieval. The default verbatim
mode keeps spoken text without enabling voice editing, speaker labels, or
timestamps in the inserted text.

## Run

```sh
./target/release/static-dictation
```

| Shortcut | Action |
|---|---|
| `Super+D` (hold Super, tap D) | Hold to talk — the only keyboard shortcut; release Super to transcribe |

The entire utterance stays open until Super is released (split into chunks at
55 s). The voice gate calibrates while idle and requires 90 ms of voiced audio,
so short and quiet phrases are retained without sending digital silence.
Transcription runs on a separate worker: another recording can start immediately
while earlier requests finish. Temporary connection failures, rate limits, server
errors, and empty responses are retried up to three attempts. A failed or stalled
microphone stream reconnects automatically.

Animation updates use nonblocking IPC so a busy panel cannot freeze audio or
hotkey handling. Both hold and toggle recordings are split at 55 seconds.
Hold-mode chunks are transcribed while capture continues, joined in order, and
delivered together after release. Keyboard output uses paced UTF-8 through stdin
without truncating long text. A stuck keyboard helper is terminated after a
length-adjusted deadline rather than blocking later recordings indefinitely.

Captured chunks are saved before their API requests in
`${XDG_STATE_HOME:-~/.local/state}/static-dictation/pending/`. Recovery directories
are private (0700) and their files are private (0600); writes use temporary files,
flushes, and atomic renames. Successfully delivered audio is removed. Failed
recordings retain their WAV chunks, completed text, and error, with a desktop
notification. The latest successful text is kept in `last-transcript.txt`.
Recovery text is never automatically typed into an unrelated window.

The supervisor at `scripts/dictation_supervisor.sh` starts the binary from this
package and holds a lock to avoid duplicate supervisors. The previous running
binary is retained as `target/release/static-dictation.previous` during recovery.
The supervisor falls back to it if the primary binary is missing or crashes
three times within ten seconds of starting, and backs off restarts to at most
one attempt every 30 seconds. An instance lock prevents a second copy from
replacing the control socket or competing for the keyboard. A crashed
transcription or delivery worker exits the process so the supervisor can recover.

Set `GEMINI_BASE_URL` to override the API origin for testing. The tool appends
`/v1beta/interactions` and always requests `gemini-transcribe-1`.

## QA tooling

- `python3 scripts/verify_reliability.py` — ten recordings through an isolated
  audio sink and a deliberately delayed local API. `--live` uses the configured
  Gemini account for ten synthetic spoken tests. Add `--reconnect` to destroy the
  test capture stream halfway through and verify automatic microphone recovery.
  Both modes verify text delivery through an isolated keyboard stub; neither
  types into windows or changes the default microphone.
- `cargo test --offline` — VAD startup, short utterances, resampling continuity,
  retry limits, authentication errors, and the existing hotkey/UI regressions.
- `scripts/verify_single_hotkey.sh` — end-to-end Super+D hold proof with a null
  audio sink.
- `scripts/make_clock_morph.py` — 60-frame design video of the clock-pill to
  waveform morph.
- `STATIC_DICTATION_DUMP_FRAMES=<dir>` / `STATIC_DICTATION_DUMP_SPEECH=1` —
  offscreen frame dump for motion/colour measurement (QA only).
- `critique/` — the design rounds, acceptance measurements, and proof docs.
