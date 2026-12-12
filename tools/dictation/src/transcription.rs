use crossbeam_channel::{unbounded, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub enum Job {
    Audio(Vec<f32>),
    Finish,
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

pub fn spawn(cfg: crate::config::Config, holding: Arc<AtomicBool>) -> Sender<Job> {
    let (sender, receiver) = unbounded::<Job>();
    let (completed, delivery) = unbounded::<crate::recovery::Recording>();
    spawn_worker("dictation-transcription", move || {
        let mut recording = None;
        for job in receiver {
            match job {
                Job::Audio(samples) => {
                    let current = recording.get_or_insert_with(crate::recovery::Recording::new);
                    current.save_audio(&samples);
                    match crate::gemini::transcribe(&cfg.api_key, &cfg.endpoint, &samples) {
                        Ok(text) if !text.is_empty() => current.append(&text),
                        Ok(_) => current.fail("empty transcription after retries"),
                        Err(error) => current.fail(&format!("{error:#}")),
                    }
                }
                Job::Finish => {
                    if let Some(current) = recording.take() {
                        if completed.send(current).is_err() {
                            crate::output::error("text delivery worker stopped; audio retained");
                            std::process::exit(1);
                        }
                    }
                }
            }
        }
    });
    spawn_worker("dictation-delivery", move || {
        for mut recording in delivery {
            if recording.failed() {
                recording.report_failure();
                continue;
            }
            while holding.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(10));
            }
            match crate::output::deliver(recording.text()) {
                Ok(()) => recording.delivered(),
                Err(error) => {
                    recording.fail(&format!("text delivery failed: {error:#}"));
                    recording.report_failure();
                }
            }
        }
    });
    sender
}
