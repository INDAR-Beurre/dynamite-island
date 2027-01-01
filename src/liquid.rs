//! liquid.rs — Unified 60 fps 2x SDF Liquid Dynamic Island capsule engine.
//!
//! Drives all transient & live top-row pill morphs with asymmetric spring
//! physics (width leads height for organic squash-and-stretch droplet motion):
//!   - Media Live Activity pill (exact bar_height, stretches smoothly horizontally:
//!     tiny rounded album art + centered live clock + 4-bar dancing equalizer)
//!   - Media Track-Change toast (brief spring drop showing art, title, artist, eq)
//!   - Liquid HUD (Brightness / Volume / Mute / ScreenOff with flowing bar fill &
//!     elastic horizontal edge-bump at 0% / 100% / Mute)
//!   - Liquid Power Plug animation (Charging / Full / On battery with animated
//!     hollow-bordered miniature battery gauge & emerald pulse ring)
//!   - Liquid Notification banner (app icon, prettified meta, wrapped body,
//!     circular countdown ring around the close button, hover-pause)
//!
//! Aesthetic strictly honors user preference: pure solid black (#000000) surface,
//! razor-sharp 2x SDF anti-aliasing, whisper-clean 1 px hairline rim, soft outer
//! ambient drop shadow — zero textures, zero noise, zero decorative finishes.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::design;
use crate::morph::Easing;
use crate::music_panel::{self, MusicData};
use crate::notifications::{self, HudEvent, NotifEntry, Urgency, ICON_PX};

// ---------------------------------------------------------------------------
// Dimensions (logical px; rendered natively at 2x device resolution)
// ---------------------------------------------------------------------------

pub const MEDIA_PILL_W: f32 = 142.0;
pub const MEDIA_TOAST_W: f32 = 310.0;
pub const MEDIA_TOAST_H: f32 = 60.0;
pub const HUD_W: f32 = 236.0;
pub const HUD_H: f32 = 38.0;
pub const POWER_W: f32 = 248.0;
pub const POWER_H: f32 = 44.0;
pub const NOTIF_W: f32 = 368.0;
pub const NOTIF_H_1L: f32 = 64.0;
pub const NOTIF_H_2L: f32 = 78.0;

/// Freshness limit for resuming a queued notification after Dictation / a menu closes.
pub const MAX_RESUME_NOTIF_AGE: Duration = Duration::from_secs(25);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LiquidClick {
    None,
    OpenMusic,
    OpenControlCenter,
    DismissNotification(u32),
    ActivateNotification(u32),
}

#[derive(Clone, Debug)]
enum Mode {
    Idle,
    MediaPill,
    MediaToast {
        title: String,
        artist: String,
        artwork: Option<Vec<u8>>,
        accent: [u8; 3],
        until: Instant,
    },
    Hud {
        kind: HudEvent,
        displayed: f32,
        target: f32,
        pulse_at: Instant,
        edge_bump: f32, // -1.0 at 0%, +1.0 at max/mute
        until: Instant,
    },
    Power {
        plugged: bool,
        pct: u8,
        watts: Option<u32>,
        started: Instant,
        until: Instant,
    },
    Notif {
        entry: NotifEntry,
        remaining_ms: u64,
        last_tick: Instant,
        paused: bool,
        hover_close: bool,
        height: f32,
        lines: Vec<String>,
    },
}

struct SpringGeom {
    from_w: f32,
    from_h: f32,
    from_r: f32,
    to_w: f32,
    to_h: f32,
    to_r: f32,
    started: Instant,
    dur_s: f32,
    zeta: f32,
    omega: f32,
    height_lag: f32,
    cur_w: f32,
    cur_h: f32,
    cur_r: f32,
    done: bool,
}

impl SpringGeom {
    fn new(w: f32, h: f32, r: f32) -> Self {
        let now = Instant::now();
        Self {
            from_w: w,
            from_h: h,
            from_r: r,
            to_w: w,
            to_h: h,
            to_r: r,
            started: now,
            dur_s: 0.26,
            zeta: 0.65,
            omega: 26.0,
            height_lag: 0.0,
            cur_w: w,
            cur_h: h,
            cur_r: r,
            done: true,
        }
    }

    fn snap(&mut self, w: f32, h: f32, r: f32) {
        self.from_w = w;
        self.from_h = h;
        self.from_r = r;
        self.to_w = w;
        self.to_h = h;
        self.to_r = r;
        self.cur_w = w;
        self.cur_h = h;
        self.cur_r = r;
        self.done = true;
    }

    fn retarget(&mut self, to_w: f32, to_h: f32, to_r: f32, now: Instant) {
        // Layout sync runs on every redraw. Preserve the spring's start time
        // while it is already moving toward this target.
        if (self.to_w - to_w).abs() < 0.2
            && (self.to_h - to_h).abs() < 0.2
            && (self.to_r - to_r).abs() < 0.2
        {
            return;
        }
        let growing = (to_w * to_h) > (self.cur_w * self.cur_h);
        let vertical_change = (to_h - self.cur_h).abs() > 2.0;
        self.from_w = self.cur_w;
        self.from_h = self.cur_h;
        self.from_r = self.cur_r;
        self.to_w = to_w;
        self.to_h = to_h;
        self.to_r = to_r;
        self.started = now;
        if growing {
            // Crisp liquid elastic pop-in: width subtly leads height when dropping vertically.
            self.dur_s = if vertical_change { 0.36 } else { 0.30 };
            self.zeta = 0.54;
            self.omega = 30.0;
            self.height_lag = if vertical_change { 0.085 } else { 0.0 };
        } else {
            // Snappy smooth retract straight back into the resting pill.
            self.dur_s = 0.22;
            self.zeta = 0.88;
            self.omega = 36.0;
            self.height_lag = if vertical_change { 0.02 } else { 0.0 };
        }
        self.done = false;
    }

    fn sample(&mut self, now: Instant) -> (f32, f32, f32) {
        if self.done {
            return (self.cur_w, self.cur_h, self.cur_r);
        }
        let elapsed = now.duration_since(self.started).as_secs_f32();
        let raw_w = (elapsed / self.dur_s).clamp(0.0, 1.0);
        let raw_h = if self.height_lag > 0.001 {
            (((elapsed / self.dur_s) - self.height_lag).max(0.0) / (1.0 - self.height_lag))
                .clamp(0.0, 1.0)
        } else {
            raw_w
        };

        let pw = Easing::spring_at(self.zeta, self.omega, self.dur_s, raw_w);
        let ph = Easing::spring_at((self.zeta + 0.06).min(0.94), self.omega, self.dur_s, raw_h);
        let pr = (pw + ph) * 0.5;

        let w = (self.from_w + (self.to_w - self.from_w) * pw).max(32.0);
        let h = (self.from_h + (self.to_h - self.from_h) * ph).max(18.0);
        let r = (self.from_r + (self.to_r - self.from_r) * pr).clamp(4.0, w.min(h) * 0.5);

        if raw_w >= 1.0 && raw_h >= 1.0 {
            self.snap(self.to_w, self.to_h, self.to_r);
        } else {
            self.cur_w = w;
            self.cur_h = h;
            self.cur_r = r;
        }
        (self.cur_w, self.cur_h, self.cur_r)
    }
}

pub struct LiquidController {
    mode: Mode,
    geom: SpringGeom,
    content_started: Instant,
    last_frame: Instant,
    started_at: Instant,
    last_media_fp: Option<String>,
    last_media_playing: bool,
    last_media_track: String,
    media_initialized: bool,
    media_playing_now: bool,
    media_demo_pinned: bool,
    media_artwork: Option<Vec<u8>>,
    media_accent: [u8; 3],
    last_rect_stage: Option<(i32, i32, i32, i32)>,
    pill_w: f32,
    pill_h: f32,
    stage_w: f32,
    stage_top: f32,
    hovered_overlay: bool,
}

impl LiquidController {
    pub fn new(pill_w: f32, pill_h: f32, stage_w: f32, stage_top: f32) -> Self {
        let now = Instant::now();
        Self {
            mode: Mode::Idle,
            geom: SpringGeom::new(pill_w, pill_h, pill_h * 0.5),
            content_started: now,
            last_frame: now,
            started_at: now,
            last_media_fp: None,
            last_media_playing: false,
            last_media_track: String::new(),
            media_initialized: false,
            media_playing_now: false,
            media_demo_pinned: false,
            media_artwork: None,
            media_accent: [168, 206, 255],
            last_rect_stage: None,
            pill_w,
            pill_h,
            stage_w,
            stage_top,
            hovered_overlay: false,
        }
    }

    pub fn sync_base_geom(&mut self, pill_w: f32, pill_h: f32, stage_w: f32, stage_top: f32) {
        self.pill_w = pill_w;
        self.pill_h = pill_h;
        self.stage_w = stage_w;
        self.stage_top = stage_top;
        if matches!(self.mode, Mode::Idle) && self.geom.done {
            self.geom.snap(pill_w, pill_h, pill_h * 0.5);
        } else if matches!(self.mode, Mode::Idle) {
            self.geom.retarget(pill_w, pill_h, pill_h * 0.5, Instant::now());
        } else if matches!(self.mode, Mode::MediaPill) && self.geom.done {
            self.geom.snap(MEDIA_PILL_W, pill_h, pill_h * 0.5);
        }
    }

    /// True whenever the liquid renderer owns the top capsule (either showing
    /// an active mode, or smoothly morphing back to Idle).
    pub fn is_active(&self) -> bool {
        !matches!(self.mode, Mode::Idle) || !self.geom.done
    }

    /// True when the overlay needs a 60 Hz animation tick right now.
    pub fn needs_tick(&self) -> bool {
        !matches!(self.mode, Mode::Idle) || !self.geom.done
    }

    /// True when an urgent user-facing transient alert (HUD / Power / Notification)
    /// should temporarily show above fullscreen windows.
    pub fn should_override_fullscreen(&self) -> bool {
        matches!(
            self.mode,
            Mode::Hud { .. } | Mode::Power { .. } | Mode::Notif { .. }
        )
    }

    pub fn is_notification_banner(&self) -> bool {
        matches!(self.mode, Mode::Notif { .. })
    }

    pub fn is_media_pill(&self) -> bool {
        matches!(self.mode, Mode::MediaPill)
    }

    /// Live interpolated (width, height, radius) in logical px for unified morph handoff.
    pub fn current_geom(&self) -> (f32, f32, f32) {
        (self.geom.cur_w, self.geom.cur_h, self.geom.cur_r)
    }

    /// Retire the liquid overlay cleanly when handing the capsule off to another
    /// `IslandState` (Dictation, Music, ControlCenter, Notifications, etc.).
    /// Returns the last dirty bounding rect so ALL ring-buffer slots wipe it.
    pub fn retire_for_state_change(&mut self, queue_notif: bool) -> Option<(i32, i32, i32, i32)> {
        if !self.is_active() && self.last_rect_stage.is_none() {
            return None;
        }
        let dirty = match self.last_rect_stage {
            Some(prev) => {
                let cur = self.damage_rect_stage();
                Some((
                    prev.0.min(cur.0),
                    prev.1.min(cur.1),
                    prev.2.max(cur.2),
                    prev.3.max(cur.3),
                ))
            }
            None => Some(self.damage_rect_stage()),
        };

        // Preserve a still-fresh active notification if interrupted by Dictation/menu.
        if queue_notif {
            if let Mode::Notif {
                entry,
                remaining_ms,
                ..
            } = &self.mode
            {
                if *remaining_ms > 900 && entry.is_fresh(MAX_RESUME_NOTIF_AGE) {
                    notifications::enqueue_banner_front(entry.id);
                }
            }
        }

        // Transient HUD / Power / MediaToast never resurrect as stale zombies later.
        self.mode = Mode::Idle;
        self.geom.snap(self.pill_w, self.pill_h, self.pill_h * 0.5);
        self.last_rect_stage = None;
        self.hovered_overlay = false;
        dirty
    }

    /// When returning to `Collapsed` after a menu or Dictation completes,
    /// smoothly re-enter `MediaPill` if media is actively playing.
    pub fn resume_rest_mode(&mut self) -> bool {
        if (self.media_playing_now || self.media_demo_pinned) && matches!(self.mode, Mode::Idle) {
            self.enter_mode(Mode::MediaPill, Instant::now());
            return true;
        }
        false
    }

    fn rest_mode(&self) -> Mode {
        if self.media_playing_now || self.media_demo_pinned {
            Mode::MediaPill
        } else {
            Mode::Idle
        }
    }

    fn mode_target(&self, mode: &Mode) -> (f32, f32, f32) {
        match mode {
            Mode::Idle => (self.pill_w, self.pill_h, self.pill_h * 0.5),
            Mode::MediaPill => (MEDIA_PILL_W, self.pill_h, self.pill_h * 0.5),
            Mode::MediaToast { .. } => (MEDIA_TOAST_W, MEDIA_TOAST_H, 26.0),
            Mode::Hud { .. } => (HUD_W, HUD_H, HUD_H * 0.5),
            Mode::Power { .. } => (POWER_W, POWER_H, POWER_H * 0.5),
            Mode::Notif { height, .. } => (NOTIF_W, *height, 24.0),
        }
    }

    fn enter_mode(&mut self, next: Mode, now: Instant) {
        let (tw, th, tr) = self.mode_target(&next);
        self.mode = next;
        self.content_started = now;
        self.geom.retarget(tw, th, tr, now);
    }

    /// Poll cached MPRIS media state (cheap, lock-light) to drive the Media Live
    /// Activity pill and Track-Change liquid toast. Returns true if state changed.
    pub fn poll_media(&mut self, allow_toast: bool) -> bool {
        let data = music_panel::live_cached();
        let fp = format!(
            "{}|{}|{}|{}|{}",
            data.playing,
            data.title.as_deref().unwrap_or(""),
            data.artist.as_deref().unwrap_or(""),
            data.art_url.as_deref().unwrap_or(""),
            data.artwork.is_some()
        );
        if self.last_media_fp.as_deref() == Some(fp.as_str()) {
            return false;
        }
        self.last_media_fp = Some(fp);

        let track_key = format!(
            "{}|{}",
            data.title.as_deref().unwrap_or(""),
            data.artist.as_deref().unwrap_or("")
        );
        let accent = extract_artwork_accent(data.artwork.as_deref());
        let has_track = data
            .title
            .as_ref()
            .map(|t| !t.trim().is_empty())
            .unwrap_or(false)
            || data
                .artist
                .as_ref()
                .map(|a| !a.trim().is_empty())
                .unwrap_or(false);

        let was_playing = self.last_media_playing;
        let prev_track = self.last_media_track.clone();
        self.last_media_playing = data.playing;
        self.last_media_track = track_key.clone();
        self.media_playing_now = data.playing && has_track;
        self.media_artwork = data.artwork.clone();
        self.media_accent = accent;

        let now = Instant::now();

        if !self.media_initialized {
            self.media_initialized = true;
            if self.media_playing_now && matches!(self.mode, Mode::Idle) && allow_toast {
                self.enter_mode(Mode::MediaPill, now);
                return true;
            }
            return false;
        }

        if self.media_playing_now {
            self.media_demo_pinned = false;
            let track_changed = !track_key.is_empty() && track_key != prev_track;
            let resumed = !was_playing;
            if allow_toast
                && (track_changed || resumed)
                && matches!(
                    self.mode,
                    Mode::Idle | Mode::MediaPill | Mode::MediaToast { .. }
                )
            {
                let toast = Mode::MediaToast {
                    title: data.title.unwrap_or_else(|| "Now Playing".to_string()),
                    artist: data.artist.unwrap_or_default(),
                    artwork: data.artwork,
                    accent,
                    until: now + Duration::from_millis(2600),
                };
                self.enter_mode(toast, now);
                return true;
            }
            if allow_toast && matches!(self.mode, Mode::Idle) {
                self.enter_mode(Mode::MediaPill, now);
                return true;
            }
            if let Mode::MediaToast {
                artwork: tw_art,
                accent: tw_acc,
                ..
            } = &mut self.mode
            {
                if tw_art.is_none() && data.artwork.is_some() {
                    *tw_art = data.artwork;
                    *tw_acc = accent;
                    return true;
                }
            }
        } else if !self.media_demo_pinned
            && matches!(self.mode, Mode::MediaPill | Mode::MediaToast { .. })
        {
            self.enter_mode(Mode::Idle, now);
            return true;
        }
        false
    }

    pub fn clear_media_demo(&mut self) {
        self.media_demo_pinned = false;
        if !self.media_playing_now && matches!(self.mode, Mode::MediaPill | Mode::MediaToast { .. })
        {
            self.enter_mode(Mode::Idle, Instant::now());
        }
    }

    /// Trigger a Media Toast preview (via socket word `media_toast`).
    pub fn show_media_toast_from_cache(&mut self) {
        let data: MusicData = music_panel::live_cached();
        let now = Instant::now();
        let accent = extract_artwork_accent(data.artwork.as_deref());
        let title = data
            .title
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Midnight City".to_string());
        let artist = data
            .artist
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "M83".to_string());
        self.media_accent = accent;
        self.enter_mode(
            Mode::MediaToast {
                title,
                artist,
                artwork: data.artwork,
                accent,
                until: now + Duration::from_millis(2600),
            },
            now,
        );
    }

    /// Trigger a Media Live Activity pill preview (via socket word `media_pill`).
    pub fn show_media_pill_demo(&mut self) {
        let data: MusicData = music_panel::live_cached();
        if let Some(art) = data.artwork {
            self.media_accent = extract_artwork_accent(Some(&art));
            self.media_artwork = Some(art);
        }
        self.media_demo_pinned = true;
        self.enter_mode(Mode::MediaPill, Instant::now());
    }

    /// Show a liquid HUD event (Brightness / Volume / Mute / ScreenOff / Power).
    pub fn show_hud(&mut self, ev: HudEvent) {
        let now = Instant::now();
        match ev {
            HudEvent::Power {
                plugged,
                pct,
                watts,
                ..
            } => {
                let dur = if plugged { 2100 } else { 1650 };
                self.enter_mode(
                    Mode::Power {
                        plugged,
                        pct,
                        watts,
                        started: now,
                        until: now + Duration::from_millis(dur),
                    },
                    now,
                );
            }
            HudEvent::Brightness { pct } => {
                let target = (pct / 100.0).clamp(0.0, 1.0);
                let bump = if target <= 0.005 {
                    -1.0
                } else if target >= 0.995 {
                    1.0
                } else {
                    0.0
                };
                if let Mode::Hud {
                    kind,
                    target: t,
                    pulse_at,
                    edge_bump,
                    until,
                    ..
                } = &mut self.mode
                {
                    *kind = HudEvent::Brightness { pct };
                    *t = target;
                    *pulse_at = now;
                    *edge_bump = bump;
                    *until = now + Duration::from_millis(1350);
                } else {
                    self.enter_mode(
                        Mode::Hud {
                            kind: HudEvent::Brightness { pct },
                            displayed: target * 0.62,
                            target,
                            pulse_at: now,
                            edge_bump: bump,
                            until: now + Duration::from_millis(1350),
                        },
                        now,
                    );
                }
            }
            HudEvent::Volume { pct, muted } => {
                let target = if muted {
                    0.0
                } else {
                    (pct / 100.0).clamp(0.0, 1.0)
                };
                let bump = if muted || target <= 0.005 {
                    -1.0
                } else if pct >= 99.5 {
                    1.0
                } else {
                    0.0
                };
                if let Mode::Hud {
                    kind,
                    target: t,
                    pulse_at,
                    edge_bump,
                    until,
                    ..
                } = &mut self.mode
                {
                    *kind = HudEvent::Volume { pct, muted };
                    *t = target;
                    *pulse_at = now;
                    *edge_bump = bump;
                    *until = now + Duration::from_millis(1350);
                } else {
                    self.enter_mode(
                        Mode::Hud {
                            kind: HudEvent::Volume { pct, muted },
                            displayed: target * 0.62,
                            target,
                            pulse_at: now,
                            edge_bump: bump,
                            until: now + Duration::from_millis(1350),
                        },
                        now,
                    );
                }
            }
            HudEvent::ScreenOff => {
                self.enter_mode(
                    Mode::Hud {
                        kind: HudEvent::ScreenOff,
                        displayed: 0.0,
                        target: 0.0,
                        pulse_at: now,
                        edge_bump: -1.0,
                        until: now + Duration::from_millis(950),
                    },
                    now,
                );
            }
        }
    }

    pub fn show_notification(&mut self, entry: NotifEntry) {
        let now = Instant::now();
        let body_st = design::Style::new(11.5, [196, 200, 208]);
        let max_w = NOTIF_W - 66.0 - 44.0;
        let lines = wrap_lines(design::ui_regular(), &entry.body, max_w, body_st, 2);
        let height = banner_height(&entry.body, lines.len());

        if let Mode::Notif {
            entry: cur,
            remaining_ms,
            last_tick,
            height: cur_h,
            lines: cur_lines,
            ..
        } = &mut self.mode
        {
            if cur.id == entry.id {
                *remaining_ms = entry.timeout_ms;
                *last_tick = now;
                *cur = entry;
                *cur_lines = lines;
                *cur_h = height;
                self.geom.retarget(NOTIF_W, height, 24.0, now);
                return;
            } else if entry.urgency != Urgency::Critical
                && now.duration_since(cur.created_at) < Duration::from_millis(2000)
            {
                notifications::enqueue_banner_id(entry.id);
                return;
            }
        }
        // Preempt existing normal notif if a Critical one arrives.
        if entry.urgency == Urgency::Critical {
             self.content_started = now - Duration::from_millis(40);
        }
        let rem = entry.timeout_ms;
        self.enter_mode(
            Mode::Notif {
                entry,
                remaining_ms: rem,
                last_tick: now,
                paused: self.hovered_overlay,
                hover_close: false,
                height,
                lines,
            },
            now,
        );
    }

    pub fn close_notification_if_id(&mut self, id: u32) {
        let matches = matches!(&self.mode, Mode::Notif { entry, .. } if entry.id == id);
        if matches {
            self.dismiss_active_banner();
        }
    }

    pub fn dismiss_active_banner(&mut self) {
        let now = Instant::now();
        if let Some(next) = notifications::take_next_queued_banner(MAX_RESUME_NOTIF_AGE) {
            let max_w = NOTIF_W - 66.0 - 44.0;
            let body_st = design::Style::new(11.5, [196, 200, 208]);
            let lines = wrap_lines(design::ui_regular(), &next.body, max_w, body_st, 2);
            let height = banner_height(&next.body, lines.len());
            let rem = next.timeout_ms;
            self.enter_mode(
                Mode::Notif {
                    entry: next,
                    remaining_ms: rem,
                    last_tick: now,
                    paused: false,
                    hover_close: false,
                    height,
                    lines,
                },
                now,
            );
        } else {
            let rest = self.rest_mode();
            self.enter_mode(rest, now);
        }
    }

    /// Advance spring physics, timers, and liquid bar smoothing. Returns true
    /// when the overlay just finished retracting completely back to Idle.
    pub fn tick(&mut self, now: Instant) -> bool {
        let dt = now
            .duration_since(self.last_frame)
            .as_secs_f32()
            .clamp(0.0, 0.05);
        self.last_frame = now;
        let was_active = self.is_active();

        let mut transition: Option<Mode> = None;
        let mut advance_notif = false;
        match &mut self.mode {
            Mode::Idle => {}
            Mode::MediaPill => {
                if !self.media_playing_now && !self.media_demo_pinned {
                    transition = Some(Mode::Idle);
                }
            }
            Mode::MediaToast { until, .. } => {
                if now >= *until {
                    transition = Some(if self.media_playing_now || self.media_demo_pinned {
                        Mode::MediaPill
                    } else {
                        Mode::Idle
                    });
                }
            }
            Mode::Hud {
                displayed,
                target,
                until,
                ..
            } => {
                let k = 1.0 - (-22.0 * dt).exp();
                *displayed += (*target - *displayed) * k;
                if (*displayed - *target).abs() < 0.001 {
                    *displayed = *target;
                }
                if now >= *until {
                    transition = Some(if self.media_playing_now || self.media_demo_pinned {
                        Mode::MediaPill
                    } else {
                        Mode::Idle
                    });
                }
            }
            Mode::Power { until, .. } => {
                if now >= *until {
                    transition = Some(if self.media_playing_now || self.media_demo_pinned {
                        Mode::MediaPill
                    } else {
                        Mode::Idle
                    });
                }
            }
            Mode::Notif {
                remaining_ms,
                last_tick,
                paused,
                ..
            } => {
                let dms = now.duration_since(*last_tick).as_millis() as u64;
                *last_tick = now;
                if !*paused {
                    *remaining_ms = remaining_ms.saturating_sub(dms);
                    if *remaining_ms == 0 {
                        advance_notif = true;
                    }
                }
            }
        }
        if advance_notif {
            self.dismiss_active_banner();
        } else if let Some(next) = transition {
            self.enter_mode(next, now);
        }
        self.geom.sample(now);
        was_active && !self.is_active()
    }

    pub fn on_pointer_move(&mut self, pos: (f64, f64)) {
        let inside = self.point_inside(pos);
        let (cx, cy, cw, ch) = self.current_rect_f32();
        self.hovered_overlay = inside;
        if let Mode::Notif {
            paused,
            hover_close,
            last_tick,
            ..
        } = &mut self.mode
        {
            *paused = inside;
            *last_tick = Instant::now();
            if inside {
                let bx = cx + cw - 22.0;
                let by = cy + ch * 0.5;
                let d2 = (pos.0 as f32 - bx).powi(2) + (pos.1 as f32 - by).powi(2);
                *hover_close = d2 <= 15.0 * 15.0;
            } else {
                *hover_close = false;
            }
        }
    }

    pub fn on_pointer_leave(&mut self) {
        self.hovered_overlay = false;
        if let Mode::Notif {
            paused,
            remaining_ms,
            hover_close,
            last_tick,
            ..
        } = &mut self.mode
        {
            *paused = false;
            *hover_close = false;
            *last_tick = Instant::now();
            if *remaining_ms < 1000 {
                *remaining_ms = 1000;
            }
        }
    }

    pub fn current_rect_f32(&self) -> (f32, f32, f32, f32) {
        let w = self.geom.cur_w;
        let h = self.geom.cur_h;
        let x = (self.stage_w - w) * 0.5;
        let y = self.stage_top;
        (x, y, w, h)
    }

    /// Damage / bounding rect in stage-logical coordinates (includes shadow + overshoot margin).
    pub fn damage_rect_stage(&self) -> (i32, i32, i32, i32) {
        let max_w = self
            .geom
            .cur_w
            .max(self.geom.to_w)
            .max(self.geom.from_w)
            .max(self.pill_w);
        let max_h = self
            .geom
            .cur_h
            .max(self.geom.to_h)
            .max(self.geom.from_h)
            .max(self.pill_h);
        let pad_x = 30.0;
        let pad_y = 20.0;
        let x0 = ((self.stage_w - max_w) * 0.5 - pad_x).floor().max(0.0) as i32;
        let x1 = ((self.stage_w + max_w) * 0.5 + pad_x)
            .ceil()
            .min(self.stage_w) as i32;
        let y0 = (self.stage_top - 6.0).floor().max(0.0) as i32;
        let y1 = (self.stage_top + max_h + pad_y).ceil() as i32;
        (x0, y0, x1, y1)
    }

    pub fn last_damage_rect(&self) -> Option<(i32, i32, i32, i32)> {
        self.last_rect_stage
    }

    pub fn record_drawn_rect(&mut self, r: (i32, i32, i32, i32)) {
        self.last_rect_stage = Some(r);
    }

    pub fn point_inside(&self, pos: (f64, f64)) -> bool {
        let (x, y, w, h) = self.current_rect_f32();
        pos.0 >= x as f64
            && pos.0 < (x + w) as f64
            && pos.1 >= y as f64
            && pos.1 < (y + h) as f64
    }

    pub fn classify_click(&self, pos: (f64, f64), right_button: bool) -> LiquidClick {
        if !self.point_inside(pos) {
            return LiquidClick::None;
        }
        match &self.mode {
            Mode::Idle => LiquidClick::None,
            Mode::MediaPill | Mode::MediaToast { .. } => {
                if right_button {
                    LiquidClick::None
                } else {
                    LiquidClick::OpenMusic
                }
            }
            Mode::Hud { .. } | Mode::Power { .. } => {
                if right_button {
                    LiquidClick::None
                } else {
                    LiquidClick::OpenControlCenter
                }
            }
            Mode::Notif { entry, .. } => {
                if right_button {
                    return LiquidClick::DismissNotification(entry.id);
                }
                let (cx, cy, cw, ch) = self.current_rect_f32();
                let bx = cx + cw - 22.0;
                let by = cy + ch * 0.5;
                let d2 = (pos.0 as f32 - bx).powi(2) + (pos.1 as f32 - by).powi(2);
                if d2 <= 15.0 * 15.0 {
                    LiquidClick::DismissNotification(entry.id)
                } else {
                    LiquidClick::ActivateNotification(entry.id)
                }
            }
        }
    }

    /// The capsule and what is in it as the chosen style draws them. None in
    /// Classic.
    #[allow(clippy::too_many_arguments)]
    fn styled_tile(&self, now: Instant, w: f32, h: f32, s: f32, font: &fontdue::Font, time: &str, t: f32) -> Option<crate::styles::Tile> {
        use crate::styles::{self, Small, Tone};
        styles::current()?;
        let age = |at: Instant| now.duration_since(at).as_secs_f32();
        let mut show = smooth01((age(self.content_started) - 0.03) / 0.17);
        // Until the capsule is wide enough, content would only be cut off.
        let room = |need: f32| ((w - need) / 30.0).clamp(0.0, 1.0);
        let view = match &self.mode {
            Mode::Idle => {
                let fit = ((self.pill_h + 10.0 - h) / 10.0).clamp(0.0, 1.0) * ((self.pill_w + 50.0 - w) / 50.0).clamp(0.0, 1.0);
                show = smooth01(fit);
                Small::Pill { time, battery: None }
            }
            Mode::MediaPill => {
                show = 1.0;
                Small::Playing { time, cover: self.media_artwork.as_deref(), t }
            }
            Mode::MediaToast { title, artist, artwork, .. } => {
                show *= room(180.0);
                Small::Song { title, artist, cover: artwork.as_deref(), t }
            }
            Mode::Hud { kind, displayed, .. } => {
                show *= room(130.0);
                match kind {
                    HudEvent::Brightness { pct } => Small::Level {
                        ch: if *pct < 33.0 { '\u{E1AD}' } else if *pct > 72.0 { '\u{E1AC}' } else { '\u{E3AB}' },
                        level: *displayed, text: format!("{}%", pct.round() as i32), tone: Tone::Light,
                    },
                    HudEvent::Volume { pct, muted } => Small::Level {
                        ch: if *muted || *pct <= 0.1 { '\u{E04F}' } else if *pct < 35.0 { '\u{E04E}' } else if *pct < 68.0 { '\u{E04D}' } else { '\u{E050}' },
                        level: *displayed,
                        text: if *muted { "Mute".into() } else { format!("{}%", pct.round() as i32) },
                        tone: if *muted { Tone::Muted } else if *pct > 100.0 { Tone::Over } else { Tone::Sound },
                    },
                    _ => Small::ScreenOff,
                }
            }
            Mode::Power { plugged, pct, watts, started, .. } => {
                show *= room(150.0);
                Small::Power {
                    plugged: *plugged,
                    pct: *pct,
                    title: if !*plugged { "On battery" } else if *pct >= 100 { "Full" } else { "Charging" },
                    sub: match watts {
                        Some(n) if *plugged && *n > 0 => format!("Plugged in, {n} W"),
                        _ if *plugged => "Plugged in".into(),
                        _ => "Unplugged".into(),
                    },
                    fill: Easing::spring_at(0.66, 19.0, 0.50, (age(*started) / 0.50).clamp(0.0, 1.0)).clamp(0.0, 1.0),
                }
            }
            Mode::Notif { entry, remaining_ms, hover_close, .. } => {
                show *= room(200.0);
                Small::Notice {
                    entry,
                    more: notifications::queued_banner_count(),
                    left: *remaining_ms as f32 / entry.timeout_ms.max(1) as f32,
                    close: *hover_close,
                }
            }
        };
        styles::tile(&view, w, h, s, font, show)
    }

    // -----------------------------------------------------------------------
    // 2x Native SDF Rendering — pure solid black #000000 + crisp 1px rim
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn render_2x(
        &self,
        canvas: &mut [u8],
        bw: u32,
        bh: u32,
        s: f32,
        font: &fontdue::Font,
        clock_text: &str,
        clock_font: &fontdue::Font,
        clock_px_log: f32,
        hover_glow: f32,
        clear_dmg: (i32, i32, i32, i32),
    ) {
        let now = Instant::now();
        // Only tick may finish a collapse: it also schedules the final clock
        // repaint and clears the old capsule from every buffer.
        let (mut fw, fh, fr) = self.current_geom();
        let t_s = now.duration_since(self.started_at).as_secs_f32();

        // Elastic edge-bump offset on brightness/volume 0% or 100% / mute.
        let mut dx_log = 0.0f32;
        if let Mode::Hud {
            pulse_at,
            edge_bump,
            ..
        } = &self.mode
        {
            let pe = now.duration_since(*pulse_at).as_secs_f32();
            if pe < 0.22 && *edge_bump != 0.0 {
                let env = (1.0 - pe / 0.22).powi(2);
                let wave = (pe * 28.0).sin();
                dx_log = *edge_bump * 3.5 * env * wave;
                fw += 4.5 * env * wave.abs();
            }
        }

        // Clear the entire union damage rect inside the 2x buffer.
        let d0x = (clear_dmg.0 as f32 * s).floor().max(0.0) as i32;
        let d0y = (clear_dmg.1 as f32 * s).floor().max(0.0) as i32;
        let d1x = (clear_dmg.2 as f32 * s).ceil().min(bw as f32) as i32;
        let d1y = (clear_dmg.3 as f32 * s).ceil().min(bh as f32) as i32;
        for y in d0y..d1y {
            let start = ((y as u32 * bw) as usize + d0x as usize) * 4;
            let len = ((d1x - d0x).max(0) as usize) * 4;
            if start + len <= canvas.len() {
                canvas[start..start + len].fill(0);
            }
        }

        let ox_log = (self.stage_w - fw) * 0.5 + dx_log;
        let oy_log = self.stage_top;

        if let Some(tile) = self.styled_tile(now, fw, fh, s, font, clock_text, t_s) {
            let (x, y) = ((ox_log * s).round() as i32, (oy_log * s).round() as i32);
            tile.place(canvas, bw, bh, x, y, s, 0, 1.0);
            return;
        }

        // Subtle rim tint ONLY for charging/critical status cues; interior stays
        // 100% pure solid black (#000000) with zero textures or decorative finishes.
        let rim_rgb: [f32; 3] = match &self.mode {
            Mode::Power {
                plugged: true,
                started,
                ..
            } => {
                let age = now.duration_since(*started).as_secs_f32();
                let pulse = (1.0 - (age / 1.1).min(1.0)).powi(2);
                [
                    38.0 + 18.0 * pulse,
                    40.0 + 140.0 * pulse,
                    42.0 + 88.0 * pulse,
                ]
            }
            Mode::Notif { entry, .. } if entry.urgency == Urgency::Critical => {
                let pulse = 0.55 + 0.45 * (t_s * 4.5).sin().abs();
                [130.0 + 96.0 * pulse, 58.0, 62.0]
            }
            _ => {
                let rv = 36.0 + 20.0 * hover_glow.clamp(0.0, 1.0);
                [rv, rv, rv + 2.0]
            }
        };

        // 1. Soft ambient drop shadow beneath the capsule.
        {
            let blur = 5.5f32;
            let off_y = 1.6f32;
            let sx0 = ((ox_log - blur) * s).floor().max(0.0) as i32;
            let sx1 = ((ox_log + fw + blur) * s).ceil().min(bw as f32) as i32;
            let sy0 = ((oy_log - blur + off_y) * s).floor().max(0.0) as i32;
            let sy1 = ((oy_log + fh + blur + off_y) * s).ceil().min(bh as f32) as i32;
            let hw = fw * 0.5;
            let hh = fh * 0.5;
            for py in sy0..sy1 {
                let ly = (py as f32 + 0.5) / s - (oy_log + off_y);
                let qy = (ly - hh).abs() - (hh - fr);
                for px in sx0..sx1 {
                    let lx = (px as f32 + 0.5) / s - ox_log;
                    let qx = (lx - hw).abs() - (hw - fr);
                    // Pixels inside the solid capsule cannot cast an exterior shadow.
                    if qx <= 0.0 && qy <= fr {
                        continue;
                    }
                    let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - fr;
                    if d <= 0.0 || d > blur {
                        continue;
                    }
                    let u = 1.0 - d / blur;
                    let sa = u * u * 0.35;
                    if sa <= 0.004 {
                        continue;
                    }
                    let i = ((py as u32 * bw + px as u32) * 4) as usize;
                    canvas[i] = 0;
                    canvas[i + 1] = 0;
                    canvas[i + 2] = 0;
                    canvas[i + 3] = (sa * 255.0).clamp(0.0, 255.0) as u8;
                }
            }
        }

        // 2. Razor-sharp 2x SDF pure solid black (#000000) capsule + crisp 1 px rim.
        {
            let x0 = ((ox_log - 1.5) * s).floor().max(0.0) as i32;
            let x1 = ((ox_log + fw + 1.5) * s).ceil().min(bw as f32) as i32;
            let y0 = ((oy_log - 1.5) * s).floor().max(0.0) as i32;
            let y1 = ((oy_log + fh + 1.5) * s).ceil().min(bh as f32) as i32;
            let hw = fw * 0.5;
            let hh = fh * 0.5;
            for py in y0..y1 {
                let ly = (py as f32 + 0.5) / s - oy_log;
                let qy = (ly - hh).abs() - (hh - fr);
                for px in x0..x1 {
                    let lx = (px as f32 + 0.5) / s - ox_log;
                    let qx = (lx - hw).abs() - (hw - fr);
                    // Skip distance, rim and blending math in the opaque centre.
                    if qx <= 0.0 && qy < fr - 1.0 {
                        let i = ((py as u32 * bw + px as u32) * 4) as usize;
                        canvas[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
                        continue;
                    }
                    let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - fr;
                    let cov = (0.5 - d * s).clamp(0.0, 1.0);
                    if cov <= 0.002 {
                        continue;
                    }
                    let i = ((py as u32 * bw + px as u32) * 4) as usize;
                    let inv = 1.0 - cov;
                    let mut out_r = 0.0f32;
                    let mut out_g = 0.0f32;
                    let mut out_b = 0.0f32;
                    if d <= 0.2 && d >= -0.9 {
                        let band = (1.0 - (d + 0.35).abs() / 0.55).clamp(0.0, 1.0);
                        let ra = band * 0.72;
                        out_r = rim_rgb[0] * ra;
                        out_g = rim_rgb[1] * ra;
                        out_b = rim_rgb[2] * ra;
                    }
                    canvas[i] = (canvas[i] as f32 * inv + out_b * cov).round() as u8;
                    canvas[i + 1] = (canvas[i + 1] as f32 * inv + out_g * cov).round() as u8;
                    canvas[i + 2] = (canvas[i + 2] as f32 * inv + out_r * cov).round() as u8;
                    canvas[i + 3] = ((cov + canvas[i + 3] as f32 / 255.0 * inv) * 255.0)
                        .clamp(0.0, 255.0) as u8;
                }
            }
        }

        // Content fade-in with gentle vertical settle.
        let ce = now.duration_since(self.content_started).as_secs_f32();
        let mut content_op = smooth01((ce - 0.03) / 0.17);
        // Immediate fade-in for small/static modes like MediaPill.
        if matches!(self.mode, Mode::MediaPill) { content_op = 1.0; }
        let settle_y = (1.0 - content_op) * 2.5 * s;

        let cx_px = ox_log * s;
        let cy_px = oy_log * s;
        let cw_px = fw * s;
        let ch_px = fh * s;

        let icon_font = alert_icon_font();
        let reg = design::ui_regular();

        match &self.mode {
            Mode::Idle => {
                // Only fade the clock back in once the pill has nearly compacted
                // to resting height/width (never floats alone in a wide box).
                let h_fit = ((self.pill_h + 10.0 - fh) / 10.0).clamp(0.0, 1.0);
                let w_fit = ((self.pill_w + 50.0 - fw) / 50.0).clamp(0.0, 1.0);
                let op = smooth01(h_fit * w_fit);
                if op > 0.01 {
                    let st = design::Style::new(clock_px_log * s, [248, 248, 250]);
                    draw_text_opacity(
                        canvas,
                        bw,
                        bh,
                        clock_font,
                        clock_text,
                        cx_px + cw_px * 0.5,
                        cy_px + ch_px * 0.5,
                        st,
                        op,
                        true,
                    );
                }
            }
            Mode::MediaPill => {
                let op = content_op;
                if cw_px > 96.0 * s && op > 0.01 {
                    let art_sz = (fh - 8.0).clamp(14.0, 18.0) * s;
                    let art_x = cx_px + 7.0 * s;
                    let art_y = cy_px + (ch_px - art_sz) * 0.5;
                    if let Some(rgba) = &self.media_artwork {
                        notifications::blit_rgba_rounded(
                            canvas, bw, bh, rgba, 36, 36, art_x, art_y, art_sz, art_sz, 4.5 * s, op,
                        );
                    } else if let Some(ifont) = icon_font {
                        notifications::draw_glyph_centred(
                            canvas,
                            bw,
                            bh,
                            ifont,
                            '\u{E405}',
                            13.0 * s,
                            art_x + art_sz * 0.5,
                            art_y + art_sz * 0.5,
                            self.media_accent,
                            op,
                        );
                    }
                    let clock_st =
                        design::Style::new((clock_px_log - 0.3).max(10.5) * s, [246, 246, 248]);
                    draw_text_opacity(
                        canvas,
                        bw,
                        bh,
                        clock_font,
                        clock_text,
                        cx_px + cw_px * 0.5,
                        cy_px + ch_px * 0.5,
                        clock_st,
                        op,
                        true,
                    );
                    draw_eq_bars(
                        canvas,
                        bw,
                        bh,
                        cx_px + cw_px - 25.0 * s,
                        cy_px + ch_px * 0.5,
                        4,
                        13.0 * s,
                        2.1 * s,
                        2.1 * s,
                        t_s,
                        self.media_accent,
                        op,
                    );
                } else {
                    let clock_st = design::Style::new(clock_px_log * s, [246, 246, 248]);
                    draw_text_opacity(
                        canvas,
                        bw,
                        bh,
                        clock_font,
                        clock_text,
                        cx_px + cw_px * 0.5,
                        cy_px + ch_px * 0.5,
                        clock_st,
                        1.0,
                        true,
                    );
                }
            }
            Mode::MediaToast {
                title,
                artist,
                artwork,
                accent,
                ..
            } => {
                if cw_px < 180.0 * s || content_op <= 0.01 {
                    return;
                }
                let op = content_op;
                let art_sz = 38.0 * s;
                let art_x = cx_px + 13.0 * s;
                let art_y = cy_px + (ch_px - art_sz) * 0.5 + settle_y * 0.4;
                if let Some(rgba) = artwork {
                    notifications::blit_rgba_rounded(
                        canvas, bw, bh, rgba, 36, 36, art_x, art_y, art_sz, art_sz, 10.0 * s, op,
                    );
                } else {
                    design::fill_rr_alpha(
                        canvas,
                        bw,
                        bh,
                        art_x,
                        art_y,
                        art_sz,
                        art_sz,
                        10.0 * s,
                        [255, 255, 255],
                        0.09 * op,
                    );
                    if let Some(ifont) = icon_font {
                        notifications::draw_glyph_centred(
                            canvas,
                            bw,
                            bh,
                            ifont,
                            '\u{E405}',
                            20.0 * s,
                            art_x + art_sz * 0.5,
                            art_y + art_sz * 0.5,
                            *accent,
                            op,
                        );
                    }
                }
                let tx = art_x + art_sz + 12.0 * s;
                let max_tw = (cx_px + cw_px - 44.0 * s - tx).max(30.0);
                let title_st = design::Style::new(13.0 * s, [246, 246, 248]);
                let artist_st = design::Style::new(11.0 * s, [164, 168, 178]);
                let t_ell = design::ellipsize(font, title, max_tw, title_st);
                let a_ell = design::ellipsize(reg, artist, max_tw, artist_st);
                draw_text_opacity(
                    canvas,
                    bw,
                    bh,
                    font,
                    &t_ell,
                    tx,
                    cy_px + 22.0 * s + settle_y * 0.35,
                    title_st,
                    op,
                    false,
                );
                if !a_ell.is_empty() {
                    draw_text_opacity(
                        canvas,
                        bw,
                        bh,
                        reg,
                        &a_ell,
                        tx,
                        cy_px + 38.5 * s + settle_y * 0.35,
                        artist_st,
                        op,
                        false,
                    );
                }
                draw_eq_bars(
                    canvas,
                    bw,
                    bh,
                    cx_px + cw_px - 35.0 * s,
                    cy_px + ch_px * 0.5,
                    5,
                    18.5 * s,
                    2.4 * s,
                    2.3 * s,
                    t_s,
                    *accent,
                    op,
                );
            }
            Mode::Hud {
                kind,
                displayed,
                pulse_at,
                ..
            } => {
                if cw_px < 130.0 * s || content_op <= 0.01 {
                    return;
                }
                let op = content_op;
                let pe = now.duration_since(*pulse_at).as_secs_f32();
                let icon_pop = if pe < 0.20 {
                    1.0 + 0.14 * (1.0 - pe / 0.20).powi(2) * (pe * 24.0).sin().max(0.0)
                } else {
                    1.0
                };
                match kind {
                    HudEvent::ScreenOff => {
                        if let Some(ifont) = icon_font {
                            notifications::draw_glyph_centred(
                                canvas,
                                bw,
                                bh,
                                ifont,
                                '\u{E646}',
                                18.0 * s * icon_pop,
                                cx_px + 26.0 * s,
                                cy_px + ch_px * 0.5,
                                [190, 194, 204],
                                op,
                            );
                        }
                        let st = design::Style::new(12.5 * s, [232, 234, 238]);
                        draw_text_opacity(
                            canvas,
                            bw,
                            bh,
                            font,
                            "Display off",
                            cx_px + cw_px * 0.5 + 8.0 * s,
                            cy_px + ch_px * 0.5,
                            st,
                            op,
                            true,
                        );
                    }
                    HudEvent::Brightness { pct } => {
                        let glyph = if *pct < 33.0 {
                            '\u{E1AD}' // brightness_low
                        } else if *pct > 72.0 {
                            '\u{E1AC}' // brightness_high
                        } else {
                            '\u{E3AB}' // brightness_6
                        };
                        if let Some(ifont) = icon_font {
                            notifications::draw_glyph_centred(
                                canvas,
                                bw,
                                bh,
                                ifont,
                                glyph,
                                18.0 * s * icon_pop,
                                cx_px + 21.0 * s,
                                cy_px + ch_px * 0.5,
                                [252, 240, 198],
                                op,
                            );
                        }
                        let bar_x = cx_px + 39.0 * s;
                        let bar_w = cw_px - 91.0 * s;
                        let bar_h = 5.5 * s;
                        let bar_y = cy_px + (ch_px - bar_h) * 0.5;
                        draw_liquid_bar(
                            canvas,
                            bw,
                            bh,
                            bar_x,
                            bar_y,
                            bar_w,
                            bar_h,
                            *displayed,
                            [252, 242, 206],
                            op,
                        );
                        let label = format!("{}%", pct.round() as i32);
                        let st = design::Style::new(11.5 * s, [238, 240, 244]);
                        draw_text_right_opacity(
                            canvas,
                            bw,
                            bh,
                            font,
                            &label,
                            cx_px + cw_px - 15.0 * s,
                            cy_px + ch_px * 0.5,
                            st,
                            op,
                        );
                    }
                    HudEvent::Volume { pct, muted } => {
                        let glyph = if *muted || *pct <= 0.1 {
                            '\u{E04F}' // volume_off
                        } else if *pct < 35.0 {
                            '\u{E04E}' // volume_mute
                        } else if *pct < 68.0 {
                            '\u{E04D}' // volume_down
                        } else {
                            '\u{E050}' // volume_up
                        };
                        let accent_col = if *muted {
                            [248, 113, 113]
                        } else if *pct > 100.0 {
                            [251, 191, 36]
                        } else {
                            [170, 208, 255]
                        };
                        let bar_col = if *muted {
                            [248, 113, 113]
                        } else if *pct > 100.0 {
                            [251, 191, 36]
                        } else {
                            [242, 245, 252]
                        };
                        if let Some(ifont) = icon_font {
                            notifications::draw_glyph_centred(
                                canvas,
                                bw,
                                bh,
                                ifont,
                                glyph,
                                18.0 * s * icon_pop,
                                cx_px + 21.0 * s,
                                cy_px + ch_px * 0.5,
                                accent_col,
                                op,
                            );
                        }
                        let bar_x = cx_px + 39.0 * s;
                        let bar_w = cw_px - 94.0 * s;
                        let bar_h = 5.5 * s;
                        let bar_y = cy_px + (ch_px - bar_h) * 0.5;
                        draw_liquid_bar(
                            canvas, bw, bh, bar_x, bar_y, bar_w, bar_h, *displayed, bar_col, op,
                        );
                        let label = if *muted {
                            "Mute".to_string()
                        } else {
                            format!("{}%", pct.round() as i32)
                        };
                        let st = design::Style::new(
                            11.5 * s,
                            if *muted {
                                [248, 113, 113]
                            } else {
                                [238, 240, 244]
                            },
                        );
                        draw_text_right_opacity(
                            canvas,
                            bw,
                            bh,
                            font,
                            &label,
                            cx_px + cw_px - 15.0 * s,
                            cy_px + ch_px * 0.5,
                            st,
                            op,
                        );
                    }
                    HudEvent::Power { .. } => {}
                }
            }
            Mode::Power {
                plugged,
                pct,
                watts,
                started,
                ..
            } => {
                if cw_px < 150.0 * s || content_op <= 0.01 {
                    return;
                }
                let op = content_op;
                let age = now.duration_since(*started).as_secs_f32();
                let accent = if *plugged {
                    [52, 211, 153] // crisp emerald
                } else {
                    [251, 191, 36] // warm amber
                };
                let pulse = (1.0 - (age / 0.85).min(1.0)).powi(2);
                let ic_cx = cx_px + 24.0 * s;
                let ic_cy = cy_px + ch_px * 0.5;
                if *plugged && pulse > 0.02 {
                    let hr = (10.0 + 6.5 * (1.0 - pulse)) * s;
                    design::fill_rr_alpha(
                        canvas,
                        bw,
                        bh,
                        ic_cx - hr,
                        ic_cy - hr,
                        hr * 2.0,
                        hr * 2.0,
                        hr,
                        accent,
                        0.26 * pulse * op,
                    );
                }
                if let Some(ifont) = icon_font {
                    let glyph = if *plugged { '\u{EA0B}' } else { '\u{E1A5}' };
                    notifications::draw_glyph_centred(
                        canvas,
                        bw,
                        bh,
                        ifont,
                        glyph,
                        (19.0 + 2.5 * pulse) * s,
                        ic_cx,
                        ic_cy,
                        accent,
                        op,
                    );
                }
                let title = if *plugged {
                    if *pct >= 100 {
                        "Fully charged"
                    } else {
                        "Charging"
                    }
                } else {
                    "On battery"
                };
                let sub = if *plugged {
                    match watts {
                        Some(w) if *w > 0 => format!("Plugged in · {w} W"),
                        _ => "Plugged in".to_string(),
                    }
                } else {
                    "AC disconnected".to_string()
                };
                let tx = cx_px + 42.0 * s;
                draw_text_opacity(
                    canvas,
                    bw,
                    bh,
                    font,
                    title,
                    tx,
                    cy_px + 15.5 * s + settle_y * 0.25,
                    design::Style::new(12.0 * s, [246, 246, 248]),
                    op,
                    false,
                );
                draw_text_opacity(
                    canvas,
                    bw,
                    bh,
                    reg,
                    &sub,
                    tx,
                    cy_px + 30.0 * s + settle_y * 0.25,
                    design::Style::new(10.0 * s, [156, 163, 175]),
                    op,
                    false,
                );

                // Right: percentage + crisp hollow-bordered miniature liquid battery gauge.
                let bat_w = 27.0 * s;
                let bat_h = 13.5 * s;
                let bat_x = cx_px + cw_px - 17.5 * s - bat_w;
                let bat_y = cy_px + (ch_px - bat_h) * 0.5;
                let fill_anim = Easing::spring_at(0.66, 19.0, 0.50, (age / 0.50).clamp(0.0, 1.0));
                let shown_frac = (*pct as f32 / 100.0) * fill_anim.clamp(0.0, 1.04).min(1.0);
                // Crisp outer stroke ring (1.2px)
                stroke_rr_2x(
                    canvas,
                    bw,
                    bh,
                    bat_x,
                    bat_y,
                    bat_w,
                    bat_h,
                    3.8 * s,
                    1.15 * s,
                    [255, 255, 255],
                    0.38 * op,
                );
                // Battery cap nub
                design::fill_rr_alpha(
                    canvas,
                    bw,
                    bh,
                    bat_x + bat_w + 1.4 * s,
                    bat_y + 3.8 * s,
                    2.0 * s,
                    5.9 * s,
                    1.0 * s,
                    [255, 255, 255],
                    0.34 * op,
                );
                // Liquid inner fill
                let pad = 2.3 * s;
                let iw = ((bat_w - pad * 2.0) * shown_frac).max(2.0 * s);
                design::fill_rr_alpha(
                    canvas,
                    bw,
                    bh,
                    bat_x + pad,
                    bat_y + pad,
                    iw,
                    bat_h - pad * 2.0,
                    2.0 * s,
                    accent,
                    0.96 * op,
                );

                let pct_str = format!("{}%", pct);
                draw_text_right_opacity(
                    canvas,
                    bw,
                    bh,
                    font,
                    &pct_str,
                    bat_x - 6.5 * s,
                    cy_px + ch_px * 0.5,
                    design::Style::new(12.0 * s, accent),
                    op,
                );
            }
            Mode::Notif {
                entry,
                lines,
                remaining_ms,
                paused,
                hover_close,
                ..
            } => {
                if cw_px < 200.0 * s || content_op <= 0.01 {
                    return;
                }
                let op = content_op;
                let icon_sz = 38.0 * s;
                let icon_x = cx_px + 13.5 * s;
                let icon_y = cy_px + (ch_px - icon_sz) * 0.5 + settle_y * 0.3;
                if let Some(rgba) = &entry.icon {
                    notifications::blit_rgba_rounded(
                        canvas,
                        bw,
                        bh,
                        rgba,
                        ICON_PX as u32,
                        ICON_PX as u32,
                        icon_x,
                        icon_y,
                        icon_sz,
                        icon_sz,
                        10.5 * s,
                        op,
                    );
                } else {
                    let bg_col = if entry.urgency == Urgency::Critical {
                        [248, 113, 113]
                    } else {
                        [255, 255, 255]
                    };
                    design::fill_rr_alpha(
                        canvas,
                        bw,
                        bh,
                        icon_x,
                        icon_y,
                        icon_sz,
                        icon_sz,
                        10.5 * s,
                        bg_col,
                        if entry.urgency == Urgency::Critical {
                            0.16 * op
                        } else {
                            0.085 * op
                        },
                    );
                    if let Some(ifont) = icon_font {
                        let ic_col = if entry.urgency == Urgency::Critical {
                            [248, 113, 113]
                        } else {
                            [235, 238, 245]
                        };
                        let glyph = notifications::fallback_glyph(
                            &entry.app_name,
                            &entry.summary,
                            entry.urgency,
                        );
                        notifications::draw_glyph_centred(
                            canvas,
                            bw,
                            bh,
                            ifont,
                            glyph,
                            19.5 * s,
                            icon_x + icon_sz * 0.5,
                            icon_y + icon_sz * 0.5,
                            ic_col,
                            op,
                        );
                    }
                }

                let tx = icon_x + icon_sz + 11.5 * s;
                let max_tw = (cx_px + cw_px - 44.0 * s - tx).max(40.0);
                let queued = notifications::queued_banner_count();
                let meta = if queued > 0 {
                    format!("{} · +{} more", entry.app_name, queued)
                } else {
                    entry.app_name.clone()
                };
                let meta_st = design::Style::new(
                    9.8 * s,
                    if entry.urgency == Urgency::Critical {
                        [248, 113, 113]
                    } else {
                        [142, 148, 158]
                    },
                );
                let title_st = design::Style::new(12.8 * s, [248, 248, 250]);
                let body_st = design::Style::new(11.3 * s, [192, 196, 206]);

                let meta_s = design::ellipsize(reg, &meta, max_tw, meta_st);
                let title_s = design::ellipsize(font, &entry.summary, max_tw, title_st);

                if lines.len() >= 2 {
                    draw_text_opacity(
                        canvas,
                        bw,
                        bh,
                        reg,
                        &meta_s,
                        tx,
                        cy_px + 15.5 * s + settle_y * 0.25,
                        meta_st,
                        op,
                        false,
                    );
                    draw_text_opacity(
                        canvas,
                        bw,
                        bh,
                        font,
                        &title_s,
                        tx,
                        cy_px + 31.5 * s + settle_y * 0.25,
                        title_st,
                        op,
                        false,
                    );
                    draw_text_opacity(
                        canvas,
                        bw,
                        bh,
                        reg,
                        &lines[0],
                        tx,
                        cy_px + 48.0 * s + settle_y * 0.25,
                        body_st,
                        op,
                        false,
                    );
                    draw_text_opacity(
                        canvas,
                        bw,
                        bh,
                        reg,
                        &lines[1],
                        tx,
                        cy_px + 62.5 * s + settle_y * 0.25,
                        body_st,
                        op,
                        false,
                    );
                } else {
                    let y_off = if lines.is_empty() { 6.5 * s } else { 0.0 };
                    draw_text_opacity(
                        canvas,
                        bw,
                        bh,
                        reg,
                        &meta_s,
                        tx,
                        cy_px + 16.5 * s + y_off + settle_y * 0.25,
                        meta_st,
                        op,
                        false,
                    );
                    draw_text_opacity(
                        canvas,
                        bw,
                        bh,
                        font,
                        &title_s,
                        tx,
                        cy_px + 32.5 * s + y_off + settle_y * 0.25,
                        title_st,
                        op,
                        false,
                    );
                    if let Some(l0) = lines.first() {
                        draw_text_opacity(
                            canvas,
                            bw,
                            bh,
                            reg,
                            l0,
                            tx,
                            cy_px + 48.5 * s + settle_y * 0.25,
                            body_st,
                            op,
                            false,
                        );
                    }
                }

                // Right circular close button with sleek SDF countdown arc ring.
                let bx = cx_px + cw_px - 22.0 * s;
                let by = cy_px + ch_px * 0.5;
                let ba = if *hover_close { 0.22 } else { 0.08 };
                design::fill_rr_alpha(
                    canvas,
                    bw,
                    bh,
                    bx - 10.5 * s,
                    by - 10.5 * s,
                    21.0 * s,
                    21.0 * s,
                    10.5 * s,
                    [255, 255, 255],
                    ba * op,
                );
                let frac =
                    (*remaining_ms as f32 / entry.timeout_ms.max(1) as f32).clamp(0.0, 1.0);
                let ring_col = if entry.urgency == Urgency::Critical {
                    [248, 113, 113]
                } else {
                    [255, 255, 255]
                };
                let ring_a = if *paused { 0.22 } else { 0.42 } * op;
                draw_countdown_ring(
                    canvas,
                    bw,
                    bh,
                    bx,
                    by,
                    11.5 * s,
                    1.4 * s,
                    frac,
                    ring_col,
                    ring_a,
                );
                if let Some(ifont) = icon_font {
                    let cc = if *hover_close {
                        [255, 255, 255]
                    } else {
                        [180, 185, 195]
                    };
                    notifications::draw_glyph_centred(
                        canvas,
                        bw,
                        bh,
                        ifont,
                        '\u{E5CD}',
                        12.0 * s,
                        bx,
                        by,
                        cc,
                        op,
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Local helpers
// ---------------------------------------------------------------------------

/// A style breaks the text its own way.
fn banner_height(body: &str, lines: usize) -> f32 {
    let two = crate::styles::two_lines(body, NOTIF_W - 63.0 - 44.0, design::ui_regular()).unwrap_or(lines >= 2);
    if two { NOTIF_H_2L } else { NOTIF_H_1L }
}

fn smooth01(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// A shared subset of Material Symbols Rounded covers all HUD, media and
/// notification icons. Loading the full font on the first alert cost ~21 MiB.
pub(crate) fn alert_icon_font() -> Option<&'static fontdue::Font> {
    static FONT: OnceLock<Option<fontdue::Font>> = OnceLock::new();
    FONT.get_or_init(|| {
        let bytes: &[u8] = include_bytes!("icons/MaterialSymbolsRounded-Alerts.ttf");
        fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).ok()
    }).as_ref()
}

#[allow(clippy::too_many_arguments)]
fn stroke_rr_2x(
    canvas: &mut [u8],
    bw: u32,
    bh: u32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    stroke: f32,
    rgb: [u8; 3],
    opacity: f32,
) {
    if opacity <= 0.004 || w <= 1.0 || h <= 1.0 {
        return;
    }
    let hw = w * 0.5;
    let hh = h * 0.5;
    let x0 = (x - 1.5).floor().max(0.0) as i32;
    let x1 = (x + w + 1.5).ceil().min(bw as f32) as i32;
    let y0 = (y - 1.5).floor().max(0.0) as i32;
    let y1 = (y + h + 1.5).ceil().min(bh as f32) as i32;
    for py in y0..y1 {
        let ly = py as f32 + 0.5 - y;
        let qy = (ly - hh).abs() - (hh - r);
        for px in x0..x1 {
            let lx = px as f32 + 0.5 - x;
            let qx = (lx - hw).abs() - (hw - r);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            let cov = (0.5 - (d + stroke * 0.5).abs() + stroke * 0.5).clamp(0.0, 1.0);
            if cov <= 0.002 {
                continue;
            }
            let a = cov * opacity;
            let i = ((py as u32 * bw + px as u32) * 4) as usize;
            let inv = 1.0 - a;
            canvas[i] = (canvas[i] as f32 * inv + rgb[2] as f32 * a).round() as u8;
            canvas[i + 1] = (canvas[i + 1] as f32 * inv + rgb[1] as f32 * a).round() as u8;
            canvas[i + 2] = (canvas[i + 2] as f32 * inv + rgb[0] as f32 * a).round() as u8;
            canvas[i + 3] =
                ((a + canvas[i + 3] as f32 / 255.0 * inv) * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_countdown_ring(
    canvas: &mut [u8],
    bw: u32,
    bh: u32,
    cx: f32,
    cy: f32,
    radius: f32,
    stroke: f32,
    frac: f32,
    rgb: [u8; 3],
    opacity: f32,
) {
    if frac <= 0.005 || opacity <= 0.004 {
        return;
    }
    let pad = radius + stroke + 2.0;
    let x0 = (cx - pad).floor().max(0.0) as i32;
    let x1 = (cx + pad).ceil().min(bw as f32) as i32;
    let y0 = (cy - pad).floor().max(0.0) as i32;
    let y1 = (cy + pad).ceil().min(bh as f32) as i32;
    let sweep = frac.clamp(0.0, 1.0) * TAU;
    let half_s = stroke * 0.5;
    for py in y0..y1 {
        let dy = py as f32 + 0.5 - cy;
        for px in x0..x1 {
            let dx = px as f32 + 0.5 - cx;
            let dist = dx.hypot(dy);
            let ring_cov = (half_s + 0.5 - (dist - radius).abs()).clamp(0.0, 1.0);
            if ring_cov <= 0.002 {
                continue;
            }
            // Clockwise starting at 12 o'clock (-PI/2)
            let mut ang = dy.atan2(dx) + FRAC_PI_2;
            if ang < 0.0 {
                ang += TAU;
            }
            if ang > sweep {
                continue;
            }
            let a = ring_cov * opacity;
            let i = ((py as u32 * bw + px as u32) * 4) as usize;
            let inv = 1.0 - a;
            canvas[i] = (canvas[i] as f32 * inv + rgb[2] as f32 * a).round() as u8;
            canvas[i + 1] = (canvas[i + 1] as f32 * inv + rgb[1] as f32 * a).round() as u8;
            canvas[i + 2] = (canvas[i + 2] as f32 * inv + rgb[0] as f32 * a).round() as u8;
            canvas[i + 3] =
                ((a + canvas[i + 3] as f32 / 255.0 * inv) * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_liquid_bar(
    canvas: &mut [u8],
    bw: u32,
    bh: u32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    frac: f32,
    rgb: [u8; 3],
    opacity: f32,
) {
    let r = h * 0.5;
    design::fill_rr_alpha(
        canvas,
        bw,
        bh,
        x,
        y,
        w,
        h,
        r,
        [255, 255, 255],
        0.16 * opacity,
    );
    let fw = (w * frac.clamp(0.0, 1.0)).max(0.0);
    if fw > 1.0 {
        design::fill_rr_alpha(
            canvas,
            bw,
            bh,
            x,
            y,
            fw.max(h).min(w),
            h,
            r,
            rgb,
            0.96 * opacity,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_eq_bars(
    canvas: &mut [u8],
    bw: u32,
    bh: u32,
    x0: f32,
    cy: f32,
    n: usize,
    max_h: f32,
    bar_w: f32,
    gap: f32,
    t: f32,
    rgb: [u8; 3],
    opacity: f32,
) {
    let r = bar_w * 0.5;
    for i in 0..n {
        let fi = i as f32;
        let wave = (t * (5.2 + fi * 1.15) + fi * 1.7).sin() * 0.5 + 0.5;
        let wave2 = (t * (3.1 + fi * 0.7) + fi * 2.9).cos() * 0.5 + 0.5;
        let amp = (0.24 + 0.76 * (wave * 0.65 + wave2 * 0.35)).clamp(0.22, 1.0);
        let bh_bar = (max_h * amp).max(bar_w * 1.1);
        let bx = x0 + fi * (bar_w + gap);
        let by = cy - bh_bar * 0.5;
        design::fill_rr_alpha(
            canvas,
            bw,
            bh,
            bx,
            by,
            bar_w,
            bh_bar,
            r,
            rgb,
            0.95 * opacity,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_opacity(
    canvas: &mut [u8],
    bw: u32,
    bh: u32,
    font: &fontdue::Font,
    s: &str,
    x: f32,
    cy: f32,
    st: design::Style,
    opacity: f32,
    center: bool,
) {
    if opacity <= 0.004 || s.is_empty() {
        return;
    }
    let alpha = opacity.clamp(0.0, 1.0);
    if alpha >= 0.99 {
        if center {
            design::text_mid_c(canvas, bw, bh, font, s, x, cy, st);
        } else {
            design::text_mid(canvas, bw, bh, font, s, x, cy, st);
        }
        return;
    }
    let w_est = (design::width(font, s, st) + 8.0).ceil().max(4.0) as u32;
    let h_est = (design::line_h(font, st) + 8.0).ceil().max(4.0) as u32;
    let mut tmp = vec![0u8; (w_est * h_est * 4) as usize];
    if center {
        design::text_mid_c(
            &mut tmp,
            w_est,
            h_est,
            font,
            s,
            w_est as f32 * 0.5,
            h_est as f32 * 0.5,
            st,
        );
    } else {
        design::text_mid(&mut tmp, w_est, h_est, font, s, 2.0, h_est as f32 * 0.5, st);
    }
    let ox = if center {
        (x - w_est as f32 * 0.5).round() as i32
    } else {
        (x - 2.0).round() as i32
    };
    let oy = (cy - h_est as f32 * 0.5).round() as i32;
    for py in 0..h_est as i32 {
        let dy = oy + py;
        if dy < 0 || dy >= bh as i32 {
            continue;
        }
        for px in 0..w_est as i32 {
            let dx = ox + px;
            if dx < 0 || dx >= bw as i32 {
                continue;
            }
            let si = ((py as u32 * w_est + px as u32) * 4) as usize;
            let sa = (tmp[si + 3] as f32 / 255.0) * alpha;
            if sa <= 0.002 {
                continue;
            }
            let di = ((dy as u32 * bw + dx as u32) * 4) as usize;
            let inv = 1.0 - sa;
            canvas[di] = (canvas[di] as f32 * inv + tmp[si] as f32 * alpha)
                .round()
                .min(255.0) as u8;
            canvas[di + 1] = (canvas[di + 1] as f32 * inv + tmp[si + 1] as f32 * alpha)
                .round()
                .min(255.0) as u8;
            canvas[di + 2] = (canvas[di + 2] as f32 * inv + tmp[si + 2] as f32 * alpha)
                .round()
                .min(255.0) as u8;
            canvas[di + 3] =
                ((sa + canvas[di + 3] as f32 / 255.0 * inv) * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_right_opacity(
    canvas: &mut [u8],
    bw: u32,
    bh: u32,
    font: &fontdue::Font,
    s: &str,
    rx: f32,
    cy: f32,
    st: design::Style,
    opacity: f32,
) {
    let w = design::width(font, s, st);
    draw_text_opacity(canvas, bw, bh, font, s, rx - w, cy, st, opacity, false);
}

fn wrap_lines(
    font: &fontdue::Font,
    text: &str,
    max_w: f32,
    st: design::Style,
    max_lines: usize,
) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() || max_lines == 0 {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in trimmed.split_whitespace() {
        let cand = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if design::width(font, &cand, st) <= max_w {
            cur = cand;
        } else if lines.len() + 1 >= max_lines {
            let rem = if cur.is_empty() {
                word.to_string()
            } else {
                cand
            };
            lines.push(design::ellipsize(font, &rem, max_w, st));
            return lines;
        } else {
            if !cur.is_empty() {
                lines.push(cur);
            }
            cur = word.to_string();
        }
    }
    if !cur.is_empty() {
        lines.push(design::ellipsize(font, &cur, max_w, st));
    }
    lines
}

fn extract_artwork_accent(rgba: Option<&[u8]>) -> [u8; 3] {
    let Some(px) = rgba else {
        return [168, 206, 255];
    };
    let mut sr = 0f32;
    let mut sg = 0f32;
    let mut sb = 0f32;
    let mut wt = 0f32;
    for p in px.chunks_exact(4).step_by(3) {
        if p[3] < 128 {
            continue;
        }
        let r = p[0] as f32;
        let g = p[1] as f32;
        let b = p[2] as f32;
        let maxc = r.max(g).max(b);
        let minc = r.min(g).min(b);
        let sat = if maxc > 1.0 {
            (maxc - minc) / maxc
        } else {
            0.0
        };
        let lum = (r + g + b) / 3.0;
        let w = (0.15 + sat * 2.5) * if lum > 40.0 && lum < 235.0 { 1.0 } else { 0.25 };
        sr += r * w;
        sg += g * w;
        sb += b * w;
        wt += w;
    }
    if wt <= 0.1 {
        return [168, 206, 255];
    }
    let mut r = sr / wt;
    let mut g = sg / wt;
    let mut b = sb / wt;
    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if lum < 145.0 && lum > 1.0 {
        let boost = (155.0 / lum).min(2.6);
        r = (r * boost).min(255.0);
        g = (g * boost).min(255.0);
        b = (b * boost).min(255.0);
    }
    [r.round() as u8, g.round() as u8, b.round() as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redraws_do_not_restart_collapse() {
        for (w, h, r) in [
            (POWER_W, POWER_H, POWER_H * 0.5),
            (NOTIF_W, NOTIF_H_2L, 24.0),
            (HUD_W, HUD_H, HUD_H * 0.5),
        ] {
            let mut pill = LiquidController::new(88.0, 26.0, 800.0, 6.0);
            pill.geom.snap(w, h, r);
            let start = Instant::now();
            pill.enter_mode(Mode::Idle, start);
            // Each draw syncs layout again between timer ticks.
            for frame in 0..14 {
                assert!(!pill.tick(start + Duration::from_millis(frame * 16)));
                pill.sync_base_geom(88.0, 26.0, 800.0, 6.0);
                assert_eq!(pill.geom.started, start);
            }
            assert!(pill.tick(start + Duration::from_millis(224)));
            assert_eq!(pill.current_geom(), (88.0, 26.0, 13.0));
            assert!(!pill.needs_tick());
        }
    }
}
