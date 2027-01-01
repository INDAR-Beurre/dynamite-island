//! Springs for controls inside an open panel.
//!
//! Panels are immediate mode: they redraw from live data and own no state.
//! They ask this module for the current value of a keyed spring instead, so a
//! toggle, a selection or a hover travels to its new value rather than jumping.
//!
//! Springs only run between `begin` and `end`, which the live menu renderer
//! calls. Everywhere else (tests, stills, morph endpoints) a spring reports
//! its target, so a single draw is always the settled picture.

use std::cell::RefCell;
use std::time::Instant;

/// Response of a spring: angular frequency (rad/s) and damping ratio.
#[derive(Clone, Copy)]
pub struct Feel {
    pub omega: f32,
    pub zeta: f32,
}

/// Follows the pointer closely, never overshoots.
pub const TRACK: Feel = Feel { omega: 30.0, zeta: 1.0 };
/// Travels with a small visible overshoot: selections, segment thumbs.
pub const GLIDE: Feel = Feel { omega: 25.0, zeta: 0.74 };
/// Lands with a clear bounce: a toggle switching on.
pub const POP: Feel = Feel { omega: 27.0, zeta: 0.48 };

/// The light trailing the pointer.
const TRAIL: Feel = Feel { omega: 14.0, zeta: 1.0 };

/// Liquid finding its level: slow, and swings past it a few times.
pub const SLOSH: Feel = Feel { omega: 15.0, zeta: 0.26 };

/// Key namespaces. A key is `namespace + index`.
pub const CC_TILE: u32 = 0x100;
pub const CC_SLIDER: u32 = 0x200;
pub const CC_POWER: u32 = 0x300;
pub const LAUNCHER_SEL: u32 = 0x400;
pub const CLIP_SEL: u32 = 0x500;
pub const MUSIC: u32 = 0x600;
pub const POWER_FOCUS: u32 = 0x700;
const LIGHT: u32 = 0x800;
/// Added to a hover key: the same control held down.
const PRESS: u32 = 0x8000;
/// The menus of `styles`.
pub const STYLE: u32 = 0x3000;
pub const STYLE_TOUCH: u32 = 0x4000;
pub const HOVER: u32 = 0x1000;
pub const HOVER_POWER: u32 = HOVER;
pub const HOVER_CC: u32 = HOVER + 0x100;
pub const HOVER_LAUNCHER: u32 = HOVER + 0x200;
pub const HOVER_CLIP: u32 = HOVER + 0x300;
pub const HOVER_CALENDAR: u32 = HOVER + 0x400;
pub const HOVER_MUSIC: u32 = HOVER + 0x500;
pub const HOVER_THEMES: u32 = HOVER + 0x600;
pub const HOVER_WALL: u32 = HOVER + 0x700;

struct Spring {
    key: u32,
    x: f32,
    v: f32,
    target: f32,
    /// Where the pointer was when the target last changed.
    touch: Option<(f32, f32)>,
    /// When the target last changed.
    since: Option<Instant>,
}

#[derive(Default)]
struct State {
    live: bool,
    springs: Vec<Spring>,
    dt: f32,
    last: Option<Instant>,
    moving: bool,
    ticking: bool,
    pointer: Option<(f32, f32)>,
    down: bool,
    /// The panel shows something the light falls on.
    lit: bool,
    hot: Vec<(u32, [f32; 4])>,
    speed: f32,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Largest time a frame may advance a spring. After an idle gap the first
/// frame of a new movement must start at its origin, not halfway along.
const MAX_STEP: f32 = 0.034;

/// Start a live frame. `speed` is 1 at the default animation speed; 0 turns
/// springs off.
pub fn begin(now: Instant, speed: f32) {
    STATE.with_borrow_mut(|s| {
        s.live = speed > 0.0;
        s.speed = speed;
        s.dt = match s.last {
            Some(last) if s.moving => now.duration_since(last).as_secs_f32().min(MAX_STEP),
            _ => 0.016,
        };
        s.last = Some(now);
        s.moving = false;
        s.ticking = false;
        s.lit = false;
        s.hot.clear();
    });
}

pub fn end() {
    STATE.with_borrow_mut(|s| s.live = false);
}

/// Forget everything. The next panel starts settled.
pub fn reset() {
    STATE.with_borrow_mut(|s| {
        s.springs.clear();
        s.hot.clear();
        s.moving = false;
        s.ticking = false;
        s.last = None;
    });
}

/// True while any spring drawn in the last frame is still travelling.
pub fn moving() -> bool {
    STATE.with_borrow(|s| s.moving)
}

/// Seconds on a free-running clock, for the few things that move for as long
/// as they are on screen. Keeps the panel redrawing at a low rate.
pub fn clock() -> f32 {
    thread_local!(static EPOCH: Instant = Instant::now());
    STATE.with_borrow_mut(|s| {
        if !s.live {
            return 0.0;
        }
        s.ticking = true;
        let now = s.last.unwrap_or_else(Instant::now);
        EPOCH.with(|e| now.saturating_duration_since(*e).as_secs_f32())
    })
}

/// Delay until the next control frame, `None` when everything is at rest.
pub fn next_frame_ms() -> Option<u64> {
    STATE.with_borrow(|s| if s.moving { Some(16) } else if s.ticking { Some(33) } else { None })
}

/// Current value of spring `key`, heading for `target`. `eps` is the distance
/// that counts as arrived, in the units of the value.
pub fn to(key: u32, target: f32, feel: Feel, eps: f32) -> f32 {
    from(key, target, target, feel, eps)
}

/// Like `to`, but a spring seen for the first time starts at `origin`.
pub fn from(key: u32, origin: f32, target: f32, feel: Feel, eps: f32) -> f32 {
    STATE.with_borrow_mut(|s| {
        if !s.live {
            return target;
        }
        let (dt, speed, pointer, now) = (s.dt, s.speed, s.pointer, s.last);
        let i = match s.springs.iter().position(|sp| sp.key == key) {
            Some(i) => i,
            None => {
                s.springs.push(Spring { key, x: origin, v: 0.0, target, touch: None, since: None });
                s.springs.len() - 1
            }
        };
        let sp = &mut s.springs[i];
        if sp.target != target {
            sp.touch = pointer;
            sp.since = now;
        }
        sp.target = target;
        let omega = feel.omega * speed;
        // Fixed substeps keep the integration stable at any frame time.
        let n = (dt / 0.004).ceil().max(1.0);
        let h = dt / n;
        for _ in 0..n as u32 {
            let a = omega * omega * (sp.target - sp.x) - 2.0 * feel.zeta * omega * sp.v;
            sp.v += a * h;
            sp.x += sp.v * h;
        }
        if (sp.x - sp.target).abs() <= eps && sp.v.abs() <= eps * 20.0 {
            sp.x = sp.target;
            sp.v = 0.0;
        } else {
            s.moving = true;
        }
        s.springs[i].x
    })
}

/// Where the pointer was when spring `key` last got a new target, if that was
/// inside `rect`: a change starts from the finger that made it.
pub fn touch(key: u32, rect: [f32; 4]) -> Option<(f32, f32)> {
    STATE.with_borrow(|s| {
        s.springs.iter().find(|sp| sp.key == key)?.touch.filter(|p| inside(*p, rect))
    })
}

/// Register an interactive rect (panel-local logical px) and return how
/// strongly it is hovered, 0..1.
pub fn hover(key: u32, rect: [f32; 4]) -> f32 {
    let over = STATE.with_borrow_mut(|s| {
        if s.live {
            s.hot.push((key, rect));
        }
        s.live && s.pointer.is_some_and(|p| inside(p, rect))
    });
    to(key, if over { 1.0 } else { 0.0 }, TRACK, 0.004)
}

/// How far a control is pushed in, 0 up to 1. Call after `hover` with the same
/// key. It snaps back past its resting place.
pub fn pressed(key: u32, rect: [f32; 4]) -> f32 {
    let down = STATE.with_borrow(|s| s.live && s.down && s.pointer.is_some_and(|p| inside(p, rect)));
    to(key + PRESS, down as u8 as f32, if down { TRACK } else { POP }, 0.01)
}

/// The mouse button or finger went down or up. Returns true: always redraw.
pub fn press(down: bool) -> bool {
    STATE.with_borrow_mut(|s| std::mem::replace(&mut s.down, down) != down)
}

/// Position of the light: above the pointer, or at `rest`.
pub fn light(rest: (f32, f32)) -> (f32, f32) {
    let at = STATE.with_borrow_mut(|s| {
        s.lit = s.live;
        s.pointer.filter(|_| s.live).unwrap_or(rest)
    });
    (from(LIGHT, rest.0, at.0, TRAIL, 0.5), from(LIGHT + 1, rest.1, at.1, TRAIL, 0.5))
}

/// Progress 0..1 of something that happens once, `secs` long, after spring
/// `key` was sent to `target`.
pub fn once(key: u32, target: f32, secs: f32) -> Option<f32> {
    STATE.with_borrow_mut(|s| {
        let now = s.last.filter(|_| s.live)?;
        let sp = s.springs.iter().find(|sp| sp.key == key && sp.target == target)?;
        let t = now.saturating_duration_since(sp.since?).as_secs_f32() * s.speed / secs;
        if t >= 1.0 { return None; }
        s.moving = true;
        Some(t)
    })
}

/// Ask for another frame whatever the springs do.
pub fn keep_moving() {
    STATE.with_borrow_mut(|s| s.moving = true);
}

fn inside(p: (f32, f32), r: [f32; 4]) -> bool {
    p.0 >= r[0] && p.0 < r[0] + r[2] && p.1 >= r[1] && p.1 < r[1] + r[3]
}

/// Move the pointer (panel-local logical px, `None` outside the panel).
/// Returns true when a different control is now hovered, i.e. a redraw is due.
pub fn pointer(p: Option<(f32, f32)>) -> bool {
    STATE.with_borrow_mut(|s| {
        let hit = |p: Option<(f32, f32)>, hot: &[(u32, [f32; 4])]| {
            p.and_then(|p| hot.iter().find(|(_, r)| inside(p, *r)).map(|(k, _)| *k))
        };
        let moved = match (s.pointer, p) {
            (Some(a), Some(b)) => (a.0 - b.0).hypot(a.1 - b.1) > 2.0,
            (a, b) => a.is_some() != b.is_some(),
        };
        let changed = hit(s.pointer, &s.hot) != hit(p, &s.hot) || (s.lit && moved);
        if s.lit && !changed {
            // Keep the old position, so slow movements add up to a redraw.
            return false;
        }
        if p.is_none() {
            s.down = false;
        }
        s.pointer = p;
        changed
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_still_draw_reports_the_target() {
        reset();
        assert_eq!(to(1, 5.0, GLIDE, 0.1), 5.0);
        assert_eq!(to(1, 9.0, GLIDE, 0.1), 9.0);
        assert_eq!(hover(2, [0.0, 0.0, 10.0, 10.0]), 0.0);
        assert!(!moving());
    }

    #[test]
    fn a_live_spring_starts_settled_then_travels_and_lands_exactly() {
        for feel in [TRACK, GLIDE, POP, SLOSH] {
            reset();
            let mut t = Instant::now();
            begin(t, 1.0);
            assert_eq!(to(1, 0.0, feel, 0.004), 0.0);
            end();
            assert!(!moving());
            let mut prev = 0.0;
            let mut frames = 0;
            loop {
                t += Duration::from_millis(16);
                begin(t, 1.0);
                let x = to(1, 1.0, feel, 0.004);
                end();
                if frames == 0 {
                    assert!(x > 0.0 && x < 0.5, "first frame jumped to {x}");
                }
                assert!((-0.01..=1.5).contains(&x));
                prev = x;
                frames += 1;
                if !moving() { break; }
                assert!(frames < 150, "spring never settled");
            }
            assert_eq!(prev, 1.0);
        }
    }

    #[test]
    fn an_idle_gap_does_not_skip_the_start_of_a_movement() {
        reset();
        let t = Instant::now();
        begin(t, 1.0);
        to(1, 0.0, GLIDE, 0.004);
        end();
        begin(t + Duration::from_secs(5), 1.0);
        assert!(to(1, 1.0, GLIDE, 0.004) < 0.3);
        end();
    }

    #[test]
    fn hover_only_asks_for_a_redraw_when_the_control_changes() {
        reset();
        begin(Instant::now(), 1.0);
        hover(1, [0.0, 0.0, 10.0, 10.0]);
        hover(2, [10.0, 0.0, 10.0, 10.0]);
        end();
        assert!(pointer(Some((5.0, 5.0))));
        assert!(!pointer(Some((6.0, 5.0))));
        assert!(pointer(Some((15.0, 5.0))));
        assert!(pointer(None));
        assert!(!pointer(None));
        begin(Instant::now(), 0.0);
        pointer(Some((5.0, 5.0)));
        assert_eq!(hover(1, [0.0, 0.0, 10.0, 10.0]), 0.0, "off means no springs");
        end();
        pointer(None);
    }
}
