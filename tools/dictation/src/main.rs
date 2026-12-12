
mod bands;
mod capture;
mod config;
mod ctrl;
mod endpoint;
mod gemini;
mod hk;
mod output;
mod pill;
mod recovery;
mod transcription;
mod vad;

// H1 frame dump (see maybe_spawn call in main): dead weight unless the env
// flag is set — when it is not, the module's one function returns immediately.
mod dump;

use crossbeam_channel::unbounded;
use endpoint::Decision;
use hk::HotkeyEvent;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{atomic::Ordering, Arc};

/// The waveform is drawn by the Dynamite pill itself, not a second overlay.
fn dynamite_send(msg: &str) {
    let Some(rt) = std::env::var_os("XDG_RUNTIME_DIR") else {
        return;
    };
    let path = PathBuf::from(rt).join("dynamite-rust.sock");
    let _ = send_panel_message(&path, msg);
}

fn send_panel_message(path: &std::path::Path, msg: &str) -> std::io::Result<usize> {
    let sock = UnixDatagram::unbound()?;
    sock.set_nonblocking(true)?;
    sock.send_to(msg.as_bytes(), path)
}

fn dictation_show() {
    dynamite_send("dictation_start");
}

fn dictation_hide() {
    dynamite_send("dictation_end");
}
fn dictation_loading() {
    dynamite_send("dictation_loading");
}

/// ms of silence after speech before we finalize an utterance.
const SILENCE_MS: u32 = 700;
/// 30 ms frames @ 16 kHz.
const FRAME: usize = 480;
/// Keep ~300 ms of pre-voice audio so utterance starts aren't clipped.
const PRE_ROLL: usize = 4800;
const MIN_VOICE_FRAMES: u32 = 3;

fn worth_transcribing(voice_frames: u32, samples: usize) -> bool {
    voice_frames >= MIN_VOICE_FRAMES && samples > 0
}

fn acquire_instance_lock() -> std::io::Result<Option<std::fs::File>> {
    let directory = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::temp_dir().join(format!("static-dictation-{}", unsafe { libc::geteuid() }))
        });
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&directory)?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(directory.join("static-dictation.instance.lock"))?;
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(Some(file));
    }
    let error = std::io::Error::last_os_error();
    if error.kind() == std::io::ErrorKind::WouldBlock {
        Ok(None)
    } else {
        Err(error)
    }
}

fn main() {
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }

    let _instance_lock = match acquire_instance_lock() {
        Ok(Some(lock)) => lock,
        Ok(None) => {
            eprintln!("static-dictation: another instance is already running");
            return;
        }
        Err(error) => {
            eprintln!("static-dictation: cannot acquire instance lock: {error}");
            std::process::exit(1);
        }
    };

    let cfg = config::load();
    let (hk_tx, hk_rx) = unbounded::<HotkeyEvent>();
    let recording_flag = Arc::new(AtomicBool::new(false));
    let holding_flag = Arc::new(AtomicBool::new(false));
    let active_session = Arc::new(AtomicU64::new(0));
    let transcriber = transcription::spawn(cfg, holding_flag.clone(), active_session.clone());
    ctrl::spawn(hk_tx.clone(), recording_flag.clone());
    std::thread::spawn(move || {
        match hk::listen(hk_tx) {
            Err(e) => {
                eprintln!("hotkey listener failed: {e}");
                std::process::exit(1);
            }
            // stdin fallback hit EOF/"quit": hotkey source gone → shut down the whole process.
            Ok(()) => {
                use std::io::Write;
                let _ = std::io::stdout().flush();
                let _ = std::io::stderr().flush();
                std::process::exit(0);
            }
        }
    });

    println!("static-dictation v1 — Gemini Transcribe 1 — hold Super+D to dictate; release Super to transcribe");

    let audio = capture::start().expect("could not start microphone recovery thread");
    let mut vad = vad::Vad::new();
    let mut ep = endpoint::EndPointer::new(SILENCE_MS);
    let mut band_analyzer = bands::Analyzer::new();
    let mut sim = pill::vecmentor::Sim::new(pill::vecmentor::wave_params());
    let mut recording = false; // Super+D hold (or the control socket's toggle)
    let mut quiet_frames = 0;
    let mut hold_active = false; // true while the Super+D hold is active
    let mut session_id: u64 = 0;
    let mut chunks_queued_in_session = false;
    let mut voice_frames: u32 = 0;
    let mut utterance: Vec<f32> = Vec::new();
    let mut buf: Vec<f32> = Vec::new();

    // H1 harness hook: STATIC_DICTATION_DUMP_FRAMES=<dir> spawns a headless
    // frame dumper rendering the pill's real Sim+canvas pipeline offscreen,
    // writing a PNG every fixed 100 ms wall interval — beats grim's ~0.3
    // s/shot aliasing. Env unset → nothing starts; zero behavior change.
    dump::maybe_spawn();

    loop {
        // Move any new audio into the local buffer (non-blocking).
        while let Ok(chunk) = audio.try_recv() {
            buf.extend_from_slice(&chunk);
        }

        // Process whole 30 ms frames.
        while buf.len() >= FRAME {
            let frame: Vec<f32> = buf.drain(..FRAME).collect();
            if recording {
                let voice = vad.is_voice(&frame);
                if voice {
                    voice_frames += 1;
                }
                if !hold_active && voice_frames == 0 && utterance.len() > PRE_ROLL {
                    let excess = utterance.len() - PRE_ROLL;
                    utterance.drain(..excess);
                }
                utterance.extend_from_slice(&frame);
                let rms = (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt();
                let bands = band_analyzer.energies(&frame);
                let active = voice || rms >= 0.006;
                let level = if active { (rms * 25.0).min(2.0) } else { 0.0 };
                sim.push(level, &bands, active);
                let msg = format!(
                    "dictation_bars:{}",
                    sim.bars()
                        .iter()
                        .map(|v| format!("{v:.3}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                dynamite_send(&msg);
                quiet_frames = if voice { 0 } else { quiet_frames + 1 };
                if chunk_ready(utterance.len(), quiet_frames) {
                    if finalize(&transcriber, &mut utterance, &mut voice_frames, &mut ep, session_id) {
                        chunks_queued_in_session = true;
                    }
                    if !hold_active {
                        finish_recording(&transcriber, session_id);
                    }
                } else if !hold_active && ep.push(voice) == Decision::End {
                    let queued = finalize(&transcriber, &mut utterance, &mut voice_frames, &mut ep, session_id);
                    if queued {
                        chunks_queued_in_session = true;
                    }
                    finish_recording(&transcriber, session_id);
                    // Socket-driven toggle mode keeps going until the next toggle
                }
            } else {
                vad.observe_noise(&frame);
            }
        }

        // Hotkey events.
        while let Ok(ev) = hk_rx.try_recv() {
            match ev {
                HotkeyEvent::HoldStart => {
                    eprintln!("static-dictation: hold start (Super+D)");
                    hold_active = true;
                    holding_flag.store(true, Ordering::SeqCst);
                    if !recording {
                        session_id += 1;
                        active_session.store(session_id, Ordering::SeqCst);
                        chunks_queued_in_session = false;
                        ep = endpoint::EndPointer::new(SILENCE_MS);
                        voice_frames = 0;
                        audio.drop_backlog();
                        buf.clear();
                        utterance.clear();
                        sim = pill::vecmentor::Sim::new(pill::vecmentor::wave_params());
                        dictation_show();
                        recording = true;
                        recording_flag.store(true, Ordering::SeqCst);
                    }
                }
                HotkeyEvent::HoldEnd => {
                    eprintln!("static-dictation: hold end (Super+D)");
                    hold_active = false;
                    holding_flag.store(false, Ordering::SeqCst);
                    if recording {
                        recording = false;
                        recording_flag.store(false, Ordering::SeqCst);
                        utterance.append(&mut buf);
                        let queued = finalize(&transcriber, &mut utterance, &mut voice_frames, &mut ep, session_id);
                        finish_recording(&transcriber, session_id);
                        if !queued && !chunks_queued_in_session {
                            dictation_hide();
                        }
                    }
                }
                HotkeyEvent::Toggle => {
                    eprintln!(
                        "static-dictation: toggle event received (recording={} )",
                        recording
                    );
                    if recording {
                        recording = false;
                        hold_active = false;
                        holding_flag.store(false, Ordering::SeqCst);
                        recording_flag.store(false, Ordering::SeqCst);
                        utterance.append(&mut buf);
                        let queued = finalize(&transcriber, &mut utterance, &mut voice_frames, &mut ep, session_id);
                        finish_recording(&transcriber, session_id);
                        if !queued && !chunks_queued_in_session {
                            dictation_hide();
                        }
                    } else {
                        session_id += 1;
                        active_session.store(session_id, Ordering::SeqCst);
                        chunks_queued_in_session = false;
                        ep = endpoint::EndPointer::new(SILENCE_MS);
                        voice_frames = 0;
                        audio.drop_backlog();
                        buf.clear();
                        utterance.clear();
                        hold_active = false;
                        sim = pill::vecmentor::Sim::new(pill::vecmentor::wave_params());
                        dictation_show();
                        recording = true;
                        recording_flag.store(true, Ordering::SeqCst);
                    }
                }
            }
        }

        // Nothing to do: brief sleep instead of a busy loop.
        if buf.len() < FRAME && hk_rx.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

fn chunk_ready(samples: usize, quiet_frames: usize) -> bool {
    samples >= 16_000 * 55 || (samples >= 16_000 * 45 && quiet_frames >= 8)
}

fn finalize(
    transcriber: &crossbeam_channel::Sender<transcription::Job>,
    utterance: &mut Vec<f32>,
    voice_frames: &mut u32,
    ep: &mut endpoint::EndPointer,
    session: u64,
) -> bool {
    *ep = endpoint::EndPointer::new(SILENCE_MS);
    if !worth_transcribing(*voice_frames, utterance.len()) {
        eprintln!(
            "static-dictation: skipped {} ms of audio ({} voiced frames)",
            utterance.len() / 16,
            voice_frames
        );
        utterance.clear();
        *voice_frames = 0;
        return false;
    }
    eprintln!(
        "static-dictation: queued {} ms of audio",
        utterance.len() / 16
    );
    dictation_loading();
    if transcriber
        .send(transcription::Job::Audio {
            samples: std::mem::take(utterance),
            session,
        })
        .is_err()
    {
        output::error("transcription worker stopped; restarting dictation");
        std::process::exit(1);
    }
    *voice_frames = 0;
    true
}

fn finish_recording(transcriber: &crossbeam_channel::Sender<transcription::Job>, session: u64) {
    if transcriber.send(transcription::Job::Finish(session)).is_err() {
        output::error("transcription worker stopped; restarting dictation");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::worth_transcribing;

    #[test]
    fn long_speech_prefers_pauses_with_a_hard_upper_bound() {
        assert!(!super::chunk_ready(44 * 16000, 50));
        assert!(!super::chunk_ready(45 * 16000, 7));
        assert!(super::chunk_ready(45 * 16000, 8));
        assert!(super::chunk_ready(55 * 16000, 0));
    }

    #[test]
    #[ignore]
    fn synthetic_transcription() {
        let config = crate::config::load();
        let audio = std::fs::read(std::env::var("DICTATION_TEST_PCM").unwrap()).unwrap();
        let samples: Vec<f32> = audio.chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.0)
            .collect();
        let mut transcript = Vec::new();
        for chunk in samples.chunks(55 * 16000) {
            let text = crate::gemini::transcribe(&config.api_key, &config.endpoint, chunk).unwrap();
            assert!(!text.is_empty());
            transcript.push(text);
        }
        let text = transcript.join(" ").to_lowercase();
        println!("{} chunks, {} words", transcript.len(), text.split_whitespace().count());
        assert!(text.contains("morning") && text.contains("evening"));
    }

    #[test]
    fn full_animation_socket_never_blocks_audio_or_hotkeys() {
        let path =
            std::env::temp_dir().join(format!("dictation-panel-{}.sock", std::process::id()));
        let receiver = std::os::unix::net::UnixDatagram::bind(&path).unwrap();
        let mut full = false;
        for _ in 0..1024 {
            match super::send_panel_message(&path, "dictation_bars:0.5") {
                Ok(_) => {}
                Err(error) => {
                    assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
                    full = true;
                    break;
                }
            }
        }
        assert!(full);
        drop(receiver);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn room_noise_blips_are_not_transcribed() {
        // Measured on this host: 12 s of ambient mic yields at most 8 voiced
        // frames in a row, 11 total — well under a real utterance.
        assert!(!worth_transcribing(0, 4800));
        assert!(!worth_transcribing(2, 4800));
        assert!(!worth_transcribing(10, 0));
    }

    #[test]
    fn sustained_speech_is_transcribed() {
        // 3 s of spoken "hello this is a dictation test one two three" = 36 voiced frames.
        assert!(worth_transcribing(10, 4800));
        assert!(worth_transcribing(36, 48000));
        assert!(worth_transcribing(3, 1600));
    }
}
