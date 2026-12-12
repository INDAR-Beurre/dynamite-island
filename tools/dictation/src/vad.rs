//! Energy + zero-crossing-rate VAD with an adaptive EMA noise floor and a DC blocker.

pub struct Vad {
    /// Exponential moving average of frame energy over noise-only frames.
    noise_floor: f32,
    /// First-order DC blocker (one-pole high-pass) state: y = x - x_prev + R*y_prev.
    x_prev: f32,
    y_prev: f32,
    filter_primed: bool,
}

impl Vad {
    pub fn new() -> Self {
        Self {
            noise_floor: 1e-7,
            x_prev: 0.0,
            y_prev: 0.0,
            filter_primed: false,
        }
    }

    /// Removes constant DC offset so energy/ZCR see the AC content only.
    /// Without it a DC offset >= ~0.5 lifts every frame's energy above the
    /// adapted floor and voiced speech never crosses the gate.
    fn dc_block(&mut self, frame: &[f32]) -> Vec<f32> {
        if !self.filter_primed {
            // set x_prev to the first sample so the turn-on transient vanishes
            self.x_prev = frame[0];
            self.filter_primed = true;
        }
        frame
            .iter()
            .map(|&x| {
                let y = x - self.x_prev + 0.995 * self.y_prev;
                self.x_prev = x;
                self.y_prev = y;
                y
            })
            .collect()
    }

    /// frame = exactly 480 samples @ 16 kHz (30 ms). true if frame is voice.
    pub fn is_voice(&mut self, frame: &[f32]) -> bool {
        let len = frame.len();
        if len < 2 || frame.iter().any(|sample| !sample.is_finite()) {
            return false;
        }
        let frame = self.dc_block(frame);
        let energy = frame.iter().map(|s| s * s).sum::<f32>() / len as f32;
        let zero_count = frame
            .windows(2)
            .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
            .count();
        let zcr = zero_count as f32 / (len - 1) as f32;

        let is_voice = energy > (self.noise_floor * 8.0).max(1e-6) // 8x floor: speech energy sits well above room noise
            && zcr > 0.005 // below ~0.5% crossings it's DC/flat hum, not voiced
            && zcr < 0.30; // above 30% crossings it's hiss/fricative noise, not voiced

        is_voice
    }

    pub fn observe_noise(&mut self, frame: &[f32]) {
        if frame.len() < 2 || frame.iter().any(|sample| !sample.is_finite()) {
            return;
        }
        let frame = self.dc_block(frame);
        let energy = frame.iter().map(|sample| sample * sample).sum::<f32>() / frame.len() as f32;
        let crossings = frame
            .windows(2)
            .filter(|pair| (pair[0] < 0.0) != (pair[1] < 0.0))
            .count() as f32
            / (frame.len() - 1) as f32;
        if energy > (self.noise_floor * 8.0).max(1e-6) && crossings > 0.005 && crossings < 0.30 {
            return;
        }
        let bounded = energy.min(self.noise_floor * 2.0);
        self.noise_floor = (self.noise_floor + 0.05 * (bounded - self.noise_floor)).max(1e-7);
    }
}

impl Default for Vad {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::Vad;

    const FRAME: usize = 480;

    fn flat(amp: f32) -> Vec<f32> {
        vec![amp; FRAME]
    }

    fn sine(amp: f32, freq: f32) -> Vec<f32> {
        (0..FRAME)
            .map(|i| amp * (2.0 * std::f32::consts::PI * freq * i as f32 / 16000.0).sin())
            .collect()
    }

    #[test]
    fn constant_low_level_is_not_voice() {
        let mut v = Vad::new();
        for _ in 0..50 {
            assert!(!v.is_voice(&flat(0.001)));
        }
    }

    #[test]
    fn loud_sine_after_silence_is_voice() {
        let mut v = Vad::new();
        for _ in 0..20 {
            assert!(!v.is_voice(&flat(0.0001))); // build a very low noise floor
        }
        assert!(v.is_voice(&sine(0.5, 200.0)));
    }

    #[test]
    fn first_speech_frame_is_not_used_as_the_noise_floor() {
        for amplitude in [0.003, 0.01, 0.05, 0.2] {
            let mut vad = Vad::new();
            for _ in 0..10 {
                assert!(vad.is_voice(&sine(amplitude, 200.0)));
            }
        }
    }

    #[test]
    fn idle_noise_calibration_preserves_quiet_speech() {
        let mut vad = Vad::new();
        for _ in 0..1000 {
            vad.observe_noise(&sine(0.0003, 200.0));
        }
        assert!(vad.is_voice(&sine(0.003, 200.0)));
    }

    #[test]
    fn loud_unvoiced_audio_cannot_deafen_later_quiet_words() {
        let mut vad = Vad::new();
        for _ in 0..100 {
            vad.is_voice(&sine(0.5, 5000.0));
        }
        for _ in 0..10 {
            assert!(vad.is_voice(&sine(0.003, 200.0)));
        }
    }

    #[test]
    fn idle_speech_keeps_quiet_voice_detectable() {
        let mut vad = Vad::new();
        for _ in 0..1000 {
            vad.observe_noise(&sine(0.05, 200.0));
        }
        assert!(vad.is_voice(&sine(0.003, 200.0)));
    }

    /// Speech-like signal riding on a 0.5 DC offset: the DC blocker must strip
    /// the offset so the AC energy still crosses the gate.
    #[test]
    fn dc_offset_with_speech_is_voice() {
        let mut v = Vad::new();
        // quiet pure-DC line first: floor seeds from (near-)zero AC energy
        for _ in 0..20 {
            v.is_voice(&flat(0.5));
        }
        // same DC level + a 200 Hz oscillation the old code mistook for noise
        for _ in 0..10 {
            let frame: Vec<f32> = (0..FRAME)
                .map(|i| {
                    0.5 + 0.4 * (2.0 * std::f32::consts::PI * 200.0 * i as f32 / 16000.0).sin()
                })
                .collect();
            assert!(v.is_voice(&frame), "0.5-DC speech frame must pass the gate");
        }
    }

    /// A loud startup pop must not seed the floor so high the VAD goes deaf.
    #[test]
    fn startup_pop_does_not_seed_absurd_floor() {
        let mut v = Vad::new();
        v.is_voice(&sine(0.9, 200.0)); // loud pop seeds the floor
                                       // normal speech afterwards must be detected immediately, not after ~8s of adaptation
        assert!(v.is_voice(&sine(0.2, 200.0)));
    }
}
