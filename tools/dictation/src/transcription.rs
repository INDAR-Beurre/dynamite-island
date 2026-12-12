use crossbeam_channel::{unbounded, Sender};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub enum Job {
    Audio { samples: Vec<f32>, session: u64 },
    Finish(u64),
}

fn island_signal(word: &str) {
    use std::os::unix::net::UnixDatagram;
    let path = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/run/user/1000"))
        .join("dynamite-rust.sock");
    if let Ok(sock) = UnixDatagram::unbound() {
        let _ = sock.send_to(word.as_bytes(), path);
    }
}

fn spawn_worker(name: &'static str, job: impl FnOnce() + Send + 'static) {
    if let Err(error) = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
            crate::output::error(&format!("{name} stopped; restarting dictation"));
            std::process::exit(1);
        })
    {
        crate::output::error(&format!("could not start {name}: {error}"));
        std::process::exit(1);
    }
}

pub fn spawn(
    cfg: crate::config::Config,
    holding: Arc<AtomicBool>,
    active_session: Arc<AtomicU64>,
) -> Sender<Job> {
    let (sender, receiver) = unbounded::<Job>();
    let (completed, delivery) = unbounded::<(u64, crate::recovery::Recording)>();
    spawn_worker("dictation-transcription", move || {
        let mut recording: Option<(u64, crate::recovery::Recording)> = None;
        for job in receiver {
            match job {
                Job::Audio { samples, session } => {
                    let (_, current) = recording.get_or_insert_with(|| {
                        (session, crate::recovery::Recording::new())
                    });
                    current.save_audio(&samples);
                    match crate::gemini::transcribe(&cfg.api_key, &cfg.endpoint, &samples) {
                        Ok(text) => {
                            if !text.is_empty() {
                                current.append(&text);
                            }
                        }
                        Err(error) => current.fail(&format!("{error:#}")),
                    }
                }
                Job::Finish(session) => {
                    if let Some((rec_session, current)) = recording.take() {
                        let sid = if rec_session == 0 { session } else { rec_session };
                        if completed.send((sid, current)).is_err() {
                            crate::output::error("text delivery worker stopped; audio retained");
                            std::process::exit(1);
                        }
                    }
                }
            }
        }
    });
    spawn_worker("dictation-delivery", move || {
        for (session, mut recording) in delivery {
            let is_current = || {
                active_session.load(Ordering::SeqCst) == session && !holding.load(Ordering::SeqCst)
            };
            if recording.failed() {
                recording.report_failure();
                if is_current() {
                    island_signal("dictation_failed");
                }
                continue;
            }
            if recording.text().is_empty() {
                eprintln!("static-dictation: no speech recognized");
                recording.discard_empty();
                if is_current() {
                    island_signal("dictation_empty");
                }
                continue;
            }
            while holding.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(10));
            }
            match crate::output::deliver(recording.text()) {
                Ok(()) => {
                    recording.delivered();
                    if is_current() {
                        island_signal("dictation_done");
                    }
                }
                Err(error) => {
                    recording.fail(&format!("text delivery failed: {error:#}"));
                    recording.report_failure();
                    if is_current() {
                        island_signal("dictation_failed");
                    }
                }
            }
        }
    });
    sender
}
