//! Convert Wayland axis frames into menu steps without queueing old momentum.
use super::AxisScroll;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Wheel {
    pixels: f64,
    last_input: Option<Instant>,
    last_step: Option<(Instant, i32)>,
}

impl Wheel {
    pub fn step(&mut self, axis: AxisScroll, now: Instant) -> i32 {
        let steps = self.advance(axis.absolute, axis.discrete, now);
        if axis.stop {
            *self = Self::default();
        }
        steps
    }

    fn advance(&mut self, pixels: f64, discrete: i32, now: Instant) -> i32 {
        if discrete != 0 {
            // A real wheel may report both units. Count each notch exactly once.
            self.pixels = 0.0;
            self.last_input = Some(now);
            self.last_step = Some((now, discrete.signum()));
            return discrete;
        }
        if !pixels.is_finite() || pixels == 0.0 {
            return 0;
        }
        // Measure inactivity between samples, independently of the last
        // accepted menu step. Slow gestures can span many small samples.
        let last = self.last_input.replace(now);
        if last.is_some_and(|t| now.duration_since(t) > Duration::from_millis(250))
            || self.pixels * pixels < 0.0
        {
            self.pixels = 0.0;
        }
        self.pixels += pixels;
        const STEP_PX: f64 = 15.0;
        if self.pixels.abs() < STEP_PX {
            return 0;
        }
        let dir = self.pixels.signum() as i32;
        self.pixels %= STEP_PX;
        if let Some((at, prev)) = self.last_step {
            if prev == dir && now.duration_since(at) < Duration::from_millis(48) {
                return 0;
            }
        }
        self.last_step = Some((now, dir));
        dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_samples_accumulate_even_after_a_pause() {
        let mut wheel = Wheel::default();
        let t = Instant::now();
        for (ms, expected) in [
            (0, 0),
            (120, 0),
            (240, 1),
            (250, 0),
            (620, 0),
            (780, 0),
            (930, 1),
        ] {
            assert_eq!(
                wheel.advance(5.0, 0, t + Duration::from_millis(ms)),
                expected
            );
        }
    }

    #[test]
    fn partial_reversals_work_inside_the_cooldown() {
        let mut wheel = Wheel::default();
        let t = Instant::now();
        for (px, expected) in [(24.0, 1), (-7.0, 0), (-8.0, -1), (4.0, 0), (11.0, 1)] {
            assert_eq!(wheel.advance(px, 0, t), expected);
        }
    }

    #[test]
    fn momentum_does_not_replay_and_wheel_notches_are_immediate() {
        let mut wheel = Wheel::default();
        let t = Instant::now();
        assert_eq!(wheel.advance(180.0, 0, t), 1);
        assert_eq!(wheel.advance(120.0, 0, t), 0);
        let t = t + Duration::from_millis(60);
        assert_eq!(wheel.advance(1.0, 0, t), 0);
        assert_eq!(wheel.advance(30.0, 2, t), 2);
        assert_eq!(wheel.advance(-15.0, -1, t), -1);
    }

    #[test]
    fn stop_clears_a_partial_gesture() {
        let mut wheel = Wheel::default();
        let t = Instant::now();
        assert_eq!(wheel.advance(12.0, 0, t), 0);
        assert_eq!(
            wheel.step(
                AxisScroll {
                    absolute: 0.0,
                    discrete: 0,
                    stop: true
                },
                t
            ),
            0
        );
        assert_eq!(wheel.advance(4.0, 0, t), 0);
    }
}
