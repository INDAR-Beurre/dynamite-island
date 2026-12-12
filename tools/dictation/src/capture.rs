//! capture: default input device → 16k mono f32 chunks over a channel.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{bounded, Receiver, Sender, TryRecvError, TrySendError};

/// Start default input device; returns a handle yielding f32 chunks @ 16k mono.
pub fn start() -> Result<AudioIn> {
    let (tx, rx) = bounded::<Vec<f32>>(256);
    let capture_rx = rx.clone();
    std::thread::Builder::new()
        .name("dictation-capture".into())
        .spawn(move || loop {
            let progress = Arc::new(AtomicBool::new(false));
            let (errors, error_rx) = bounded(1);
            match open_stream(tx.clone(), capture_rx.clone(), progress.clone(), errors) {
                Ok(stream) => {
                    eprintln!("capture: microphone connected");
                    loop {
                        match error_rx.recv_timeout(Duration::from_secs(3)) {
                            Ok(error) => {
                                eprintln!("capture: {error}; reconnecting microphone");
                                break;
                            }
                            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                                if !progress.swap(false, Ordering::Relaxed) {
                                    eprintln!(
                                        "capture: no audio for 3 seconds; reconnecting microphone"
                                    );
                                    break;
                                }
                            }
                            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                    drop(stream);
                }
                Err(error) => eprintln!("capture: {error:#}; retrying microphone"),
            }
            std::thread::sleep(Duration::from_millis(500));
        })?;
    Ok(AudioIn { rx })
}

fn open_stream(
    cb_tx: Sender<Vec<f32>>,
    cb_rx: Receiver<Vec<f32>>,
    progress: Arc<AtomicBool>,
    errors: Sender<String>,
) -> Result<cpal::Stream> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .context("no default input device")?;

    // Prefer the device default config; fall back to any supported f32 config,
    // preferring 48000 then 44100, mono then stereo.
    let config: Option<cpal::SupportedStreamConfig> = match device.default_input_config() {
        Ok(c) if c.sample_format() == cpal::SampleFormat::F32 => Some(c),
        _ => {
            let mut candidates = device
                .supported_input_configs()
                .with_context(|| "querying supported input configs")?
                .filter(|c| c.sample_format() == cpal::SampleFormat::F32)
                .flat_map(|c| {
                    // expand to concrete rates we care about
                    [48000u32, 44100, 16000]
                        .iter()
                        .filter(|&&r| c.min_sample_rate().0 <= r && r <= c.max_sample_rate().0)
                        .map(move |&r| {
                            cpal::SupportedStreamConfig::new(
                                c.channels().min(2),
                                cpal::SampleRate(r),
                                *c.buffer_size(),
                                cpal::SampleFormat::F32,
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>();
            candidates.sort_by_key(|c| {
                let rate_pref = if c.sample_rate().0 == 48000 { 0 } else { 1 };
                (rate_pref, c.channels())
            });
            candidates.into_iter().next()
        }
    };
    let config = config.context("no f32 input stream config available")?;

    let native_rate = config.sample_rate().0;
    let channels = config.channels() as usize;
    let warned = AtomicBool::new(false);
    let err_cb = move |error: cpal::StreamError| {
        let _ = errors.try_send(error.to_string());
    };
    let mut resampler = Resampler::new();
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            &config.into(),
            move |data: &[f32], _: &cpal::InputCallbackInfo| {
                progress.store(true, Ordering::Relaxed);
                // first channel per frame
                let mono: Vec<f32> = if channels == 1 {
                    data.to_vec()
                } else {
                    data.chunks_exact(channels).map(|f| f[0]).collect()
                };
                // resample to 16k, carrying the tail across callbacks
                let chunk = resampler.push(&mono, native_rate);
                if chunk.is_empty() {
                    return;
                }
                // never block the audio callback: on a full queue drop the
                // oldest chunk and retry once, else drop the new chunk
                if let Err(TrySendError::Full(chunk)) = cb_tx.try_send(chunk) {
                    let _ = cb_rx.try_recv();
                    if let Err(TrySendError::Full(_)) = cb_tx.try_send(chunk) {
                        if !warned.swap(true, Ordering::Relaxed) {
                            eprintln!("capture: audio queue full, dropping audio");
                        }
                    }
                }
            },
            err_cb,
            None,
        ),
        _ => unreachable!("f32 config selected above"),
    };
    let stream = stream.context("building input stream")?;
    stream.play().context("starting input stream")?;
    Ok(stream)
}

/// Handle to the capture stream: bounded queue of 16k mono f32 chunks.
/// Clone: Receiver<Vec<f32>> is cloneable (crossbeam); the harness's frame
/// dump hook (main.rs) needs a handle clone. Motion agent's one-line bridge
/// so the shared checkout compiles during round-3 integration.
#[derive(Clone)]
pub struct AudioIn {
    rx: Receiver<Vec<f32>>,
}

impl AudioIn {
    /// Compat wrapper for main's `while let Ok(chunk) = audio.try_recv()` drain loop.
    pub fn try_recv(&self) -> Result<Vec<f32>, TryRecvError> {
        self.rx.try_recv()
    }

    /// Take every queued chunk into `buf`, leaving the queue empty.
    // shortcut: tests use it; main still on the try_recv compat loop — fine as-is
    #[cfg(test)]
    pub fn drain_into(&self, buf: &mut Vec<f32>) {
        while let Ok(chunk) = self.rx.try_recv() {
            buf.extend_from_slice(&chunk);
        }
    }

    /// Discard every queued chunk (audio captured while main was blocked in finalize).
    pub fn drop_backlog(&self) {
        while self.rx.try_recv().is_ok() {}
    }
}

/// Linear resampler that carries leftover tail samples across callback boundaries.
struct Resampler {
    carry: Vec<f32>,
    position: f64,
}

impl Resampler {
    fn new() -> Self {
        Self {
            carry: Vec::new(),
            position: 0.0,
        }
    }

    /// Resample one callback's worth of input; the dropped tail is kept for next call.
    fn push(&mut self, input: &[f32], from: u32) -> Vec<f32> {
        if from == 16000 || input.is_empty() {
            return input.to_vec();
        }
        let mut data = std::mem::take(&mut self.carry);
        data.extend_from_slice(input);
        if data.is_empty() {
            return data;
        }
        let ratio = from as f64 / 16000.0;
        let mut out = Vec::new();
        while self.position + 1.0 < data.len() as f64 {
            let anchor = self.position.floor() as usize;
            let fraction = (self.position - anchor as f64) as f32;
            out.push(data[anchor] + (data[anchor + 1] - data[anchor]) * fraction);
            self.position += ratio;
        }
        let consumed = (self.position.floor() as usize).min(data.len());
        self.position -= consumed as f64;
        self.carry = data[consumed..].to_vec();
        out
    }
}

/// Pure linear-interpolation resampler: `from` Hz → 16000 Hz.
#[cfg(test)]
fn resample(input: &[f32], from: u32) -> Vec<f32> {
    let to = 16000u32;
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let out_len = (input.len() as f64 / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let i0 = pos.floor() as usize;
        let i1 = (i0 + 1).min(input.len() - 1);
        let t = (pos - i0 as f64) as f32;
        out.push(input[i0] + (input[i1] - input[i0]) * t);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{resample, AudioIn, Resampler};
    use crossbeam_channel::bounded;

    #[test]
    fn sine_48k_to_16k_length() {
        // 1 second of 440 Hz sine at 48000 Hz
        let input: Vec<f32> = (0..48000)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48000.0).sin())
            .collect();
        let out = resample(&input, 48000);
        assert_eq!(out.len(), 16000);
    }

    #[test]
    fn dc_input_stays_constant() {
        let input = vec![0.25f32; 48000];
        let out = resample(&input, 48000);
        assert!(out.iter().all(|&s| s == 0.25));
        let last = *out.last().unwrap();
        assert!((last - 0.25).abs() < 1e-4);
    }

    #[test]
    fn empty_in_empty_out() {
        assert!(resample(&[], 44100).is_empty());
        assert!(resample(&[], 16000).is_empty());
    }

    #[test]
    fn drain_and_drop_backlog() {
        let (tx, rx) = bounded::<Vec<f32>>(256);
        let audio = AudioIn { rx };
        tx.send(vec![0.1; 10]).unwrap();
        tx.send(vec![0.2; 10]).unwrap();
        tx.send(vec![0.3; 10]).unwrap();
        let mut buf = Vec::new();
        audio.drain_into(&mut buf);
        assert_eq!(buf.len(), 30);
        tx.send(vec![1.0; 5]).unwrap();
        tx.send(vec![2.0; 5]).unwrap();
        audio.drop_backlog();
        assert!(audio.try_recv().is_err());
    }

    #[test]
    fn fractional_sample_position_survives_callback_boundaries() {
        let input: Vec<f32> = (0..44100).map(|index| (index as f32 * 0.1).sin()).collect();
        let expected = Resampler::new().push(&input, 44100);
        for chunk_size in [1, 127, 512, 1102] {
            let mut resampler = Resampler::new();
            let actual: Vec<f32> = input
                .chunks(chunk_size)
                .flat_map(|chunk| resampler.push(chunk, 44100))
                .collect();
            assert_eq!(actual.len(), expected.len());
            assert!(actual
                .iter()
                .zip(&expected)
                .all(|(actual, expected)| (actual - expected).abs() < 0.0001));
        }
    }
}
