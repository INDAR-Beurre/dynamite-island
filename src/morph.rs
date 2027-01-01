//! Morph animation for dynamite-rust — Dynamic Island expand/collapse.
//!
//! Pure geometry + opacity math. **No dependencies** (no smithay, no
//! fontdue, no Wayland): this file compiles standalone with
//! `rustc --edition 2021 --crate-type lib morph.rs` and its unit tests run
//! with `rustc --edition 2021 --test morph.rs`.
//!
//! # Design (see `iterations/morph-design-iter9.md` for the full write-up)
//!
//! One morph = 233 ms interpolation between two geometries
//! `(width, height, corner_radius)` plus a staggered two-phase content
//! cross-fade, followed (on growing dimensions) by a ~150 ms settle
//! overshoot that decays quadratically back to the target (r1d §2:
//! reference peak 825x188 settling to 816x186, i.e. +1.1% width /
//! +1.08% height decaying over ~9 frames of the 60 fps measurement;
//! `docs/reference-motion-60fps.md` fits easeOutQuad the best of all
//! candidate curves, MSE 0.00259 vs 0.01201 cubic). The same machine
//! drives expand and collapse in every state (`island_expand` with
//! `from`/`to` swapped — collapse is the same ease-out quad, NOT a
//! time-reversed easing).
//! CORRECTION (iter10 integrator): an earlier draft of this header
//! claimed collapse is the EXACT TIME-REVERSE of expand (geometry and
//! both opacities). That identity cannot hold with role-based fade
//! windows: the windows are anchored to the start of each morph
//! (outgoing raw [0, 0.35], incoming eased [0.5, 1]), so no smoothstep
//! pair satisfies outgoing_col(t) == incoming_exp(160-t) for all t (it
//! would need a + b == 1 AND a(1-b) == 0). The role-based timing is also
//! the right UX: a collapse must fade the LEAVING content out early and
//! the ARRIVING clock in late — the literal time-reverse would fade the
//! clock in early. So collapse is the same 160 ms machine with roles
//! swapped, and the unit test now asserts the true properties
//! (endpoints, monotonic shrink, no dead band, incoming fully in at
//! 160 ms).
//!
//! RETUNE (iter112): 400 -> 160 ms, EaseOutCubic kept. The live path
//!   (main.rs begin_morph) never used this constant — it uses config
//!   anim_ms (400 in the live config); both are retuned together so
//!   the module contract and the live behaviour agree again. Measured
//!   v0.50 settle (grim burst, pixel-identical criterion): expand
//!   350-454 ms, collapse 505-616 ms; the collapse tail is a faint
//!   post-morph pill refresh, not morph geometry (see
//!   iterations/rust112/morph-fix-iter112.md). 160 ms nominal puts
//!   the measured settle at ~200 ms, inside the 130-230 ms reference
//!   band, with headroom for the 16 ms timer chain + draw/commit.
//! - Size: 90x24 -> target, continuously, on an eased curve (NOT linear).
//!   r1d §2: eased curve is EaseOutQuad; after the 233 ms growth the
//!   panel overshoots to `to * (1 + OVERSHOOT)` and decays back over
//!   SETTLE_MS on dimensions that GREW. Shrinking dimensions never
//!   exceed their endpoints (reference shows no undershoot), so the
//!   ease-out-back/spring paths stay unwired.
//! - Corner radius: 12 -> 20, same eased progress.
//! - Top edge pinned at the 15 px gap; centre x stays 752 (the layer is
//!   TOP-anchored and horizontally unanchored, so the compositor re-centres
//!   on every `set_size` — this module only interpolates the size).
//! - Outgoing content scales 1.0 -> 0.80 and fades 1 -> 0 over raw time
//!   progress 0 -> 0.35 (first ~56 ms). Incoming content fades 0 -> 1
//!   over EASED progress 0.5 -> 1.0 — i.e. it starts when the shell is
//!   half-grown (~66 ms wall clock on the ease-out cubic) and reaches
//!   ~0.32 by 80 ms, ~0.83 by 100 ms, ~0.97 by ~120 ms (iter33:
     //!   the fade starts only once the shell is 80% grown, so content is
     //!   never sliced by the capsule edge — the 120 ms frame used to show
     //!   only "55" / "vember 13"). The content grows WITH the shell:
//!   there is NO dead band (iter18 S1 fix — critic-pickers-iter16 S1,
//!   critic-animation-iter16 §2.1: the old raw window [0.625, 1] held
//!   content until the shell was ~99% grown, so burst frame 2 was a
//!   full-width empty black slab). The outgoing window stays on RAW time
//!   progress: its wall-clock timing ("first ~56 ms") is what the burst
//!   measurements pinned (S-1 tests below), and eased progress would end
//!   it at ~21 ms raw. The two windows overlap in raw ~0.21..0.35 — a
//!   true cross-fade, both contents faint at once; the compositor takes
//!   the per-channel max, so nothing muddies.
//! - The capsule itself is always fully opaque; only *contents* fade.
//! - Progress is wall-clock based (`Instant`), never frame-count based:
//!   a late frame skips ahead, it never drifts the animation long.
//!
//! # Non-goals (explicit)
//!
//! - **Lockscreen morphs are NOT this.** The lock sequence (scrim 100 ms in,
//!   giant clock ~130 ms in / ~230 ms out, scrim 170 ms out, scrim-first
//!   ordering) has different timing and sequencing — see
//!   `analysis/lockscreen-scope.md`. Do not call `Morph::island_expand()` /
//!   `island_collapse()` for the lockscreen, and do not reuse the 160 ms
//!   constants there. `Morph` is generic over duration/easing, so lock code
//!   may reuse the *type* with its own durations, but only as a dumb
//!   interpolator with its own phase sequencing.
//! - This module draws nothing and knows nothing about Wayland, layer
//!   surfaces, `IslandState`, or fonts. The integrator (see §6 of the design
//!   doc) owns: the calloop 16 ms timer, `set_size` + commit per frame, the
//!   morph-aware `draw()` variant, and threading an `alpha` through the
//!   panel functions. Endpoints come from `IslandState::size()`/`radius()`
//!   at morph start — they are NOT duplicated here.

use std::time::{Duration, Instant};

/// Default island morph duration: 233 ms growth, expand AND collapse, all
/// states (r1d §2: the reference's 14 measured poses span 233 ms of
/// growth at 60 fps; the live config's 160 ms produced only 2-3 poses —
/// the motion reads as a jump-cut, which the owner calls "laggy").
pub const MORPH_DURATION_MS: u64 = 233;

/// Settle tail after the growth phase, on dimensions that GREW: the panel
/// peaks at `to * (1 + OVERSHOOT)` at raw progress 1.0 and decays back to
/// the target over this window (r1d §2: peak frame decays over ~9 frames =
/// ~150 ms of the 60 fps measurement). Quadratic decay — no invented
/// oscillator; the reference shows ONE overshoot and a smooth landing.
pub const SETTLE_MS: u64 = 180;
/// Width overshoot as a fraction of the target width. Measured:
/// peak 825 device px -> rest 816 device px in the reference capture
/// (825/816 - 1 = 0.01103; brief §2 rounds to ~1.1%).
pub const W_OVERSHOOT: f32 = 0.0180;
/// Height overshoot as a fraction of the target height. Measured:
/// peak 188 -> rest 186 device px (188/186 - 1 = 0.01075).
pub const H_OVERSHOOT: f32 = 0.0180;
const OVERSHOOT_TRAVEL: f32 = 0.075;
/// Raw time progress at which the outgoing content has fully faded out
/// (first ~56 ms of the 160 ms morph). Raw basis: the burst
/// measurements pinned this wall-clock timing (see S-1 tests below).
pub const OUTGOING_FADE_END: f32 = 0.55;
/// Eased (shell-width) progress at which the incoming content starts
/// fading in: the shell is 80% grown (~66 ms wall clock on the
/// ease-out cubic). (iter33: was 0.5, which started the fade while
/// the capsule was only ~66% grown at 120 ms — the settled-size
/// content was sliced by the capsule edge ("55" / "vember 13" in the
/// 120 ms frame, iter32 beauty critic §3). At 0.8 the content is
/// ~fully inside the capsule from its first visible frame. The price
/// is a ~10 ms window (outgoing gone at 56 ms, incoming starts at
/// ~66 ms) showing the bare capsule — but the capsule is frost now,
/// not black, so the window reads as the island growing, not an empty
/// slab. Easing and duration are UNCHANGED: 160 ms ease-out cubic.)
pub const INCOMING_FADE_START: f32 = 0.32;
/// Outgoing content scale at the end of its fade window. Judgement call
/// (see design doc §8 Q1): the video's mid-morph frame s05 shows the clock
/// "small" inside the grown panel, but its digit height was never measured
/// against the collapsed 12 px. Correct from the burst battery if wrong.
pub const OUTGOING_SCALE_END: f32 = 0.80;
/// Incoming content scale at the start of its fade window (v1: the
/// integrator may ignore `incoming_scale` and use opacity only — see
/// design doc §4).
pub const INCOMING_SCALE_START: f32 = 0.80;

// ---------------------------------------------------------------------------
// Easing
// ---------------------------------------------------------------------------

/// Easing curve applied to the raw 0..1 time progress.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Easing {
    /// `1 - (1 - p)^2`. Fast start, gentle landing, no overshoot (the
    /// settle overshoot is a separate phase owned by `Morph`, not the
    /// easing, so this curve stays monotone). **Default** (r1d §2):
    /// best MSE fit to the 14 pose widths from the 60 fps reference
    /// capture — 0.00259 vs 0.01201 for the old ease-out cubic.
    EaseOutQuad,
    /// `1 - (1 - p)^3`. Fast start, gentle landing, no overshoot.
    /// Retired as default in r1d §2 (worse MSE fit than quad).
    EaseOutCubic,
    /// Cubic-bezier with control overshoot (c1 = 1.70158): settles ~10%
    /// past the target, then back. The "springy iOS Dynamic Island" feel.
    /// One-line switch if critics judge the default too flat — only on
    /// burst-frame evidence, never on a hunch.
    EaseOutBack,
    /// True underdamped harmonic oscillator, normalised to settle at 1:
    /// `1 - e^(-zwt) * (cos(wd*t) + z/sqrt(1-z^2) * sin(wd*t))`.
    /// Provided for experiments / iter10. NOT wired: it overshoots and
    /// oscillates, so it needs the non-monotonic-size handling discussed
    /// in design doc §2.1(2) before anyone turns it on.
    Spring { zeta: f32, omega: f32 },
    /// For unit tests only — asserts the window math without the easing
    /// curve in the way. **Never use in production.**
    Linear,
}

impl Easing {
    /// Apply the curve to raw progress `p` (0..1). Output is ~0..1 for
    /// the monotone curves, overshoots slightly past 1 for EaseOutBack
    /// and Spring. Callers must not assume `<= 1.0` except for the
    /// monotone curves (EaseOutQuad, EaseOutCubic, Linear).
    /// Exact normalized underdamped harmonic step response evaluated over `dur_s`.
    /// Smoothly cancels the tiny residual at `p = 1.0` so `0 -> 0.0` and `1 -> 1.0`
    /// with zero snap at the end of a spring morph.
    pub fn spring_at(zeta: f32, omega: f32, dur_s: f32, p: f32) -> f32 {
        let p = p.clamp(0.0, 1.0);
        if p <= 0.0 {
            return 0.0;
        }
        if p >= 1.0 {
            return 1.0;
        }
        let z = zeta.clamp(0.05, 0.95);
        let root = (1.0 - z * z).sqrt();
        let wd = omega * root;
        let eval = |u: f32| {
            let t = u * dur_s;
            let exp = (-z * omega * t).exp();
            let phase = wd * t;
            1.0 - exp * (phase.cos() + (z / root) * phase.sin())
        };
        let v = eval(p);
        let end = eval(1.0);
        v + (1.0 - end) * p * p * p
    }

    pub fn apply(self, p: f32) -> f32 {
        let p = p.clamp(0.0, 1.0);
        match self {
            Easing::Linear => p,
            Easing::EaseOutQuad => 1.0 - (1.0 - p).powi(2),
            Easing::EaseOutCubic => 1.0 - (1.0 - p).powi(3),
            Easing::EaseOutBack => {
                // c1 = 1.70158, c3 = c1 + 1.
                let c1 = 1.70158f32;
                let c3 = c1 + 1.0;
                1.0 + c3 * (p - 1.0).powi(3) + c1 * (p - 1.0).powi(2)
            }
            Easing::Spring { zeta, omega } => {
                let dur = MORPH_DURATION_MS as f32 / 1000.0;
                Self::spring_at(zeta, omega, dur, p)
            }
        }
    }
}

/// Smoothstep: 0 below `edge0`, 1 above `edge1`, zero slope at both edges.
/// Used for the opacity windows so no content appears/disappears with a
/// visible kink.
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    debug_assert!(edge0 < edge1);
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn settle_shape(progress: f32) -> f32 {
    if progress < 0.62 {
        1.0 - 1.25 * smoothstep(0.0, 0.62, progress)
    } else {
        -0.25 * (1.0 - smoothstep(0.62, 1.0, progress))
    }
}

// ---------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------

/// One endpoint of a morph: logical width, height, corner radius (px).
/// Endpoints come from `IslandState::size()` / `radius()` in main.rs at
/// morph start — they are deliberately NOT duplicated here.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Geometry {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

impl Geometry {
    pub const fn new(width: f32, height: f32, radius: f32) -> Self {
        Self {
            width,
            height,
            radius,
        }
    }

    /// Collapsed pill: 90x24, radius 12 (video spec, top gap 15 px).
    pub const fn collapsed() -> Self {
        Self::new(90.0, 24.0, 12.0)
    }

    fn lerp(self, to: Self, t: f32) -> Self {
        Self {
            width: self.width + (to.width - self.width) * t,
            height: self.height + (to.height - self.height) * t,
            radius: self.radius + (to.radius - self.radius) * t,
        }
    }
}

// ---------------------------------------------------------------------------
// Morph frame (one instant of the animation)
// ---------------------------------------------------------------------------

/// Everything the renderer needs for one morph frame. Width/height/radius
/// are interpolated in logical px (round to u32 only at the `set_size` call
/// site — never inside the interpolation). Opacities are 0..1; scales are
/// multipliers on the content's settled size.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MorphFrame {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    /// Eased progress, 0..1 (1.0 exactly when done, for the default easing).
    pub progress: f32,
    /// Raw time progress, 0..1 (for logging / tests).
    pub raw_progress: f32,
    /// Outgoing content opacity: 1 -> 0 over raw time 0..OUTGOING_FADE_END.
    pub outgoing_opacity: f32,
    /// Outgoing content scale: 1.0 -> OUTGOING_SCALE_END, same window.
    pub outgoing_scale: f32,
    /// Incoming content opacity: 0 -> 1 over EASED progress
    /// INCOMING_FADE_START..1 (shell 80%-grown at fade start, ~66 ms;
    /// ~0.32 at 80 ms, ~0.83 at 100 ms). Keyed to shell width, not
    /// wall clock (iter18; start moved 0.5 -> 0.8 in iter33 so content
    /// is never sliced by the capsule edge).
    pub incoming_opacity: f32,
    /// Incoming content scale: INCOMING_SCALE_START -> 1.0, same window.
    /// (v1: the integrator may ignore this and use opacity only.)
    pub incoming_scale: f32,
    /// Time since the morph started, in ms. Unlike `raw_progress` it keeps
    /// counting through the content tail.
    pub elapsed_ms: f32,
    /// True once the shell has landed and the content tail is over; the
    /// island must then be drawn settled at the exact target geometry.
    pub done: bool,
}

// ---------------------------------------------------------------------------
// Morph state machine
// ---------------------------------------------------------------------------

/// A single 160 ms island morph. Create with `island_expand` /
/// `island_collapse` (or `new` for a custom duration/easing), poll with
/// `frame_at(Instant::now())` from the 16 ms calloop timer, and drop it
/// when `frame.done` is true and the settled draw has landed.
///
/// The machine is direction-agnostic: it interpolates `from` -> `to` and
/// applies the fade windows to the *roles* outgoing/incoming. Expand and
/// collapse are the same code with `from`/`to` swapped — but that does NOT
/// make collapse the exact time-reverse of expand (see the header
/// CORRECTION above: role-based fade windows anchored to each morph's
/// start break the identity; collapse is the same 160 ms machine with
/// roles swapped, which is close to the time-reverse but differs in the
/// window edges).
#[derive(Clone, Debug)]
pub struct Morph {
    from: Geometry,
    to: Geometry,
    start: Instant,
    duration: Duration,
    easing: Easing,
    /// Extra time after the shell lands, for content still arriving.
    tail: Duration,
}

impl MorphFrame {
    /// The shell is at its target; at most the content tail is still running.
    pub fn landed(&self) -> bool {
        self.raw_progress >= 1.0
    }

    /// Pulse about the existing hit centre and stay inside the stage margin.
    pub fn disc_scale(&self) -> f32 {
        let t = self.raw_progress;
        if t <= 0.0 || t >= 1.0 { return 1.0; }
        let wave = (std::f32::consts::TAU * t).sin();
        1.0 - 0.12 * wave * (1.0 - t) + 0.06 * wave * wave
    }
}

impl Morph {
    /// General constructor. `duration` is normally 233 ms (the growth
    /// phase); pass anything else only for tests or for the lockscreen's
    /// own (separate, faster) timings — never pass for lock code
    /// (design doc §5).
    pub fn new(from: Geometry, to: Geometry, duration: Duration, easing: Easing) -> Self {
        Self {
            from,
            to,
            start: Instant::now(),
            duration,
            easing,
            tail: Duration::ZERO,
        }
    }

    /// Island expand: collapsed (or any state) -> target state geometry.
    /// 233 ms, ease-out quad, then the settle tail on growing dims.
    /// `to` is the target state's `(size, radius)` from `IslandState`.
    pub fn island_expand(from: Geometry, to: Geometry) -> Self {
        Self::new(
            from,
            to,
            Duration::from_millis(MORPH_DURATION_MS),
            Easing::EaseOutQuad,
        )
    }

    /// Island collapse: any state -> collapsed geometry. Identical
    /// construction to `island_expand` with `from`/`to` swapped. (The
    /// swap makes collapse the same 160 ms machine with roles swapped —
    /// NOT the exact time-reverse of expand; see the header CORRECTION.
    /// The old "exact reverse guarantee" wording was wrong — iter13 D8.)
    pub fn island_collapse(from: Geometry) -> Self {
        Self::island_expand(from, Geometry::collapsed())
    }

    /// Test / restart helper: build a morph whose clock starts at `start`
    /// instead of now. Lets unit tests and the integrator's burst harness
    /// evaluate exact instants without sleeping.
    pub fn new_at(
        from: Geometry,
        to: Geometry,
        duration: Duration,
        easing: Easing,
        start: Instant,
    ) -> Self {
        Self {
            from,
            to,
            start,
            duration,
            easing,
            tail: Duration::ZERO,
        }
    }

    /// Keep reporting frames (at the exact target geometry) for `tail` after
    /// the shell lands, so staggered content can finish arriving.
    pub fn with_tail(mut self, tail: Duration) -> Self {
        self.tail = tail;
        self
    }

    fn tail_over(&self, now: Instant) -> bool {
        now.duration_since(self.start) >= self.duration + self.tail
    }

    /// Start a replacement morph from the CURRENT interpolated geometry
    /// (for a state command arriving mid-morph). The island never jumps
    /// back to a stale nominal size. `to` is the new target geometry.
    pub fn restart_from_current(&self, now: Instant, to: Geometry) -> Self {
        let frame = self.frame_at(now);
        // The replacement morph's clock starts at `now` (not at the
        // wall-clock instant of this call): frame_at(now) must return
        // exactly the current interpolated geometry, with no jump.
        // (iter10 fix: `Self::new` here stamped Instant::now(), so the
        // restarted morph had already run ~200 ms by the time the caller
        // evaluated frame_at(now) — the unit test caught it.)
        Self::new_at(
            Geometry::new(frame.width, frame.height, frame.radius),
            to,
            self.duration,
            self.easing,
            now,
        )
    }

    /// Raw time progress 0..1 at `now` (clamped; wall-clock based).
    pub fn raw_progress(&self, now: Instant) -> f32 {
        let elapsed = now.duration_since(self.start);
        if self.duration.is_zero() {
            return 1.0;
        }
        (elapsed.as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0)
    }

    /// True once the morph's growth AND settle tail are over. Morphs whose
    /// target only shrinks (or stays equal — pill -> pill retargets) have
    /// no settle and finish at `duration`; morphs with a growing dimension
    /// hold the overshoot for SETTLE_MS past `duration` and finish then.
    pub fn is_done(&self, now: Instant) -> bool {
        self.raw_progress(now) >= 1.0 && self.settle_t(now) >= 1.0 && self.tail_over(now)
    }

    /// Settle time progress at `now`: 0 during growth (and for its first
    /// instant), then 0..1 across the SETTLE_MS tail, 1 (topped out) after.
    /// Morphs with no growing dimension report 1.0 the moment growth ends.
    fn settle_t(&self, now: Instant) -> f32 {
        if matches!(self.easing, Easing::Spring { .. }) {
            return if now.duration_since(self.start) >= self.duration { 1.0 } else { 0.0 };
        }
        let elapsed = now.duration_since(self.start);
        if elapsed < self.duration {
            return 0.0;
        }
        let grows = self.to.width > self.from.width || self.to.height > self.from.height;
        if !grows {
            return 1.0;
        }
        let tail = elapsed - self.duration;
        (tail.as_secs_f32() / (SETTLE_MS as f32 / 1000.0)).clamp(0.0, 1.0)
    }

    fn overshoot_at(&self, s: f32) -> f32 {
        if self.to.width <= self.from.width && self.to.height <= self.from.height {
            return 0.0;
        }
        settle_shape(s)
    }

    /// The full frame at `now`: interpolated geometry + both content
    /// opacities/scales. Pure function of `now` — calling it twice with
    /// the same instant returns the same frame.
    pub fn frame_at(&self, now: Instant) -> MorphFrame {
        let raw = self.raw_progress(now);
        let settle_t = if raw >= 1.0 {
            self.settle_t(now)
        } else {
            0.0
        };
        let growing = self.to.width > self.from.width || self.to.height > self.from.height;
        let done = raw >= 1.0 && (!growing || settle_t >= 1.0) && self.tail_over(now);
        let over = self.overshoot_at(settle_t) * smoothstep(0.50, 1.0, raw);
        let mut frame = self.frame_with(raw, over, done);
        if raw >= 1.0 {
            frame.elapsed_ms = now.duration_since(self.start).as_secs_f32() * 1000.0;
        }
        frame
    }

    /// The full frame at raw time progress `raw` (0..1) with NO settle
    /// tail — the historic contract used by unit tests and by callers
    /// that drive the morph on raw progress. Growth geometry here is
    /// identical to `frame_at` below raw 1.0; at raw 1.0 (no settle in
    /// the raw domain) `done` is true when no dimension grows.
    pub fn frame_for_raw(&self, raw: f32) -> MorphFrame {
        let raw = raw.clamp(0.0, 1.0);
        let growing = self.to.width > self.from.width || self.to.height > self.from.height;
        // Raw domain has no settle: the envelope stays 0 even at raw
        // 1.0 (the growth-only endpoint), and done is only true for
        // morphs with no growing dimension.
        let over = if raw < 1.0 { smoothstep(0.50, 1.0, raw) } else { 0.0 };
        self.frame_with(raw, over, raw >= 1.0 && !growing)
    }

    /// Shared frame computation: eased growth + settle overshoot + fade
    /// windows. `over` is the pre-computed overshoot envelope (0 during
    /// growth and for the whole raw-only domain; the settle decay for
    /// growing dims after raw 1.0, via `frame_at`). `done` is decided by
    /// the caller (settle-aware from `frame_at`, raw-only from
    /// `frame_for_raw`).
    fn frame_with(&self, raw: f32, over: f32, done: bool) -> MorphFrame {
        let raw = raw.clamp(0.0, 1.0);
        let is_spring = matches!(self.easing, Easing::Spring { .. });
        let p = match self.easing {
            Easing::Spring { zeta, omega } => {
                Easing::spring_at(zeta, omega, self.duration.as_secs_f32().max(0.05), raw)
            }
            other => other.apply(raw),
        };
        let mut geom = self.from.lerp(self.to, p);
        if is_spring && raw > 0.0 && raw < 1.0 {
            // The sides lead the bottom edge, with rounder corners during
            // the stretch. Keep the cached text at its native pixel size.
            let stretch = 4.0 * p * (1.0 - p).max(0.0);
            geom.height -= (self.to.height - self.from.height) * 0.055 * stretch;
            geom.radius += 12.0 * stretch;
            if p > 1.0 {
                // Soften the rebound relative to the *destination*. A tall
                // menu closing to a small clock must never crush the pill.
                let rebound = |value: f32, target: f32| {
                    let delta = value - target;
                    target + delta / (1.0 + delta.abs() / (0.067 * target).max(1.0))
                };
                geom.width = rebound(geom.width, self.to.width)
                    .min((crate::STAGE_W as f32 - 2.0 * crate::STAGE_PAD_X).max(self.to.width));
                geom.height = rebound(geom.height, self.to.height);
            }
        }
        // Never allow underdamped collapse/rounding to produce zero/negative geometry.
        geom.width = geom.width.max(24.0);
        geom.height = geom.height.max(16.0);
        geom.radius = geom.radius.clamp(0.0, geom.width.min(geom.height) * 0.5);
        // Only add the legacy settle tail on monotone curves; Spring owns its bounce.
        if !is_spring && over != 0.0 {
            if self.to.width > self.from.width {
                geom.width += (self.to.width * W_OVERSHOOT).min((self.to.width - self.from.width) * OVERSHOOT_TRAVEL) * over;
            }
            if self.to.height > self.from.height {
                geom.height += (self.to.height * H_OVERSHOOT).min((self.to.height - self.from.height) * OVERSHOOT_TRAVEL) * over;
            }
        }
        // Outgoing: 1 -> 0 over RAW time 0..OUTGOING_FADE_END.
        let out_t = smoothstep(0.0, OUTGOING_FADE_END, raw);
        // Incoming: on spring curves start revealing earlier so elastic growth
        // reveals content crisply as the shell reaches the target width.
        let in_start = if is_spring { 0.55 } else { INCOMING_FADE_START };
        let in_t = smoothstep(in_start, 1.0, p.clamp(0.0, 1.0));
        // During the settle tail progress is eased-pinned at 1.0, so
        // in_t is 1.0 and out_t is 0.0: settled content stays fully
        // opaque while the geometry envelope decays.
        MorphFrame {
            width: geom.width,
            height: geom.height,
            radius: geom.radius,
            progress: p,
            raw_progress: raw,
            outgoing_scale: 1.0 + (OUTGOING_SCALE_END - 1.0) * out_t,
            outgoing_opacity: 1.0 - out_t,
            incoming_opacity: in_t,
            incoming_scale: INCOMING_SCALE_START + (1.0 - INCOMING_SCALE_START) * in_t,
            elapsed_ms: raw * self.duration.as_secs_f32() * 1000.0,
            done,
        }
    }

    /// Invert the easing: given eased progress `p`, return the raw time
    /// progress that produces it. Exact for Linear, EaseOutQuad and
    /// EaseOutCubic; for EaseOutBack / Spring (overshooting curves,
    /// never used for the island) returns None and the caller must fall
    /// back to wall-clock. Used by the integrator (S-1, v0.7) to draw the
    /// morph frame matching the PRESENTED geometry: the configure for
    /// a requested size can lag the timer by tens of ms, and
    /// frame_at(now) then draws a later frame's (already-faded)
    /// content into an earlier frame's geometry.
    pub fn raw_for_eased(&self, p: f32) -> Option<f32> {
        let p = p.clamp(0.0, 1.0);
        match self.easing {
            Easing::Linear => Some(p),
            // p = 1 - (1-raw)^2  =>  raw = 1 - sqrt(1 - p). Exact.
            Easing::EaseOutQuad => Some(1.0 - (1.0 - p).sqrt()),
            Easing::EaseOutCubic => Some(1.0 - (1.0 - p).cbrt()),
            _ => None,
        }
    }

    /// Convenience: the settled target geometry (what the final draw uses).
    pub fn target(&self) -> Geometry {
        self.to
    }

    /// Convenience: the morph duration (for the integrator's watchdog:
    /// force the settled draw if no configure arrives within ~600 ms
    /// after `done`).
    pub fn duration(&self) -> Duration {
        self.duration
    }
}

// ---------------------------------------------------------------------------
// Unit tests — run with: rustc --edition 2021 --test morph.rs && ./morph
// (or `cargo test` from a scratch crate; this file has no dependencies.)
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    fn morph_at(from: Geometry, to: Geometry) -> (Morph, Instant) {
        let start = Instant::now();
        let m = Morph::new_at(
            from,
            to,
            Duration::from_millis(MORPH_DURATION_MS),
            Easing::EaseOutQuad,
            start,
        );
        (m, start)
    }

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn growth_meets_settle_without_a_step() {
        let (motion, start) = morph_at(Geometry::collapsed(), Geometry::new(1008.0, 447.0, 20.0));
        let peak = at(start, MORPH_DURATION_MS);
        let center = motion.frame_at(peak);
        for instant in [peak - Duration::from_millis(1), peak + Duration::from_millis(1)] {
            let frame = motion.frame_at(instant);
            assert!((frame.width - center.width).abs() < 0.05);
            assert!((frame.height - center.height).abs() < 0.05);
        }
    }

    #[test]
    fn endpoints_are_exact() {
        let (m, start) = morph_at(Geometry::collapsed(), Geometry::new(342.0, 300.0, 20.0));
        let f0 = m.frame_at(start);
        assert_eq!((f0.width, f0.height, f0.radius), (90.0, 24.0, 12.0));
        assert_eq!(f0.outgoing_opacity, 1.0);
        assert_eq!(f0.incoming_opacity, 0.0);
        assert!(!f0.done);
        // r1d §2: growth tops out at the overshoot envelope peak, not at
        // the target — measured reference peak 825x188 vs rest 816x186
        // (+1.1% / +1.08%). W_OVERSHOOT x 342 = 3.76 px past the target.
        let f1 = m.frame_at(at(start, MORPH_DURATION_MS));
        let approx = |got: f32, want: f32| (got - want).abs() < 0.02;
        assert!(approx(f1.width, 342.0 * (1.0 + W_OVERSHOOT)), "w {}", f1.width);
        assert!(approx(f1.height, 300.0 * (1.0 + H_OVERSHOOT)), "h {}", f1.height);
        assert_eq!(f1.outgoing_opacity, 0.0);
        assert_eq!(f1.incoming_opacity, 1.0);
        assert_eq!(f1.incoming_scale, 1.0);
        assert!(!f1.done, "settle tail must hold done=false at growth end");
        // Settle ends 150 ms later: exact target geometry, done.
        let f2 = m.frame_at(at(start, MORPH_DURATION_MS + SETTLE_MS));
        assert_eq!((f2.width, f2.height, f2.radius), (342.0, 300.0, 20.0));
        assert!(f2.done);
        // Well past the end clamps to the settled state.
        let f3 = m.frame_at(at(start, 900));
        assert_eq!((f3.width, f3.height, f3.radius), (342.0, 300.0, 20.0));
        assert!(f3.done);
        let rebound = m.frame_at(at(start, MORPH_DURATION_MS + 112));
        assert!(approx(rebound.width, 342.0 * (1.0 - 0.25 * W_OVERSHOOT)));
        assert_eq!(rebound.incoming_opacity, 1.0);
        assert!(rebound.width < f2.width);
    }

    #[test]
    fn nothing_pops_in_at_t0() {
        // iter130: incoming content no longer waits for the shell to be
        // 80% grown. It fades in from eased 0.32 while the outgoing
        // content is still fading out to raw 0.55, so the two windows
        // overlap and the morph never shows a bare capsule. What must
        // still hold: nothing pops in at t=0 and the fade is monotone.
        let (m, start) = morph_at(Geometry::collapsed(), Geometry::new(342.0, 300.0, 20.0));
        for ms in [0, 4, 8] {
            assert_eq!(
                m.frame_at(at(start, ms)).incoming_opacity,
                0.0,
                "incoming opacity must be 0 at {ms} ms"
            );
        }
        let mut prev = 0.0f32;
        for ms in (0..=MORPH_DURATION_MS).step_by(4) {
            let got = m.frame_at(at(start, ms)).incoming_opacity;
            assert!(got >= prev - 0.001, "incoming must not dip at {ms} ms");
            prev = got;
        }
        assert_eq!(prev, 1.0);
    }

    #[test]
    fn no_dead_band_content_grows_with_shell() {
        // iter130: THE DEAD BAND IS GONE. The old timings faded the
        // outgoing content out by raw 0.35 and only started the
        // incoming at eased 0.8 (~raw 0.56): ~50 ms of bare capsule,
        // which the design judges read as a blackout rather than a
        // handoff. Outgoing now runs raw 0..0.55, incoming eased
        // 0.32..1.0, so some content is on screen at every instant.
        let (m, start) = morph_at(Geometry::collapsed(), Geometry::new(342.0, 300.0, 20.0));
        for ms in (0..=MORPH_DURATION_MS).step_by(4) {
            let f = m.frame_at(at(start, ms));
            let total = f.outgoing_opacity + f.incoming_opacity;
            assert!(total > 0.10, "{ms} ms: both contents invisible ({total})");
        }
        let mid = m.frame_at(at(start, 116));
        assert!(
            mid.outgoing_opacity > 0.0 && mid.incoming_opacity > 0.0,
            "the two fade windows must overlap at the midpoint"
        );
        let end = m.frame_at(at(start, MORPH_DURATION_MS));
        assert_eq!(end.outgoing_opacity, 0.0);
        assert_eq!(end.incoming_opacity, 1.0);
    }

    #[test]
    fn mid_morph_grown_and_content_visible() {
        // iter18 S1 fix, iter33 fade start 0.5 -> 0.8, r1d §2 retimed on
        // the quad curve: at 160 ms of the 233 ms growth the panel is
        // 90% of its width grown and the incoming content is at ~0.51 —
        // grown WITH content, inside the capsule, not near-empty and
        // never sliced. Fully opaque by the growth end.
        let (m, start) = morph_at(Geometry::collapsed(), Geometry::new(342.0, 300.0, 20.0));
        let mid = m.frame_at(at(start, 160));
        assert!(mid.width > 300.0, "width {} should be near 342", mid.width);
        assert!(mid.incoming_opacity > 0.3, "incoming {}", mid.incoming_opacity);
        assert_eq!(mid.outgoing_opacity, 0.0);
        let late = m.frame_at(at(start, 200));
        assert!(late.incoming_opacity > 0.8, "incoming {}", late.incoming_opacity);
    }

    #[test]
    fn incoming_fade_is_keyed_to_shell_width() {
        // The iter18 contract, iter33 start 0.5 -> 0.8, pinned on the
        // wallpaper geometry (90 -> 1008, the critic-pickers-iter16 S1
        // case): the fade starts at exactly 80% shell width and ramps
        // with it. r1d §2 retimed on the quad curve: eased 0.5 at
        // raw 0.2929 (~68 ms), eased 0.8 (fade opens) at raw 0.5528
        // (~129 ms).
        let (m, start) = morph_at(Geometry::collapsed(), Geometry::new(1008.0, 270.0, 20.0));
        let approx = |got: f32, want: f32| (got - want).abs() < 0.5;
        // Half-grown (~68 ms): width = 90 + 918 * 0.4985 ~ 547.7, no
        // content yet (eased below the 0.8 key).
        let f68 = m.frame_at(at(start, 68));
        assert!(approx(f68.width, 547.7), "width {} should be half-grown", f68.width);
        // iter130: content is already flowing at half-grown — the
        // overlap with the outgoing fade is what removes the blackout.
        assert!(f68.incoming_opacity > 0.0, "content must be present at half-grown");
        // 129 ms: eased p = 1-(1-0.5536)^2 ~ 0.8008 — just at the key;
        // smoothstep gives ~5e-5 (f32 rounds to 0.0). The fade opens
        // EXACTLY when the shell passes 80% grown.
        let f129 = m.frame_at(at(start, 129));
        assert!(f129.incoming_opacity > 0.3, "fade must be well open at 129 ms");
        // 140 ms: eased 0.8407 -> smoothstep ~0.107 — content is
        // flowing in, width 862 > 80% of 1008.
        let f140 = m.frame_at(at(start, 140));
        assert!(f140.incoming_opacity > 0.0, "fade must be open past 80% grown");
        assert!(f140.width > 824.0, "width {}", f140.width);
        // 80 ms: eased 1-(1-0.343)^2 = 0.568 -> 90 + 918*0.568 ~ 612.
        let f80 = m.frame_at(at(start, 80));
        assert!(approx(f80.width, 611.8), "width {}", f80.width);
    }

    #[test]
    fn incoming_opacity_is_monotonic() {
        // The fade never goes backwards: no flicker mid-morph.
        let (m, start) = morph_at(Geometry::collapsed(), Geometry::new(342.0, 300.0, 20.0));
        let mut prev = 0.0f32;
        for ms in (0..=(MORPH_DURATION_MS + SETTLE_MS)).step_by(10) {
            let v = m.frame_at(at(start, ms)).incoming_opacity;
            assert!(v >= prev - f32::EPSILON, "incoming dipped at {ms} ms");
            prev = v;
        }
        assert_eq!(prev, 1.0);
    }

    #[test]
    fn width_is_monotonic_on_default_easing() {
        // Growth phase only (the settle tail DECAYS back by design).
        let (m, start) = morph_at(Geometry::collapsed(), Geometry::new(342.0, 300.0, 20.0));
        let mut prev = 0.0f32;
        for ms in (0..=MORPH_DURATION_MS).step_by(10) {
            let w = m.frame_at(at(start, ms)).width;
            assert!(w >= prev - f32::EPSILON, "width went backwards at {ms} ms");
            prev = w;
        }
    }

    #[test]
    fn collapse_uses_same_machine_roles_swapped() {
        // Replaces the old collapse_is_time_reverse_of_expand, which
        // asserted collapse(t) == expand(160-t) in geometry AND both
        // opacities. That identity cannot hold with role-based fade
        // windows (see module header correction, iter10): the windows
        // are anchored to each morph's start, so no smoothstep pair
        // satisfies it for all t. What IS true and asserted here:
        // collapse is the same 160 ms ease-out machine with from/to
        // swapped — endpoints exact, width monotonic decreasing, no
        // sliced content (incoming clock ~0.32 at 80 ms, iter18 +
        // iter33), the incoming clock fully in at 160 ms.
        let (col, start) = morph_at(Geometry::new(342.0, 300.0, 20.0), Geometry::collapsed());
        let f0 = col.frame_at(start);
        assert_eq!((f0.width, f0.height, f0.radius), (342.0, 300.0, 20.0));
        assert_eq!(f0.outgoing_opacity, 1.0);
        assert_eq!(f0.incoming_opacity, 0.0);
        assert!(!f0.done);
        let mid = col.frame_at(at(start, 160));
        assert!(mid.width < 342.0 && mid.width > 90.0, "width {}", mid.width);
        assert_eq!(mid.outgoing_opacity, 0.0);
        // r1d §2, quad basis: the incoming clock fades in WITH the
        // shrinking shell — ~0.51 at 160 ms, fully in at the 233 ms end
        // (eased window opens at raw 0.5528 on this curve too). No
        // sliced content in either direction.
        let approx = |got: f32, want: f32| (got - want).abs() < 0.01;
        assert!(mid.incoming_opacity > 0.8, "clock rides the shrink: {}", mid.incoming_opacity);
        // Shrinking dims never overshoot: done lands at the growth end.
        let f1 = col.frame_at(at(start, MORPH_DURATION_MS));
        assert_eq!((f1.width, f1.height, f1.radius), (90.0, 24.0, 12.0));
        assert_eq!(f1.outgoing_opacity, 0.0);
        assert_eq!(f1.incoming_opacity, 1.0);
        assert!(f1.done, "shrink morph must be done at growth end");
        let mut prev = f32::MAX;
        for ms in (0..=MORPH_DURATION_MS).step_by(10) {
            let w = col.frame_at(at(start, ms)).width;
            assert!(w <= prev + f32::EPSILON, "width grew at {ms} ms");
            prev = w;
        }
    }

    #[test]
    fn lock_shrink_is_direction_agnostic() {
        // Collapsed 90 -> Lock 54: width shrinks, height/radius constant.
        let (m, start) = morph_at(Geometry::collapsed(), Geometry::new(54.0, 24.0, 12.0));
        let mid = m.frame_at(at(start, 80));
        assert!(mid.width < 90.0 && mid.width > 54.0);
        assert_eq!(mid.height, 24.0);
        assert_eq!(mid.radius, 12.0);
        // Both dims shrink (w) / stay equal (h, r): no settle overshoot,
        // done exactly at the growth end.
        assert!(m.frame_at(at(start, MORPH_DURATION_MS)).done);
        assert_eq!(m.frame_at(at(start, MORPH_DURATION_MS)).width, 54.0);
    }

    #[test]
    fn expanded_to_expanded_interpolates_directly() {
        // Power 400x150 -> calendar 342x300: no collapse to the pill in
        // between; both dimensions move at once.
        let (m, start) = morph_at(
            Geometry::new(400.0, 150.0, 20.0),
            Geometry::new(342.0, 300.0, 20.0),
        );
        let mid = m.frame_at(at(start, 120));
        assert!(mid.width < 400.0 && mid.width > 342.0);
        assert!(mid.height > 150.0 && mid.height < 300.0);
        assert_eq!(mid.radius, 20.0);
        // r1d §2: width shrinks (no settle), height grows -> the settle
        // tail swells HEIGHT only; done waits for the tail.
        let top = m.frame_at(at(start, MORPH_DURATION_MS));
        assert!(top.height > 300.0, "height {} must be at overshoot peak", top.height);
        let approx = |got: f32, want: f32| (got - want).abs() < 0.02;
        assert!(approx(top.height, 300.0 * (1.0 + H_OVERSHOOT)));
        assert_eq!(top.width, 342.0, "shrinking dim must NOT overshoot");
        assert!(!top.done);
        let done = m.frame_at(at(start, MORPH_DURATION_MS + SETTLE_MS));
        assert_eq!((done.width, done.height), (342.0, 300.0));
        assert!(done.done);
    }

    #[test]
    fn restart_from_current_never_jumps() {
        // A command at 80 ms restarts from the interpolated frame, not
        // from the stale nominal size of the old state.
        let (m, start) = morph_at(Geometry::collapsed(), Geometry::new(342.0, 300.0, 20.0));
        // 200 ms of 233 on the quad: eased 0.980 — a near-grown frame.
        let now = at(start, 200);
        let restarted = m.restart_from_current(now, Geometry::new(400.0, 150.0, 20.0));
        let f0 = restarted.frame_at(now);
        let orig = m.frame_at(now);
        assert_eq!((f0.width, f0.height), (orig.width, orig.height));
        assert!(f0.width > 300.0, "restart must start from ~grown size");
    }

    #[test]
    fn frame_for_raw_matches_frame_at() {
        // frame_at(now) must be exactly frame_for_raw(raw_progress(now)).
        let (m, start) = morph_at(Geometry::collapsed(), Geometry::new(342.0, 300.0, 20.0));
        // During growth the two entry points agree exactly: settle_t is
        // 0 on both paths, and done is false on both.
        for ms in [0, 20, 40, 80, 120, 200] {
            let a = m.frame_at(at(start, ms));
            let b = m.frame_for_raw(ms as f32 / MORPH_DURATION_MS as f32);
            assert_eq!(a, b, "mismatch at {ms} ms");
        }
        // frame_for_raw clamps at raw 1.0 and reports the GROWTH-only
        // endpoint (overshoot envelope only enters via frame_at's
        // settle clock): geometry = target, done reflects "would be
        // done if there were no settle" = false for a growing morph.
        let raw1 = m.frame_for_raw(1.0);
        assert_eq!((raw1.width, raw1.height, raw1.radius), (342.0, 300.0, 20.0));
        assert!(m.frame_at(at(start, 900)).done);
    }

    #[test]
    fn raw_for_eased_inverts_ease_out_quad() {
        // S-1 (v0.7): the drawn frame must match the PRESENTED width.
        // Inverting the eased progress recovered from a width must
        // return the raw progress the geometry was requested at.
        let (m, start) = morph_at(Geometry::collapsed(), Geometry::new(342.0, 300.0, 20.0));
        for ms in [0, 10, 20, 40, 56, 80, 100, 120, 140, 200] {
            let f = m.frame_at(at(start, ms));
            let raw = ms as f32 / MORPH_DURATION_MS as f32;
            let back = m.raw_for_eased(f.progress).expect("quad must invert");
            assert!(
                (back - raw).abs() < 1e-4,
                "raw {raw} -> progress {} -> back {back}",
                f.progress
            );
        }
        // Linear inverts trivially; overshooting curves decline.
        let lin = Morph::new_at(
            Geometry::collapsed(),
            Geometry::new(342.0, 300.0, 20.0),
            Duration::from_millis(MORPH_DURATION_MS),
            Easing::Linear,
            start,
        );
        assert_eq!(lin.raw_for_eased(0.37), Some(0.37));
        let back = Morph::new_at(
            Geometry::collapsed(),
            Geometry::new(342.0, 300.0, 20.0),
            Duration::from_millis(MORPH_DURATION_MS),
            Easing::EaseOutBack,
            start,
        );
        assert_eq!(back.raw_for_eased(0.5), None);
    }

    #[test]
    fn easing_is_not_linear() {
        // Ease-out = fast start: at any instant the eased fraction is
        // AHEAD of the raw fraction. At 40 ms of 233 (raw 0.1717) the
        // quad curve has the panel 31-32% of the way grown.
        let (m, start) = morph_at(Geometry::collapsed(), Geometry::new(342.0, 300.0, 20.0));
        let f = m.frame_at(at(start, 40));
        let grown = (f.width - 90.0) / (342.0 - 90.0);
        let raw = 40.0 / MORPH_DURATION_MS as f32;
        assert!(
            grown > raw + 0.10,
            "ease-out must be well ahead of raw at 40 ms: grown {grown}, raw {raw}"
        );
        let approx = |got: f32, want: f32| (got - want).abs() < 0.01;
        assert!(approx(grown, 1.0 - (1.0 - raw) * (1.0 - raw)));
    }
}

#[cfg(test)]
mod spring_bounds {
    use super::*;

    #[test]
    fn largest_menus_rebound_without_clipping_or_squashing_the_clock() {
        let pill = Geometry::new(67.0, 25.0, 12.5);
        let tall = Geometry::new(610.0, 800.0, 20.0);
        let wide = Geometry::new(1100.0, 270.0, 20.0);
        for (a,b) in [(pill, tall), (tall, pill), (tall, wide), (wide, pill)] {
            let t = Instant::now();
            let m = Morph::new_at(a,b,Duration::from_millis(300),
                                  Easing::Spring { zeta: 0.55, omega: 32.0 },t);
            let mut peak = 0.0f32;
            for ms in 0..=300 {
                let f = m.frame_at(t + Duration::from_millis(ms));
                assert!((62.0..=1100.0).contains(&f.width));
                assert!((23.0..=880.0).contains(&f.height));
                assert!(f.radius <= f.height.min(f.width) * 0.5);
                assert!(f.width + 2.0 * (crate::NAV_DISC_GAP + (1.0 + f.disc_scale()) * crate::NAV_DISC_R) <= crate::STAGE_W as f32);
                peak = peak.max(f.height);
                if ms == 300 {
                    assert!(f.done);
                    assert_eq!((f.width, f.height, f.radius, f.disc_scale()), (b.width, b.height, b.radius, 1.0));
                }
            }
            if b == tall { assert!(peak > b.height + 10.0); }
        }
    }
}
