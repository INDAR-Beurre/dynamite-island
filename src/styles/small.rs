//! Everything the island shows that is not one of the eight menus: the pill
//! at rest, dictation, brightness, sound and power, what is playing, arriving
//! notifications, the notification list, the tray menu and the two lists
//! behind Control Center's switches.
//!
//! Where things go is decided here, once, and agrees with the areas Classic
//! reacts to. What they look like is up to the style: it supplies the `Parts`.

use super::*;
use crate::controlcenter_panel as cc;
use crate::dictation_canvas::Status;
use crate::liquid::alert_icon_font;
use crate::notifications as notes;

pub const BARS: usize = 21;

/// How a line of text is meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Say {
    /// Heading in the island's own words, 20 px high.
    Head,
    /// The line that counts, 13 px.
    Title,
    Body,
    Note,
}

/// A symbol out of an icon font.
#[derive(Clone, Copy)]
pub struct Sign<'f> { pub font: Option<&'f fontdue::Font>, pub ch: char }

fn sign(ch: char) -> Sign<'static> { Sign { font: alert_icon_font(), ch } }

/// The pieces small surfaces are put together from. Logical px throughout.
pub trait Parts {
    /// Corner size of a surface `h` high.
    fn bend(&self, h: f32) -> f32;
    /// One line, shortened to `max`, centred on `cy`. Returns its width.
    #[allow(clippy::too_many_arguments)]
    fn say(&self, ui: &mut Ui, how: Say, at: At, x: f32, cy: f32, max: f32, text: &str, c: Rgb) -> f32;
    fn wide(&self, ui: &Ui, how: Say, text: &str) -> f32;
    /// The time, or another few numerals, as the pill shows them.
    fn figures(&self, ui: &mut Ui, text: &str, cx: f32, cy: f32);
    /// A symbol within `r`, in `c`; on a `plate`, that plate has the colour.
    fn mark(&self, ui: &mut Ui, sign: Sign, r: Rect, c: Rgb, plate: bool);
    /// A square picture of `n` px a side.
    fn art(&self, ui: &mut Ui, rgba: &[u8], n: u32, r: Rect);
    fn meter(&self, ui: &mut Ui, r: Rect, level: f32, c: Rgb);
    /// Music is playing. `t` in seconds.
    fn beat(&self, ui: &mut Ui, r: Rect, t: f32);
    /// The voice, as one level 0..1 per bar.
    fn wave(&self, ui: &mut Ui, r: Rect, bars: &[f32; BARS]);
    /// Working on it, within `r` of the middle.
    fn spin(&self, ui: &mut Ui, cx: f32, cy: f32, r: f32, t: f32);
    /// A card or button, in `on` or the quiet colour. Returns where its
    /// content goes and the ink to use on it.
    fn key(&self, ui: &mut Ui, r: Rect, t: Touch, on: Option<Rgb>) -> (Rect, Rgb);
    /// A stroke through `points`, drawn as far as `k`.
    fn stroke(&self, ui: &mut Ui, points: &[(f32, f32)], width: f32, c: Rgb, k: f32) {
        let len: f32 = points.windows(2).map(|p| dist(p[1].0 - p[0].0, p[1].1 - p[0].1)).sum();
        let mut left = len * k.clamp(0.0, 1.0);
        for p in points.windows(2) {
            let l = dist(p[1].0 - p[0].0, p[1].1 - p[0].1).max(1e-3);
            if left <= 0.0 { break; }
            let q = (left / l).min(1.0);
            ui.line(p[0].0, p[0].1, p[0].0 + (p[1].0 - p[0].0) * q, p[0].1 + (p[1].1 - p[0].1) * q, width, c, 1.0);
            left -= l;
        }
    }
}

/// What a small surface shows.
pub enum Small<'a> {
    /// `battery`: its level, and how far the pointer has brought it out.
    Pill { time: &'a str, battery: Option<(u8, f32)> },
    Lock,
    Playing { time: &'a str, cover: Option<&'a [u8]>, t: f32 },
    Song { title: &'a str, artist: &'a str, cover: Option<&'a [u8]>, t: f32 },
    Level { ch: char, level: f32, text: String, tone: Tone },
    ScreenOff,
    Power { plugged: bool, pct: u8, title: &'a str, sub: String, fill: f32 },
    Notice { entry: &'a notes::NotifEntry, more: usize, left: f32, close: bool },
    Voice { bars: [f32; BARS], status: Status, before: Status, since: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone { Light, Sound, Muted, Over }

/// A surface drawn and cut out, ready to be placed.
pub struct Tile { pub w: i32, pub h: i32, pub px: Vec<u8>, pub bg: Rgb, r: f32 }

// As an area; `said` makes text of them.
fn good(p: &ThemePalette) -> Rgb { readable(p.success, p.background, 1.7) }
fn bad(p: &ThemePalette) -> Rgb { readable(p.error, p.background, 2.4) }
fn warn(p: &ThemePalette) -> Rgb { readable(p.warning, p.background, 1.5) }
fn said(c: Rgb, p: &ThemePalette) -> Rgb { readable(c, p.background, 4.2) }

/// A frame is thinner round something small.
pub fn frame_width(full: f32, h: f32) -> f32 {
    let w = full * (0.5 + 0.5 * ((h - 90.0) / 60.0).clamp(0.0, 1.0));
    if moves().grid > 1.0 { (w * 0.5).round() * 2.0 } else { w }
}

fn blank(style: &dyn Style, w: f32, h: f32, s: f32) -> Tile {
    let bg = style.skin(&crate::design::palette()).background;
    let (pw, ph) = ((w * s).round().max(2.0) as i32, (h * s).round().max(2.0) as i32);
    Tile { w: pw, h: ph, px: [bg[2], bg[1], bg[0], 255].repeat((pw * ph) as usize), bg, r: 0.0 }
}

fn finish(tile: &mut Tile, style: &dyn Style, h: f32, s: f32, edge: Option<Rgb>) {
    tile.r = style.parts().bend(h).min(h * 0.5) * s;
    let frame = match (style.frame(), edge) {
        (Some((width, c)), e) => Some((frame_width(width, h), e.unwrap_or(c))),
        (None, Some(c)) => Some((1.5, c)),
        _ => None,
    };
    shape(&mut tile.px, tile.w, tile.h, style.corners(), tile.r, s, frame);
}

/// Draw `v` on a surface of `w` x `h` logical px at scale `s`, its content
/// `show` 0..1 visible. None in Classic.
pub fn tile(v: &Small, w: f32, h: f32, s: f32, font: &fontdue::Font, show: f32) -> Option<Tile> {
    let style = current()?;
    let mut t = blank(style, w, h, s);
    let skin = style.skin(&crate::design::palette());
    let edge = match v {
        Small::Notice { entry, .. } if entry.urgency == notes::Urgency::Critical => Some(bad(&skin)),
        _ => None,
    };
    if show > 0.004 {
        crate::design::verbatim(|| {
            let mut ui = Ui::new(&mut t.px, t.w as u32, t.h as u32, s, skin, font, None);
            draw_small(style.parts(), &mut ui, v, w, h);
        });
        t.fade(show);
    }
    finish(&mut t, style, h, s, edge);
    Some(t)
}

impl Tile {
    fn fade(&mut self, show: f32) {
        let k = (show.clamp(0.0, 1.0) * 256.0) as i32;
        if k >= 256 { return; }
        let bg = [self.bg[2] as i32, self.bg[1] as i32, self.bg[0] as i32];
        for p in self.px.chunks_exact_mut(4) {
            for c in 0..3 { p[c] = (bg[c] + (((p[c] as i32 - bg[c]) * k) >> 8)) as u8; }
        }
    }

    /// Lay the ink of `top` over this one, both being equally large.
    pub fn over(&mut self, top: &Tile, a: f32) {
        if (self.w, self.h) != (top.w, top.h) { return; }
        ink(&mut self.px, self.w, self.h, top, 0, 0, a);
    }

    /// Put it on the stage with its shadow. Nothing is drawn left of `from`.
    pub fn place(&self, dst: &mut [u8], bw: u32, bh: u32, x: i32, y: i32, s: f32, from: i32, a: f32) {
        let (bw, bh) = (bw as i32, bh as i32);
        let (w, h, r) = (self.w as f32, self.h as f32, self.r);
        let (blur, drop) = (5.5 * s, 1.6 * s);
        let m = (blur + drop).ceil() as i32;
        for py in (y - m).max(0)..(y + self.h + m).min(bh) {
            let v = (py as f32 + 0.5 - y as f32 - drop - h * 0.5).abs() - h * 0.5 + r;
            let inside = py >= y && py < y + self.h;
            let edge = r.ceil() as i32 + 1;
            let skip = if inside && self.w > 2 * edge { x + edge..x + self.w - edge } else { x..x };
            for px in (x - m).max(from).max(0)..(x + self.w + m).min(bw) {
                if skip.contains(&px) { continue; }
                let u = (px as f32 + 0.5 - x as f32 - w * 0.5).abs() - w * 0.5 + r;
                let d = dist(u.max(0.0), v.max(0.0)) + u.max(v).min(0.0) - r;
                let k = 1.0 - (d / blur).clamp(0.0, 1.0);
                let sa = k * k * 0.35 * a;
                if sa <= 0.004 { continue; }
                let p = &mut dst[((py * bw + px) * 4) as usize..][..4];
                for c in &mut p[..3] { *c = (*c as f32 * (1.0 - sa)) as u8; }
                p[3] = (255.0 * sa + p[3] as f32 * (1.0 - sa)) as u8;
            }
        }
        let k = (a.clamp(0.0, 1.0) * 256.0) as u32;
        for row in 0..self.h {
            let py = y + row;
            if py < 0 || py >= bh { continue; }
            for col in (from.max(0) - x).max(0)..self.w.min(bw - x) {
                let q = &self.px[((row * self.w + col) * 4) as usize..][..4];
                let p = &mut dst[((py * bw + x + col) * 4) as usize..][..4];
                if k >= 256 && q[3] == 255 { p.copy_from_slice(q); continue; }
                let keep = 255 * 256 - q[3] as u32 * k;
                for c in 0..4 { p[c] = ((q[c] as u32 * k * 255 + p[c] as u32 * keep + 32640) / 65280).min(255) as u8; }
            }
        }
    }
}

/// The part of `t` that differs from its ground, laid over `dst` at `x`, `y`.
pub fn ink(dst: &mut [u8], bw: i32, bh: i32, t: &Tile, x: i32, y: i32, a: f32) {
    let k = (a.clamp(0.0, 1.0) * 256.0) as i32;
    let bg = [t.bg[2], t.bg[1], t.bg[0], 255];
    for row in 0..t.h {
        for col in 0..t.w {
            let (px, py) = (x + col, y + row);
            if px < 0 || py < 0 || px >= bw || py >= bh { continue; }
            let q = &t.px[((row * t.w + col) * 4) as usize..][..4];
            if q[3] < 255 || q == bg { continue; }
            let p = &mut dst[((py * bw + px) * 4) as usize..][..4];
            for c in 0..3 { p[c] = (p[c] as i32 + (((q[c] as i32 - p[c] as i32) * k) >> 8)) as u8; }
        }
    }
}

/// The time alone, without the frame around it, for the way from the pill
/// into a menu and back.
pub fn time_tile(time: &str, w: f32, h: f32, s: f32, font: &fontdue::Font) -> Option<Tile> {
    let style = current()?;
    let mut t = blank(style, w, h, s);
    crate::design::verbatim(|| {
        let skin = style.skin(&crate::design::palette());
        let mut ui = Ui::new(&mut t.px, t.w as u32, t.h as u32, s, skin, font, None);
        draw_small(style.parts(), &mut ui, &Small::Pill { time, battery: None }, w, h);
    });
    Some(t)
}

/// An empty surface, for what the tray puts on it, and the ink to use there.
pub fn bare(w: f32, h: f32, s: f32) -> Option<(Tile, [Rgb; 2])> {
    let style = current()?;
    let skin = style.skin(&crate::design::palette());
    let mut t = blank(style, w, h, s);
    finish(&mut t, style, h, s, None);
    Some((t, [skin.foreground, skin.lead]))
}

/// Break `text` into at most `n` lines of `max` px; the last is shortened by
/// whoever draws it.
fn wrap(p: &dyn Parts, ui: &Ui, how: Say, text: &str, max: f32, n: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let full = lines.len() == n;
        match lines.last_mut() {
            Some(l) if full || p.wide(ui, how, &format!("{l} {word}")) <= max => {
                l.push(' ');
                l.push_str(word);
                // No point in measuring what will be cut off anyway.
                if full && l.chars().count() > 160 { break; }
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

/// Whether a notification needs the taller banner in this style.
pub fn two_lines(body: &str, max: f32, font: &fontdue::Font) -> Option<bool> {
    let style = current()?;
    let mut none = [0u8; 4];
    let ui = Ui::new(&mut none, 1, 1, 2.0, style.skin(&crate::design::palette()), font, None);
    Some(wrap(style.parts(), &ui, Say::Body, body, max, 2).len() > 1)
}

fn tick(p: &dyn Parts, ui: &mut Ui, cx: f32, cy: f32, r: f32, c: Rgb, k: f32) {
    p.stroke(ui, &[(cx - r * 0.75, cy + r * 0.05), (cx - r * 0.2, cy + r * 0.6), (cx + r * 0.8, cy - r * 0.55)], r * 0.36, c, k);
}

fn cross(p: &dyn Parts, ui: &mut Ui, cx: f32, cy: f32, r: f32, c: Rgb, k: f32) {
    p.stroke(ui, &[(cx - r, cy - r), (cx + r, cy + r)], r * 0.42, c, k * 2.0);
    p.stroke(ui, &[(cx + r, cy - r), (cx - r, cy + r)], r * 0.42, c, k * 2.0 - 1.0);
}

fn angle(p: &dyn Parts, ui: &mut Ui, cx: f32, cy: f32, dir: f32, r: f32, c: Rgb) {
    p.stroke(ui, &[(cx - dir * r * 0.5, cy - r), (cx + dir * r * 0.5, cy), (cx - dir * r * 0.5, cy + r)], r * 0.42, c, 1.0);
}

fn draw_small(p: &dyn Parts, ui: &mut Ui, v: &Small, w: f32, h: f32) {
    let mid = h * 0.5;
    let (fg, soft, lead, second) = (ui.pal.foreground, ui.pal.foreground_muted, ui.pal.lead, ui.pal.second);
    match v {
        Small::Pill { time, battery } => {
            let up = battery.map_or(0.0, |b| b.1);
            if up < 1.0 { p.figures(ui, time, w * 0.5, mid - h * up); }
            if let Some((pct, _)) = battery.filter(|b| b.1 > 0.0) { p.figures(ui, &format!("{pct}%"), w * 0.5, mid + h * (1.0 - up)); }
        }
        Small::Lock => {
            ui.arc(w * 0.5, mid - 2.0, 3.6, 1.8, std::f32::consts::PI, std::f32::consts::PI, false, fg, 1.0);
            ui.fill(rect(w * 0.5 - 6.0, mid - 1.5, 12.0, 8.0), fg, 1.0);
        }
        Small::Playing { time, cover, t } => {
            if w > 110.0 {
                let r = rect(9.0, mid - 9.0, 18.0, 18.0);
                match cover { Some(c) => p.art(ui, c, 36, r), None => p.mark(ui, sign('\u{E405}'), r, lead, false) }
                p.beat(ui, rect(w - 28.0, mid - 6.5, 18.0, 13.0), *t);
            }
            p.figures(ui, time, w * 0.5, mid);
        }
        Small::Song { title, artist, cover, t } => {
            let r = rect(13.0, mid - 19.0, 38.0, 38.0);
            match cover { Some(c) => p.art(ui, c, 36, r), None => p.mark(ui, sign('\u{E405}'), r, lead, true) }
            let (x, max) = (63.0, w - 63.0 - 50.0);
            let d = if artist.is_empty() { 0.0 } else { 9.0 };
            p.say(ui, Say::Title, At::Left, x, mid - d, max, title, fg);
            if d > 0.0 { p.say(ui, Say::Body, At::Left, x, mid + 9.5, max, artist, soft); }
            p.beat(ui, rect(w - 41.0, mid - 10.0, 27.0, 20.0), *t);
        }
        Small::Level { ch, level, text, tone } => {
            let c = match tone { Tone::Light => lead, Tone::Sound => second, Tone::Muted => bad(&ui.pal), Tone::Over => warn(&ui.pal) };
            p.mark(ui, sign(*ch), rect(10.0, mid - 11.0, 22.0, 22.0), c, false);
            let room = p.wide(ui, Say::Title, "100%").max(30.0);
            p.meter(ui, rect(39.0, mid - 9.0, w - 39.0 - room - 24.0, 18.0), *level, c);
            p.say(ui, Say::Title, At::Right, w - 14.0, mid, room + 4.0, text, if *tone == Tone::Muted { said(c, &ui.pal) } else { fg });
        }
        Small::ScreenOff => {
            p.mark(ui, sign('\u{E646}'), rect(15.0, mid - 11.0, 22.0, 22.0), soft, false);
            p.say(ui, Say::Title, At::Centre, w * 0.5 + 8.0, mid, w - 60.0, "Display off", fg);
        }
        Small::Power { plugged, pct, title, sub, fill } => {
            let c = if *plugged { good(&ui.pal) } else { warn(&ui.pal) };
            p.mark(ui, sign(if *plugged { '\u{EA0B}' } else { '\u{E1A5}' }), rect(11.0, mid - 12.0, 24.0, 24.0), c, true);
            let bar = rect(w - 15.0 - 44.0, mid - 8.0, 44.0, 16.0);
            p.meter(ui, bar, *pct as f32 / 100.0 * fill, c);
            let label = format!("{pct}%");
            let num = p.say(ui, Say::Title, At::Right, bar.x - 8.0, mid, 52.0, &label, fg);
            let max = bar.x - 14.0 - num - 43.0;
            p.say(ui, Say::Title, At::Left, 43.0, mid - 7.5, max, title, fg);
            p.say(ui, Say::Note, At::Left, 43.0, mid + 8.5, max, sub, soft);
        }
        Small::Notice { entry, more, left, close } => {
            let urgent = entry.urgency == notes::Urgency::Critical;
            let r = rect(13.0, mid - 19.0, 38.0, 38.0);
            emblem(p, ui, entry, r, urgent);
            let (x, max) = (63.0, w - 63.0 - 44.0);
            let app = if *more > 0 { format!("{} · +{} more", entry.app_name, more) } else { entry.app_name.clone() };
            let lines = wrap(p, ui, Say::Body, &entry.body, max, if h > 70.0 { 2 } else { 1 });
            let (pitch, n) = (if lines.len() > 1 { 15.5 } else { 16.0 }, lines.len() as f32 + 1.0);
            let mut y = mid - pitch * n * 0.5;
            p.say(ui, Say::Note, At::Left, x, y, max, &app, if urgent { said(bad(&ui.pal), &ui.pal) } else { soft });
            y += pitch;
            p.say(ui, Say::Title, At::Left, x, y, max, &entry.summary, fg);
            for l in &lines { y += pitch; p.say(ui, Say::Body, At::Left, x, y, max, l, mix(fg, soft, 0.5)); }
            // Close, and how long it will stay.
            let (cx, c) = (w - 22.0, if urgent { bad(&ui.pal) } else { lead });
            let t = Touch { hover: *close as u8 as f32, press: 0.0 };
            let (b, ink) = p.key(ui, rect(cx - 11.0, mid - 11.0, 22.0, 22.0), t, None);
            cross(p, ui, b.cx(), b.cy(), 3.4, ink, 1.0);
            ui.fill(rect(cx - 11.0, mid + 14.0, 22.0 * left.clamp(0.0, 1.0), 2.0), c, 1.0);
        }
        Small::Voice { bars, status, before, since } => {
            let wave = match status {
                Status::Recording => 1.0,
                Status::Loading if *before == Status::Recording => 1.0 - (since / 0.15).clamp(0.0, 1.0),
                _ => 0.0,
            };
            if wave > 0.0 {
                let bars = bars.map(|b| b * wave);
                p.wave(ui, rect(w * 0.13, h * 0.16, w * 0.74, h * 0.68), &bars);
            }
            let k = (since / 0.28).clamp(0.0, 1.0);
            let k = 1.0 - (1.0 - k).powi(3);
            match status {
                Status::Recording => {}
                Status::Loading => if wave <= 0.0 { p.spin(ui, w * 0.5, mid, 8.0, *since) },
                Status::Done => tick(p, ui, w * 0.5, mid, 8.0, good(&ui.pal), k),
                Status::Failed => cross(p, ui, w * 0.5, mid, 5.5, bad(&ui.pal), k),
            }
        }
    }
}

/// The picture a notification came with, or a sign for it.
fn emblem(p: &dyn Parts, ui: &mut Ui, e: &notes::NotifEntry, r: Rect, urgent: bool) {
    match &e.icon {
        Some(px) => p.art(ui, px, notes::ICON_PX as u32, r),
        None => {
            let c = if urgent { bad(&ui.pal) } else { ui.pal.lead };
            p.mark(ui, sign(notes::fallback_glyph(&e.app_name, &e.summary, e.urgency)), r, c, true);
        }
    }
}

// ---------------------------------------------------------------------------
// Lists
// ---------------------------------------------------------------------------

/// Panels that are laid out here instead of by the style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List { Notices, Tray, Bluetooth, Outputs }

impl List {
    pub fn of(state: IslandState) -> Option<Self> {
        Some(match state {
            IslandState::Notifications => Self::Notices,
            IslandState::TrayMenu => Self::Tray,
            IslandState::ControlCenter if cc::cc_bt_submenu_open() => Self::Bluetooth,
            IslandState::ControlCenter if cc::cc_sound_submenu_open() => Self::Outputs,
            _ => return None,
        })
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_list(canvas: &mut [u8], w: u32, h: u32, style: &dyn Style, list: List, font: &fontdue::Font, icons: Option<&fontdue::Font>, r: f32, data: Option<&cc::ControlCenterData>) {
    let wide = match list { List::Notices => notes::CENTER_W, List::Tray => crate::tray::tray_menu_size().0, _ => cc::CC_W };
    let s = w as f32 / wide as f32;
    crate::design::verbatim(|| {
        let skin = style.skin(&crate::design::palette());
        let bg = skin.background;
        for px in canvas.chunks_exact_mut(4) { px.copy_from_slice(&[bg[2], bg[1], bg[0], 255]); }
        let mut ui = Ui::new(&mut *canvas, w, h, s, skin, font, icons);
        let (ui, p) = (&mut ui, style.parts());
        match list {
            List::Notices => notices(p, ui),
            List::Tray => tray(p, ui),
            List::Bluetooth => bluetooth(p, ui, &data.cloned().unwrap_or_else(cc::ControlCenterData::live)),
            List::Outputs => outputs(p, ui, &data.cloned().unwrap_or_else(cc::ControlCenterData::live)),
        }
        let frame = style.frame().map(|f| (frame_width(f.0, h as f32 / s), f.1));
        shape(canvas, w as i32, h as i32, style.corners(), r * s, s, frame);
    });
}

/// How a control answers the pointer. What it does is Classic's business.
fn touch(ui: &mut Ui, r: Rect) -> Touch { ui.press(r, Hit::NextStyle) }

/// The same where Classic keeps track of the pointer.
fn over(ui: &Ui, key: u32, on: bool) -> Touch { Touch { hover: ui.spring(key, on as u8 as f32, TRACK, 0.01), press: 0.0 } }

fn notices(p: &dyn Parts, ui: &mut Ui) {
    let (w, h) = (ui.width(), ui.height());
    let (fg, soft, lead) = (ui.pal.foreground, ui.pal.foreground_muted, ui.pal.lead);
    let v = notes::center_view();
    for (i, e) in v.items.iter().enumerate() {
        let r = notes::card_rect(i, v.scroll);
        let r = rect(r.0, r.1, r.2, r.3);
        if r.bottom() < notes::HDR_H || r.y > h { continue; }
        let t = over(ui, 100 + e.id % 400, v.card == Some(e.id));
        let close = over(ui, 500 + e.id % 400, v.close == Some(e.id));
        let urgent = e.urgency == notes::Urgency::Critical;
        let (f, ink) = p.key(ui, r, t, None);
        let quiet = mix(ink, mix(ui.pal.background, soft, 0.5), 0.3);
        emblem(p, ui, e, rect(r.x + 12.0, f.cy() - 18.0, 36.0, 36.0), urgent);
        let (x, max) = (r.x + 60.0, r.w - 60.0 - 38.0);
        let meta = format!("{} · {}", e.app_name, notes::format_age(e.created_unix));
        let d = if e.body.is_empty() { 8.5 } else { 16.0 };
        p.say(ui, Say::Note, At::Left, x, f.cy() - d, max, &meta, if urgent { said(bad(&ui.pal), &ui.pal) } else { quiet });
        p.say(ui, Say::Title, At::Left, x, f.cy() - d + if e.body.is_empty() { 17.0 } else { 16.0 }, max, &e.summary, ink);
        if !e.body.is_empty() { p.say(ui, Say::Body, At::Left, x, f.cy() + 16.0, max, &e.body, quiet); }
        cross(p, ui, r.right() - 19.0, f.cy(), 3.6 + close.hover, if close.hover > 0.5 { ink } else { quiet }, 1.0);
    }
    // Cards slide away below the heading.
    let bg = ui.pal.background;
    ui.fill(rect(0.0, 0.0, w, notes::HDR_H), bg, 1.0);
    let end = p.say(ui, Say::Head, At::Left, 18.0, 25.0, 190.0, "Notifications", fg);
    if !v.items.is_empty() { p.say(ui, Say::Title, At::Left, 18.0 + end + 10.0, 25.0, 40.0, &v.items.len().to_string(), lead); }
    let mut button = |r: (f32, f32, f32, f32), text: &str, on: bool, hover: bool| {
        let r = rect(r.0, r.1 - 1.0, r.2, r.3 + 2.0);
        let t = over(ui, 1 + r.x as u32 % 90, hover);
        let (f, ink) = p.key(ui, r, t, on.then_some(lead));
        p.say(ui, Say::Note, At::Centre, f.cx(), f.cy(), r.w - 6.0, text, ink);
    };
    button(notes::dnd_btn_rect(w, !v.items.is_empty()), if v.dnd { "DND on" } else { "DND" }, v.dnd, v.on_dnd);
    if !v.items.is_empty() { button(notes::clear_btn_rect(w), "Clear", false, v.on_clear); }
    if v.items.is_empty() {
        let cy = notes::HDR_H + (h - notes::HDR_H) * 0.48;
        p.mark(ui, sign(if v.dnd { '\u{E7F6}' } else { '\u{E7F5}' }), rect(w * 0.5 - 20.0, cy - 36.0, 40.0, 40.0), if v.dnd { soft } else { lead }, true);
        p.say(ui, Say::Title, At::Centre, w * 0.5, cy + 24.0, w - 40.0, if v.dnd { "Alerts silenced" } else { "All caught up" }, fg);
    }
}

fn tray(p: &dyn Parts, ui: &mut Ui) {
    let (w, h) = (ui.width(), ui.height());
    let (fg, soft, lead, line) = (ui.pal.foreground, ui.pal.foreground_muted, ui.pal.lead, ui.pal.border);
    let (title, rows) = crate::tray::open_menu_snapshot();
    p.say(ui, Say::Title, At::Left, 18.0, 23.0, w - 36.0, if title.is_empty() { "Tray menu" } else { &title }, lead);
    ui.fill(rect(16.0, 38.0, w - 32.0, 1.0), line, 1.0);
    let hover = crate::tray::menu_hover_row();
    for (i, row) in rows.iter().enumerate() {
        let y = 44.0 + i as f32 * 28.0;
        if y + 24.0 > h { break; }
        if row.separator { ui.fill(rect(18.0, y + 13.5, w - 36.0, 1.0), line, 1.0); continue; }
        let (mut cy, mut ink) = (y + 14.0, if row.enabled { fg } else { mix(soft, ui.pal.background, 0.35) });
        if hover == Some(i) && row.enabled {
            let (f, on) = p.key(ui, rect(10.0, y, w - 20.0, 28.0), Touch::default(), Some(lead));
            (cy, ink) = (f.cy(), on);
        }
        let x = 20.0 + row.depth as f32 * 14.0;
        p.say(ui, Say::Title, At::Left, x, cy, (w - x - 20.0).max(40.0), &row.label, ink);
    }
}

fn of(r: crate::controlcenter_panel::Rect) -> Rect { rect(r.x, r.y, r.w, r.h) }

/// Way back, and the name of the list.
fn head(p: &dyn Parts, ui: &mut Ui, l: &cc::CcLayout, title: &str, note: &str) {
    let (w, fg, soft) = (ui.width(), ui.pal.foreground, ui.pal.foreground_muted);
    let r = of(l.bt_back);
    let t = touch(ui, r);
    let (f, ink) = p.key(ui, r, t, None);
    angle(p, ui, f.cx() - 1.0, f.cy(), -1.0, 5.5, ink);
    p.say(ui, Say::Head, At::Left, r.right() + 14.0, r.cy(), 200.0, title, fg);
    p.say(ui, Say::Note, At::Right, w - 24.0, r.cy(), 130.0, note, soft);
}

fn row(p: &dyn Parts, ui: &mut Ui, r: Rect, ch: char, name: &str, state: &str, on: bool) {
    let t = touch(ui, r);
    let (lead, second) = (ui.pal.lead, ui.pal.second);
    let (f, ink) = p.key(ui, r, t, on.then_some(lead));
    let font = ui.icons;
    p.mark(ui, Sign { font, ch }, rect(r.x + 9.0, f.cy() - 14.0, 28.0, 28.0), if on { ink } else { second }, false);
    p.say(ui, Say::Title, At::Left, r.x + 47.0, f.cy() - 8.0, r.w - 92.0, name, ink);
    p.say(ui, Say::Note, At::Left, r.x + 47.0, f.cy() + 8.5, r.w - 92.0, state, mix(ink, if on { lead } else { ui.pal.background }, 0.25));
    if on { tick(p, ui, r.right() - 20.0, f.cy(), 6.0, ink, 1.0); } else { angle(p, ui, r.right() - 18.0, f.cy(), 1.0, 4.5, ink); }
}

fn bluetooth(p: &dyn Parts, ui: &mut Ui, v: &cc::ControlCenterData) {
    let l = cc::cc_layout();
    let w = ui.width();
    let (fg, soft, lead) = (ui.pal.foreground, ui.pal.foreground_muted, ui.pal.lead);
    head(p, ui, &l, "Bluetooth", if cc::cc_bt_scanning() { "Scanning" } else { "" });
    let on = v.bluetooth_on && v.bluetooth_available;
    let r = of(l.bt_power_pill);
    let t = touch(ui, r);
    let (f, ink) = p.key(ui, r, t, on.then_some(lead));
    let font = ui.icons;
    p.mark(ui, Sign { font, ch: '\u{E1A7}' }, rect(r.x + 14.0, f.cy() - 15.0, 30.0, 30.0), ink, false);
    p.say(ui, Say::Title, At::Left, r.x + 56.0, f.cy(), r.w - 120.0, if !v.bluetooth_available { "No adapter" } else if on { "On" } else { "Off" }, ink);
    if v.bluetooth_available { p.say(ui, Say::Note, At::Right, r.right() - 16.0, f.cy(), 90.0, if on { "Turn off" } else { "Turn on" }, ink); }
    let n = v.bt_devices.len();
    let label = if n > l.bt_device_rows.len() { format!("Devices, {} more", n - l.bt_device_rows.len()) } else { "Devices".into() };
    p.say(ui, Say::Note, At::Left, r.x + 4.0, 147.0, 220.0, &label, soft);
    for (d, r) in v.bt_devices.iter().zip(&l.bt_device_rows) {
        row(p, ui, of(*r), '\u{E1A7}', &d.name, if d.connected { "Connected" } else if d.paired { "Paired, press to connect" } else { "Press to pair" }, d.connected);
    }
    if n == 0 {
        let c = l.bt_devices_card.y + 60.0;
        p.say(ui, Say::Title, At::Centre, w * 0.5, c, w - 60.0, if cc::cc_bt_scanning() { "Looking around" } else { "No devices found" }, fg);
        p.say(ui, Say::Note, At::Centre, w * 0.5, c + 20.0, w - 60.0, "Make your device discoverable", soft);
    }
}

fn outputs(p: &dyn Parts, ui: &mut Ui, v: &cc::ControlCenterData) {
    let l = cc::cc_layout();
    let (w, fg) = (ui.width(), ui.pal.foreground);
    let n = v.audio_routes.len();
    head(p, ui, &l, "Sound", &if n == 1 { "1 output".into() } else { format!("{n} outputs") });
    for (d, r) in v.audio_routes.iter().zip(&l.sound_rows) {
        let on = d.name == v.audio_default;
        let ch = if cc::audio_route_icon(d) == "headphones" { '\u{E310}' } else { '\u{E050}' };
        row(p, ui, of(*r), ch, &d.desc, if on { "Playing here" } else { "Press to switch" }, on);
    }
    if n == 0 { p.say(ui, Say::Title, At::Centre, w * 0.5, 140.0, w - 60.0, "No audio outputs found", fg); }
}
