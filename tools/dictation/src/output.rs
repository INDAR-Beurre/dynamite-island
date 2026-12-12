//! output: deliver transcribed text (stdout + direct typing). No audio output.

use anyhow::{anyhow, Context, Result};
use std::io::Write;
use std::process::{Command, Stdio};

#[derive(Debug, PartialEq, Eq)]
enum Choice {
    WlType,
    Xdotool,
    None,
}

/// Pure decision for tests: which direct-typing path fits this session.
fn typing_target(wayland: bool, x11: bool) -> Choice {
    if wayland {
        Choice::WlType
    } else if x11 {
        Choice::Xdotool
    } else {
        Choice::None
    }
}

/// type text into the focused window + stdout
pub fn deliver(text: &str) -> Result<()> {
    writeln!(std::io::stdout().lock(), "{text}").context("writing transcription to stdout")?;

    let typed = flatten_newlines(text);

    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let x11 = std::env::var_os("DISPLAY").is_some();
    match typing_target(wayland, x11) {
        Choice::WlType => type_text("wtype", &["-d", "1", "-"], &typed),
        Choice::Xdotool => type_text(
            "xdotool",
            &["type", "--clearmodifiers", "--delay", "1", "--file", "-"],
            &typed,
        ),
        Choice::None => Err(anyhow!("typing unavailable: no Wayland or X11 display")),
    }
}

/// eprintln the error
pub fn error(msg: &str) {
    eprintln!("static-dictation: {msg}");
}

/// Newlines would be typed as Enter keypresses (submitting chat forms mid-dictation); flatten to spaces.
fn flatten_newlines(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

fn type_text(bin: &str, args: &[&str], text: &str) -> Result<()> {
    let seconds = (15 + text.chars().count().saturating_mul(20) / 1000).clamp(15, 600);
    let deadline = format!("{seconds}s");
    let mut child = Command::new("timeout")
        .args(["--signal=TERM", "--kill-after=2s", &deadline, bin])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("could not start {bin}"))?;
    let written = child
        .stdin
        .take()
        .context("typing process stdin unavailable")?
        .write_all(text.as_bytes());
    let result = child
        .wait_with_output()
        .with_context(|| format!("waiting for {bin}"))?;
    if !result.status.success() {
        return Err(anyhow!(
            "{bin} exited with {}: {}",
            result.status,
            String::from_utf8_lossy(&result.stderr).trim()
        ));
    }
    written.with_context(|| format!("sending text to {bin}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wayland_prefers_wtype() {
        assert_eq!(typing_target(true, true), Choice::WlType);
    }

    #[test]
    fn wayland_only() {
        assert_eq!(typing_target(true, false), Choice::WlType);
    }

    #[test]
    fn x11_falls_back_to_xdotool() {
        assert_eq!(typing_target(false, true), Choice::Xdotool);
    }

    #[test]
    fn no_display_is_none() {
        assert_eq!(typing_target(false, false), Choice::None);
    }

    #[test]
    fn newlines_become_spaces() {
        assert_eq!(flatten_newlines("hello\nworld"), "hello world");
        assert_eq!(flatten_newlines("line1\r\nline2"), "line1  line2");
        assert_eq!(flatten_newlines("a\rb\nc"), "a b c");
        assert_eq!(flatten_newlines("no newlines"), "no newlines");
        assert_eq!(flatten_newlines(""), "");
    }

    #[test]
    fn long_unicode_text_is_sent_without_argument_limits_or_truncation() {
        let text = "日本語 Straße café ".repeat(12_000);
        assert!(text.len() > 131_072);
        type_text("sh", &["-c", "cat >/dev/null"], &text).unwrap();
        assert_eq!(flatten_newlines(&text), text);
    }

    #[test]
    fn failed_keyboard_delivery_returns_the_actual_error() {
        let error = type_text(
            "sh",
            &[
                "-c",
                "cat >/dev/null; echo keyboard-unavailable >&2; exit 1",
            ],
            "hello",
        )
        .unwrap_err();
        assert!(error.to_string().contains("keyboard-unavailable"));
    }
}
