//! Solid: a desk toy. Everything has thickness, stands under one lamp and
//! goes down when it is pushed. The lamp follows the pointer.

use std::cell::RefCell;
use std::sync::OnceLock;

use fontdue::Font;

use super::*;
use crate::design;
use crate::motion;

pub struct Solid;

/// Anton, reduced to ASCII: numerals and short fixed words only.
fn display() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(|| Font::from_bytes(include_bytes!("../fonts/Anton-Display.ttf") as &[u8], fontdue::FontSettings::default()).expect("embedded font"))
}

/// Letters sit this far apart, as a fraction of the digit height.
const TRACK_: f32 = 0.035;
/// How far a numeral stands off the panel, as a fraction of its height.
const DEPTH: f32 = 0.075;
const SHADES: i32 = 48;

struct Glyph {
    font: usize,
    ch: char,
    /// Quarter pixels.
    size: u32,
    w: i32,
    h: i32,
    /// Offset of the bitmap from the pen, and from the baseline up.
    left: i32,
    bottom: i32,
    advance: f32,
    face: Vec<u8>,
    /// Coverage of the face pulled downwards by the depth; `h + depth` rows.
    body: Vec<u8>,
    depth: i32,
    /// Direction each facet looks in, 127 = one unit.
    nx: Vec<i8>,
    ny: Vec<i8>,
}

impl Glyph {
    fn cut(font: &Font, ch: char, px: f32, height: f32) -> Self {
        let (m, face) = font.rasterize(ch, px);
        let (w, h) = (m.width as i32, m.height as i32);
        let depth = (height * DEPTH).round().max(1.0) as i32;
        let mut body = vec![0u8; (w * (h + depth)) as usize];
        for y in 0..h + depth {
            for x in 0..w {
                body[(y * w + x) as usize] = ((y - depth).max(0)..=y.min(h - 1))
                    .map(|v| face[(v * w + x) as usize]).max().unwrap_or(0);
            }
        }
        let bevel = (height * 0.062).max(1.2);
        let (nx, ny) = facets(&face, w, h, bevel);
        Glyph {
            font: font as *const Font as usize, ch, size: (px * 4.0) as u32, w, h,
            left: m.xmin, bottom: m.ymin, advance: m.advance_width, face, body, depth, nx, ny,
        }
    }
}

/// Bevel of a shape: for each pixel near the outline, the direction of the
/// nearest outside pixel. Two sweeps carry that pixel's offset along.
fn facets(face: &[u8], w: i32, h: i32, bevel: f32) -> (Vec<i8>, Vec<i8>) {
    let (gw, gh) = (w + 2, h + 2);
    let at = |x: i32, y: i32| (y * gw + x) as usize;
    let mut near = vec![(0i32, 0i32); (gw * gh) as usize];
    for y in 0..h {
        for x in 0..w {
            if face[(y * w + x) as usize] >= 128 {
                near[at(x + 1, y + 1)] = (9999, 9999);
            }
        }
    }
    let len = |o: (i32, i32)| o.0 as i64 * o.0 as i64 + o.1 as i64 * o.1 as i64;
    let relax = |near: &mut Vec<(i32, i32)>, x: i32, y: i32, dx: i32, dy: i32| {
        let o = near[at(x + dx, y + dy)];
        let o = (o.0 + dx, o.1 + dy);
        if len(o) < len(near[at(x, y)]) {
            near[at(x, y)] = o;
        }
    };
    for y in 1..=h {
        for x in 1..=w {
            for (dx, dy) in [(-1, 0), (0, -1), (-1, -1), (1, -1)] { relax(&mut near, x, y, dx, dy); }
        }
        for x in (1..=w).rev() { relax(&mut near, x, y, 1, 0); }
    }
    for y in (1..=h).rev() {
        for x in (1..=w).rev() {
            for (dx, dy) in [(1, 0), (0, 1), (1, 1), (-1, 1)] { relax(&mut near, x, y, dx, dy); }
        }
        for x in 1..=w { relax(&mut near, x, y, -1, 0); }
    }
    let mut dir: Vec<[f32; 2]> = near.iter().map(|o| {
        let d = (len(*o) as f32).sqrt();
        if d < 0.5 { [0.0; 2] } else { [o.0 as f32 / d, o.1 as f32 / d] }
    }).collect();
    // The outline is a staircase of pixels; its bevel is not.
    for _ in 0..(h / 24).clamp(2, 9) {
        let old = dir.clone();
        for y in 1..=h {
            for x in 1..=w {
                if near[at(x, y)] == (0, 0) { continue; }
                let mut sum = [0.0f32; 2];
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let o = old[at(x + dx, y + dy)];
                        sum = [sum[0] + o[0], sum[1] + o[1]];
                    }
                }
                let d = sum[0].hypot(sum[1]).max(1e-3);
                dir[at(x, y)] = [sum[0] / d, sum[1] / d];
            }
        }
    }
    let mut out = (vec![0i8; (w * h) as usize], vec![0i8; (w * h) as usize]);
    for y in 0..h {
        for x in 0..w {
            let i = at(x + 1, y + 1);
            let k = (bevel + 0.5 - (len(near[i]) as f32).sqrt()).clamp(0.0, 1.0) * 127.0;
            out.0[(y * w + x) as usize] = (dir[i][0] * k) as i8;
            out.1[(y * w + x) as usize] = (dir[i][1] * k) as i8;
        }
    }
    out
}

thread_local! {
    /// Recently used numerals. A clock and a date need nine at most.
    static CUT: RefCell<Vec<Glyph>> = const { RefCell::new(Vec::new()) };
}
const KEEP: usize = 14;

/// Font size at which digits of `font` are `height` tall.
fn size_for(font: &Font, height: f32) -> f32 {
    let (m, _) = crate::lock_timer::rasterize_cached(font, '0', 100.0);
    height * 100.0 / m.height.max(1) as f32
}

/// Width of `text` when its digits are `height` tall.
fn chisel_width(text: &str, height: f32) -> f32 {
    let px = size_for(display(), height);
    let n = text.chars().count() as f32;
    text.chars().map(|c| display().metrics(c, px).advance_width).sum::<f32>() + (n - 1.0).max(0.0) * TRACK_ * height
}

/// `text` cut out of a block of `colour`: digits `height` tall, left edge at
/// `x`, centred on `cy`. Everything in device px; `light` too.
#[allow(clippy::too_many_arguments)]
fn chisel(canvas: &mut [u8], w: u32, h: u32, text: &str, x: f32, cy: f32, height: f32,
              colour: [u8; 3], wall: [u8; 3], light: (f32, f32)) {
    let font = display();
    let px = size_for(font, height);
    let base = (cy + height * 0.5).round() as i32;
    let (bright, dark) = (mix(colour, [255; 3], 0.62), mix(colour, [0; 3], 0.60));
    CUT.with_borrow_mut(|cut| {
        let mut pen = x;
        let mut line = Vec::new();
        for ch in text.chars() {
            let key = (font as *const Font as usize, ch, (px * 4.0) as u32);
            // Last used goes last, so what this text needs is never dropped.
            let g = match cut.iter().position(|g| (g.font, g.ch, g.size) == key) {
                Some(i) => cut.remove(i),
                None => {
                    if cut.len() >= KEEP { cut.remove(0); }
                    Glyph::cut(font, ch, px, height)
                }
            };
            cut.push(g);
            let i = cut.len() - 1;
            line.push((ch, pen));
            pen += cut[i].advance + TRACK_ * height;
        }
        let find = |ch: char| cut.iter().find(|g| (g.font, g.ch, g.size) == (font as *const Font as usize, ch, (px * 4.0) as u32));
        // All walls first: a numeral never stands behind its neighbour's side.
        for (ch, pen) in &line {
            let Some(g) = find(*ch) else { continue };
            let (x0, y0) = ((pen + g.left as f32).round() as i32, base - g.bottom - g.h);
            for y in 0..g.h + g.depth {
                for x in 0..g.w {
                    let c = g.body[(y * g.w + x) as usize];
                    if c > 0 { design::blend_px(canvas, w, h, x0 + x, y0 + y, wall, c as f32 / 255.0); }
                }
            }
        }
        for (ch, pen) in &line {
            let Some(g) = find(*ch) else { continue };
            let (x0, y0) = ((pen + g.left as f32).round() as i32, base - g.bottom - g.h);
            let (lx, ly) = (light.0 - (x0 as f32 + g.w as f32 * 0.5), light.1 - (y0 as f32 + g.h as f32 * 0.5));
            let far = lx.hypot(ly).max(height * 0.35);
            let (lx, ly) = (lx / far, ly / far);
            let ramp: [[u8; 3]; (2 * SHADES + 1) as usize] = std::array::from_fn(|i| {
                let k = (i as i32 - SHADES) as f32 / SHADES as f32;
                if k >= 0.0 { mix(colour, bright, k) } else { mix(colour, dark, -k) }
            });
            for y in 0..g.h {
                for x in 0..g.w {
                    let i = (y * g.w + x) as usize;
                    if g.face[i] == 0 { continue; }
                    let k = (g.nx[i] as f32 * lx + g.ny[i] as f32 * ly) * SHADES as f32 / 127.0;
                    let shade = ramp[(k as i32 + SHADES).clamp(0, 2 * SHADES) as usize];
                    design::blend_px(canvas, w, h, x0 + x, y0 + y, shade, g.face[i] as f32 / 255.0);
                }
            }
        }
    });
}

/// Ink on a filled colour.
fn on(c: Rgb) -> Rgb { mix([6, 6, 8], c, 0.10) }

struct Desk<'u, 'a> { ui: &'u mut Ui<'a>, light: (f32, f32), lead: Rgb, second: Rgb, bg: Rgb, ink: Rgb, soft: Rgb, blank: Rgb }

impl<'u, 'a> Desk<'u, 'a> {
    fn new(ui: &'u mut Ui<'a>) -> Self {
        let light = motion::light((ui.width() * 0.12, -60.0));
        let p = &ui.pal;
        let (lead, second, bg, ink, soft) = (p.lead, p.second, p.background, p.foreground, p.foreground_muted);
        Self { ui, light, lead, second, bg, ink, soft, blank: mix(bg, ink, 0.135) }
    }

    fn side(&self, c: Rgb) -> Rgb { mix(c, mix([0; 3], self.bg, 0.5), 0.52) }

    fn body(&self, px: f32, colour: Rgb) -> Type<'a> { Type { font: self.ui.medium, px, track: 0.0, colour } }
    fn quiet(&self, px: f32) -> Type<'a> { Type { font: self.ui.regular, px, track: 0.0, colour: self.soft } }
    fn loud(&self, px: f32, colour: Rgb) -> Type<'a> { Type { font: display(), px, track: 0.02, colour } }

    /// Numerals cut from a block; `at` is the left edge, centre or right one.
    fn numeral(&mut self, text: &str, at: At, x: f32, cy: f32, height: f32, c: Rgb) {
        let (s, wall) = (self.ui.s, self.side(c));
        let wide = chisel_width(text, height * s);
        let x = x * s - match at { At::Left => 0.0, At::Centre => wide * 0.5, At::Right => wide };
        chisel(self.ui.canvas, self.ui.w, self.ui.h, text, x, cy * s, height * s, c, wall, (self.light.0 * s, self.light.1 * s));
    }

    /// A key in `r`, foot included. Returns the box of its face as it is now.
    fn key(&mut self, r: Rect, radius: f32, depth: f32, t: Touch, on: f32, c: Rgb) -> Rect {
        let down = depth * (t.press + 0.35 * on.clamp(0.0, 1.0)).clamp(-0.3, 0.92);
        let c = mix(c, [255; 3], 0.07 * t.hover);
        let side = self.side(c);
        // What the key keeps off the desk.
        let face = rect(r.x, r.y + down, r.w, r.h - depth);
        let all = f32::MAX;
        self.ui.round_part(rect(r.x + 1.0, r.y + depth, r.w - 2.0, r.h - depth + 4.0), radius, [0; 3], 0.28, r.bottom() - radius - 1.0, all);
        self.ui.round_part(rect(r.x, r.y + down, r.w, r.h - down), radius, side, 1.0, face.bottom() - radius - 1.0, all);
        self.ui.round_part(face, radius, mix(c, [255; 3], 0.34), 1.0, f32::MIN, face.y + radius + 3.0);
        self.ui.round(rect(face.x, face.y + 1.4, face.w, face.h - 1.4), radius, c, 1.0);
        // The lamp on the face.
        let (lx, ly) = (self.light.0.min(face.right()).max(face.x), self.light.1.min(face.bottom()).max(face.y));
        let near = (1.0 - (self.light.0 - face.cx()).hypot(self.light.1 - face.cy()) / 420.0).clamp(0.0, 1.0);
        if near > 0.0 {
            self.ui.glow(face, radius, lx, ly, 74.0, [255; 3], 0.20 * near);
        }
        face
    }

    /// The hollow something slides in.
    fn groove(&mut self, r: Rect, radius: f32) {
        self.ui.round(r, radius, mix(self.bg, [0; 3], 0.45), 1.0);
        self.ui.round(rect(r.x, r.y + 2.5, r.w, r.h - 2.5), radius, mix(self.bg, self.ink, 0.07), 1.0);
    }

    fn burst(&mut self, r: Rect, t: f32) {
        const RAYS: usize = 14;
        let ease = 1.0 - (1.0 - t).powi(3);
        let tail = 1.0 - (1.0 - (t * 1.15 - 0.15).clamp(0.0, 1.0)).powi(2);
        for i in 0..RAYS {
            let a = (i as f32 + 0.5) / RAYS as f32 * std::f32::consts::TAU;
            let (dx, dy) = (a.cos(), a.sin());
            let edge = (r.w * 0.5 / dx.abs().max(1e-3)).min(r.h * 0.5 / dy.abs().max(1e-3)).min(r.w * 0.62);
            let reach = if i % 2 == 0 { 26.0 } else { 17.0 };
            let (from, to) = (edge + reach * tail, edge + reach * ease);
            let c = if i % 2 == 0 { self.lead } else { self.second };
            self.ui.line(r.cx() + dx * from, r.cy() + dy * from, r.cx() + dx * to, r.cy() + dy * to, 4.4 * (1.0 - t).sqrt(), c, 1.0);
        }
    }

    fn arrow(&mut self, cx: f32, cy: f32, dir: f32, r: f32, c: Rgb) {
        self.ui.line(cx - dir * r * 0.5, cy - r, cx + dir * r * 0.5, cy, r * 0.55, c, 1.0);
        self.ui.line(cx + dir * r * 0.5, cy, cx - dir * r * 0.5, cy + r, r * 0.55, c, 1.0);
    }

    /// Title, search text in its hollow, and the number of results.
    fn search(&mut self, title: &str, query: &str, count: &str) {
        let w = self.ui.width();
        let t = self.loud(25.0, self.ink);
        self.ui.text(t, At::Left, 22.0, 33.0, title);
        let r = rect(22.0, 56.0, w - 44.0, 40.0);
        self.groove(r, 14.0);
        let c = if query.is_empty() { self.soft } else { self.lead };
        self.ui.arc(r.x + 20.0, r.cy() - 1.5, 5.6, 2.4, 0.0, 7.0, false, c, 1.0);
        self.ui.line(r.x + 24.4, r.cy() + 3.0, r.x + 28.4, r.cy() + 7.0, 2.6, c, 1.0);
        let n = self.quiet(12.5);
        let nw = self.ui.text(n, At::Right, r.right() - 16.0, r.cy(), count);
        if query.is_empty() {
            let q = self.quiet(14.5);
            self.ui.text(q, At::Left, r.x + 40.0, r.cy(), "Type to search");
        } else {
            let q = self.body(14.5, self.ink);
            let shown = self.ui.fit(q, query, r.w - nw - 80.0);
            let end = self.ui.text(q, At::Left, r.x + 40.0, r.cy(), &shown);
            self.ui.round(rect(r.x + 42.0 + end, r.cy() - 9.0, 2.5, 18.0), 1.2, self.lead, 1.0);
        }
    }

    /// The slab under the selected row, sliding in a list of `n` rows.
    fn slab(&mut self, y0: f32, pitch: f32, selected: usize, x: f32, w: f32, press: f32) -> f32 {
        let y = self.ui.spring(1, y0 + selected as f32 * pitch, GLIDE, 0.15);
        self.key(rect(x, y, w, pitch - 4.0), 13.0, 6.0, Touch { hover: 0.0, press }, 0.0, self.lead);
        y
    }

    fn nothing(&mut self, cy: f32, title: &str, hint: &str) {
        let (w, t, q) = (self.ui.width(), self.loud(24.0, self.lead), self.quiet(13.0));
        self.ui.text(t, At::Centre, w * 0.5, cy - 12.0, title);
        self.ui.text(q, At::Centre, w * 0.5, cy + 16.0, hint);
    }

    /// Outline between a disc (`depth` 0) and a cookie with nine bumps (1).
    fn cookie(&self, r: f32, depth: f32, turn: f32) -> (i32, Vec<u8>) {
        let r = r * self.ui.s;
        Ui::stamp(r + 1.0, |dx, dy| {
            let d = dist(dx, dy);
            if d < r * 0.8 { return 1.0; }
            let bump = if depth > 0.01 { 0.06 * depth * (1.0 - (9.0 * (dy.atan2(dx) + turn)).cos()) } else { 0.0 };
            r * (1.0 - bump) - d + 0.5
        })
    }

    // ------------------------------------------------------------------

    fn control_center(&mut self, v: &Cc) {
        let w = self.ui.width();
        self.numeral(&v.time, At::Left, 24.0, 68.0, 86.0, self.lead);
        let edge = w - 22.0;
        // Power, top right.
        let mut x = edge;
        if let Some(b) = v.battery {
            let c = if b <= 20 { self.lead } else { self.ink };
            let t = self.loud(17.0, c);
            x -= self.ui.text(t, At::Right, x, 31.0, &format!("{b}%")) + 10.0;
        }
        if let Some(p) = &v.power_source {
            let t = self.quiet(12.0);
            let p = self.ui.fit(t, p, 132.0);
            self.ui.text(t, At::Right, x, 31.0, &p);
        }
        // Bell.
        let r = rect(edge - 52.0, 52.0, 52.0, 56.0);
        let t = self.ui.press(r, Hit::Notifications);
        let unread = v.unread.unwrap_or(0);
        let c = if unread > 0 { self.second } else { self.blank };
        let f = self.key(r, 16.0, 5.0, t, 0.0, c);
        let ink = if unread > 0 { on(c) } else { self.ink };
        self.ui.icon("bell", f.cx(), f.cy(), 23.0, ink);
        let t = self.body(13.5, self.ink);
        let label = match v.unread { Some(0) => "All read".into(), Some(n) => format!("{n} unread"), None => String::new() };
        self.ui.text(t, At::Right, r.x - 12.0, r.cy() - 3.0, &label);
        // Four switches.
        let kw = (w - 44.0 - 3.0 * 10.0) / 4.0;
        for (i, k) in v.toggles.iter().enumerate() {
            let r = rect(22.0 + i as f32 * (kw + 10.0), 128.0, kw, 100.0);
            let t = self.ui.press(r, Hit::Toggle(i));
            let lit = self.ui.spring(10 + i as u32, k.on as u8 as f32, POP, 0.004);
            let c = mix(self.blank, self.lead, lit);
            let f = self.key(r, 20.0, 10.0, t, lit, c);
            let ink = mix(self.ink, on(self.lead), lit * 1.6 - 0.3);
            let icon = 30.0 * (1.0 + 0.10 * t.hover);
            self.ui.icon(k.icon, f.cx(), f.y + 32.0, icon, ink);
            let name = self.body(13.0, ink);
            self.ui.text(name, At::Centre, f.cx(), f.y + 61.0, k.name);
            let state = Type { colour: mix(self.soft, on(self.lead), lit * 1.6 - 0.3), ..self.quiet(11.5) };
            let text = self.ui.fit(state, &k.state, kw - 14.0);
            self.ui.text(state, At::Centre, f.cx(), f.y + 77.0, &text);
            if i == 2 { self.arrow(f.right() - 13.0, f.y + 14.0, 1.0, 3.6, ink); }
            if k.on { if let Some(t) = self.ui.once(10 + i as u32, 1.0, 0.55) { self.burst(r, t); } }
        }
        // Two tanks.
        for (k, (level, icon, c, more)) in [(v.display, "sun", self.lead, Hit::DisplaySettings), (v.sound, "volume", self.second, Hit::SoundOutputs)].into_iter().enumerate() {
            let y = 244.0 + k as f32 * 62.0;
            let r = rect(22.0, y, w - 44.0 - 58.0, 50.0);
            self.groove(r, 17.0);
            let label;
            if let Some(level) = level {
                let (_, t) = self.ui.slide(r, k as u8, Track::Across { x0: r.x + 22.0, x1: r.right() - 22.0 }, level);
                // The fill swings a little past the level, like something heavy.
                let at = self.ui.spring(20 + k as u32, level, GLIDE, 0.001).clamp(0.0, 1.0);
                let fw = 48.0 + (r.w - 48.0) * at;
                self.key(rect(r.x, r.y, fw, r.h), 17.0, 8.0, Touch { hover: t.hover, press: t.press * 0.7 }, 0.0, c);
                let grip = r.x + fw - 12.0;
                self.ui.round(rect(grip, r.y + 13.0 + t.press * 5.0, 3.5, 16.0), 1.7, on(c), 0.45);
                label = format!("{}%", (level * 100.0).round() as i32);
                let tw = { let q = self.loud(21.0, self.ink); self.ui.text_width(q, &label) };
                // On whichever side has the room.
                let inside = fw > r.w - tw - 34.0;
                let q = self.loud(21.0, if inside { on(c) } else { self.ink });
                let tx = if inside { r.x + fw - 24.0 } else { r.right() - 18.0 };
                self.ui.text(q, At::Right, tx, r.y + 21.0 + if inside { t.press * 5.0 } else { 4.0 }, &label);
                self.ui.icon(icon, r.x + 25.0, r.y + 21.0 + t.press * 5.0, 23.0, on(c));
            } else {
                self.ui.icon(icon, r.x + 25.0, r.cy(), 23.0, self.soft);
                let q = self.quiet(13.0);
                self.ui.text(q, At::Left, r.x + 48.0, r.cy(), if k == 0 { "No display control" } else { "No sound device" });
            }
            let b = rect(w - 22.0 - 48.0, y, 48.0, 50.0);
            let t = self.ui.press(b, more);
            let f = self.key(b, 17.0, 5.0, t, 0.0, self.blank);
            self.arrow(f.cx() + t.hover * 2.0, f.cy(), 1.0, 6.0, self.ink);
        }
        // Profile: a key that slides.
        let r = rect(22.0, 372.0, w - 44.0, 46.0);
        self.groove(r, 16.0);
        let at = self.ui.spring(30, v.profile as f32, GLIDE, 0.003);
        let pw = r.w / 3.0;
        let touch: [Touch; 3] = std::array::from_fn(|i| self.ui.press(rect(r.x + i as f32 * pw, r.y, pw, r.h), Hit::Profile(i)));
        let f = self.key(rect(r.x + 3.0 + at * pw, r.y + 1.0, pw - 6.0, r.h - 3.0), 14.0, 5.0, touch[v.profile], 0.0, self.ink);
        for (i, name) in PROFILES.iter().enumerate() {
            let near = (1.0 - (at - i as f32).abs()).clamp(0.0, 1.0);
            let c = mix(mix(self.soft, self.ink, touch[i].hover), self.bg, near);
            let t = self.body(13.5, c);
            self.ui.text(t, At::Centre, r.x + (i as f32 + 0.5) * pw, r.cy() + (f.cy() - r.cy()) * near, name);
        }
    }

    fn music(&mut self, v: &Song) {
        let w = self.ui.width();
        let Some(title) = &v.title else {
            self.numeral(&v.time, At::Left, 28.0, 82.0, 108.0, self.lead);
            let x = 28.0 + chisel_width(&v.time, 108.0) + 34.0;
            let (a, b, c) = (self.loud(30.0, self.ink), self.body(16.0, self.soft), self.quiet(13.0));
            self.ui.text(a, At::Left, x, 48.0, &v.weekday.to_uppercase());
            self.ui.text(b, At::Left, x, 80.0, &v.date);
            self.ui.text(c, At::Left, x, 116.0, "No music playing");
            return;
        };
        let play = self.ui.spring(1, v.playing as u8 as f32, GLIDE, 0.004);
        // The cover is a block too.
        let r = rect(22.0, 20.0, 124.0, 130.0);
        let f = self.key(r, 20.0, 10.0, Touch::default(), 0.0, self.lead);
        match &v.cover {
            Some(px) => self.ui.image(px, COVER as u32, COVER as u32, f, 20.0, 1.0),
            None => { let t = self.loud(64.0, on(self.lead)); let first = title.chars().next().filter(|c| c.is_ascii_graphic()).unwrap_or('*').to_ascii_uppercase(); self.ui.text(t, At::Centre, f.cx(), f.cy(), &first.to_string()); }
        }
        let x = r.right() + 26.0;
        let room = w - 214.0 - x;
        let t = self.body(25.0, self.ink);
        let title = self.ui.fit(t, title, room);
        self.ui.text(t, At::Left, x, 46.0, &title);
        if let Some(a) = &v.artist {
            let t = Type { colour: self.soft, ..self.body(15.0, self.soft) };
            let a = self.ui.fit(t, a, room);
            self.ui.text(t, At::Left, x, 76.0, &a);
        }
        for (i, (cx, r)) in [(w - 178.0, 23.0), (w - 109.0, 35.0), (w - 40.0, 23.0)].into_iter().enumerate() {
            let (cy, side) = (58.0, i != 1);
            let b = rect(cx - r, cy - r, 2.0 * r, 2.0 * r);
            let t = self.ui.press(b, Hit::Transport(i as u8));
            if side {
                let f = self.key(rect(b.x, b.y, b.w, b.h + 6.0), r, 7.0, t, 0.0, self.blank);
                self.ui.icon(if i == 0 { "previous" } else { "next" }, f.cx(), f.cy(), 21.0, self.ink);
            } else {
                let turn = if v.playing { self.ui.clock() * 0.5 } else { 0.0 };
                let down = 8.0 * t.press.clamp(-0.3, 0.9);
                let c = mix(self.lead, [255; 3], 0.08 * t.hover);
                let shape = self.cookie(r, play, turn);
                let side = self.side(c);
                for k in (0..=8).rev() { if k as f32 >= down { self.ui.press_stamp(&shape, cx, cy + k as f32, side); } }
                self.ui.press_stamp(&shape, cx, cy + down - 1.0, mix(c, [255; 3], 0.35));
                self.ui.press_stamp(&shape, cx, cy + down, c);
                self.ui.icon(if v.playing { "pause" } else { "play" }, cx, cy + down, 30.0, on(c));
            }
        }
        // A rope that runs while the music does.
        let (x1, cy) = (w - 24.0, 118.0);
        let at = x + (x1 - x) * self.ui.spring(2, v.progress, TRACK, 0.0005);
        self.ui.line(x + 2.0, cy, x1, cy, 6.0, mix(self.bg, self.ink, 0.10), 1.0);
        let t0 = if v.playing { self.ui.clock() } else { 0.0 };
        let wave = |x: f32| cy + 5.0 * play * (x * 0.21 - t0 * 4.0).sin() * ((at - x) / 14.0).clamp(0.0, 1.0);
        let (lead, side) = (self.lead, self.side(self.lead));
        // Height and steepness for every column of pixels.
        let s = self.ui.s;
        let run: Vec<(f32, f32)> = (0..self.ui.w).map(|i| {
            let px = (i as f32 + 0.5) / s;
            let slope = wave(px + 0.5) - wave(px - 0.5);
            (wave(px), 1.0 / (1.0 + slope * slope).sqrt())
        }).collect();
        for (dy, c) in [(3.0, side), (0.0, lead)] {
            self.ui.shade(rect(x - 3.0, cy - 12.0, (at - x + 3.0).max(0.0), 28.0), c, 1.0, |px, py| {
                let (y, k) = run[((px * s) as usize).min(run.len() - 1)];
                (3.2 - (py - dy - y).abs() * k) * 2.0 + 0.5
            });
        }
        self.key(rect(at - 5.0, cy - 13.0, 10.0, 28.0), 5.0, 5.0, Touch::default(), 0.0, self.ink);
        let t = self.quiet(12.0);
        self.ui.text(t, At::Left, x, 144.0, &v.elapsed);
        self.ui.text(t, At::Right, x1, 144.0, &v.total);
    }

    fn calendar(&mut self, v: &Month) {
        self.numeral(&v.day.to_string(), At::Centre, 100.0, 116.0, 138.0, self.lead);
        let t = self.loud(27.0, self.ink);
        self.ui.text(t, At::Centre, 100.0, 222.0, &v.weekday.to_uppercase());
        let (x0, pitch) = (218.0, 44.0);
        let mid = x0 + 3.0 * pitch;
        for (d, x) in [(-1, x0 - 18.0), (1, x0 + 6.0 * pitch - 18.0)] {
            let r = rect(x, 18.0, 36.0, 34.0);
            let t = self.ui.press(r, Hit::Month(d));
            let f = self.key(r, 12.0, 6.0, t, 0.0, self.blank);
            self.arrow(f.cx() + d as f32 * t.hover * 2.0, f.cy(), d as f32, 4.8, self.ink);
        }
        let t = self.loud(20.0, self.ink);
        self.ui.text(t, At::Centre, mid, 34.0, &format!("{} {}", v.name.to_uppercase(), v.year));
        for (i, n) in WEEKDAYS.iter().enumerate() {
            let here = v.today.is_some_and(|t| t.1 == i);
            let t = self.body(11.0, if here { self.lead } else { self.soft });
            self.ui.text(t, At::Centre, x0 + i as f32 * pitch, 73.0, &n[..2]);
        }
        for (row, week) in v.days.iter().enumerate() {
            for (col, (day, here)) in week.iter().enumerate() {
                let (cx, cy) = (x0 + col as f32 * pitch, 98.0 + row as f32 * 30.0);
                let today = v.today == Some((row, col));
                if today { self.key(rect(cx - 17.0, cy - 15.0, 34.0, 32.0), 10.0, 6.0, Touch::default(), 0.0, self.lead); }
                let c = if today { on(self.lead) } else if *here { self.ink } else { mix(self.bg, self.soft, 0.5) };
                let t = self.body(14.5, c);
                self.ui.text(t, At::Centre, cx, cy - if today { 2.0 } else { 0.0 }, &day.to_string());
            }
        }
    }

    fn launcher(&mut self, v: &Apps) {
        let count = if v.total == 1 { "1 app".into() } else { format!("{} apps", v.total) };
        self.search("APPS", &v.query, &count);
        if v.rows.is_empty() { return self.nothing(150.0, "NOTHING FOUND", "Backspace to change the search"); }
        let (y0, pitch, w) = (108.0, 48.0, self.ui.width());
        let touch: Vec<Touch> = (0..v.rows.len()).map(|i| self.ui.press(rect(22.0, y0 + i as f32 * pitch, w - 44.0, pitch - 4.0), Hit::Launch(i))).collect();
        let sy = self.slab(y0, pitch, v.selected, 22.0, w - 44.0, touch[v.selected].press);
        for (i, a) in v.rows.iter().enumerate() {
            let y = y0 + i as f32 * pitch;
            let near = (1.0 - (y - sy).abs() / pitch).clamp(0.0, 1.0);
            let lift = 3.0 * touch[i].hover * (1.0 - near);
            let cy = y + (pitch - 4.0) * 0.5 - 3.0 * near + touch[i].press * 5.0 * near;
            match a.icon {
                Some(px) => self.ui.image(px, 24, 24, rect(38.0 + lift, cy - 13.0, 26.0, 26.0), 0.0, 1.0),
                None => {
                    self.ui.round(rect(38.0 + lift, cy - 13.0, 26.0, 26.0), 8.0, mix(self.blank, on(self.lead), near), 1.0);
                    let t = self.body(14.0, self.ink);
                    self.ui.text(t, At::Centre, 51.0 + lift, cy, &a.name.chars().next().unwrap_or(' ').to_string());
                }
            }
            let t = self.body(15.0, mix(self.ink, on(self.lead), near * 1.6 - 0.3));
            let name = self.ui.fit(t, a.name, w - 150.0);
            self.ui.text(t, At::Left, 78.0 + lift, cy, &name);
        }
        self.pager(v.offset, v.rows.len(), v.total, y0, pitch * v.rows.len() as f32 - 4.0);
    }

    /// Where the visible rows are in a longer list.
    fn pager(&mut self, offset: usize, shown: usize, total: usize, y: f32, h: f32) {
        if total <= shown { return; }
        let x = self.ui.width() - 13.0;
        let len = (h * shown as f32 / total as f32).max(22.0);
        let at = self.ui.spring(2, offset as f32 / (total - shown) as f32, GLIDE, 0.002);
        self.ui.round(rect(x, y, 4.0, h), 2.0, mix(self.bg, self.ink, 0.08), 1.0);
        self.ui.round(rect(x, y + (h - len) * at, 4.0, len), 2.0, self.lead, 1.0);
    }

    fn clipboard(&mut self, v: &Clips) {
        let count = if v.total == 1 { "1 item".into() } else { format!("{} items", v.total) };
        self.search("CLIPBOARD", &v.query, &count);
        if v.rows.is_empty() {
            return if v.query.is_empty() { self.nothing(150.0, "NOTHING COPIED YET", "What you copy shows up here") }
                   else { self.nothing(150.0, "NOTHING FOUND", "Backspace to change the search") };
        }
        let (y0, pitch, w) = (108.0, 52.0, self.ui.width());
        let touch: Vec<Touch> = (0..v.rows.len()).map(|i| self.ui.press(rect(22.0, y0 + i as f32 * pitch, w - 44.0, pitch - 4.0), Hit::Clip(i))).collect();
        let sy = self.slab(y0, pitch, v.selected, 22.0, w - 44.0, touch[v.selected].press);
        for (i, c) in v.rows.iter().enumerate() {
            let y = y0 + i as f32 * pitch;
            let near = (1.0 - (y - sy).abs() / pitch).clamp(0.0, 1.0);
            let cy = y + (pitch - 4.0) * 0.5 - 3.0 * near + touch[i].press * 5.0 * near;
            let x = 36.0 + 3.0 * touch[i].hover * (1.0 - near);
            let turn = near * 1.6 - 0.3;
            if let Some(px) = &c.image {
                self.ui.image(px, 32, 32, rect(x, cy - 16.0, 32.0, 32.0), 9.0, 1.0);
            } else {
                for k in 0..3 { self.ui.round(rect(x + 7.0, cy - 7.5 + 6.0 * k as f32, [18.0, 18.0, 11.0][k], 2.6), 1.3, mix(self.soft, on(self.lead), turn), 1.0); }
            }
            let t = self.body(14.0, mix(self.ink, on(self.lead), turn));
            let label = self.ui.fit(t, &c.label, w - 124.0);
            self.ui.text(t, At::Left, x + 44.0, cy - 8.0, &label);
            let t = Type { colour: mix(self.soft, on(self.lead), turn), ..self.quiet(11.5) };
            self.ui.text(t, At::Left, x + 44.0, cy + 10.0, &c.about);
        }
        self.pager(v.offset, v.rows.len(), v.total, y0, pitch * v.rows.len() as f32 - 4.0);
    }

    fn wallpaper(&mut self, v: &Walls) {
        let w = self.ui.width();
        let count = if v.matches == v.total { format!("{} pictures", v.total) } else { format!("{} of {}", v.matches, v.total) };
        self.search("WALLPAPERS", &v.query, &count);
        if v.around.is_empty() { return self.nothing(230.0, "NOTHING FOUND", "Backspace to change the search"); }
        let mid = w * 0.5;
        // Back to front, so the chosen block stands before the others.
        for k in [1usize, 5, 2, 4, 3] {
            let d = k as f32 - MIDDLE as f32;
            let (cw, ch) = [(236.0, 150.0), (168.0, 108.0), (126.0, 84.0)][d.abs() as usize];
            let cx = mid + d.signum() * [0.0, 200.0, 318.0][d.abs() as usize];
            let r = rect(cx - cw * 0.5, 216.0 - ch * 0.5, cw, ch + 8.0);
            let wall = &v.around[k];
            let t = self.ui.press(r, Hit::Wallpaper(wall.index));
            let r = r.shift(0.0, -4.0 * t.hover);
            let c = if k == MIDDLE { self.lead } else { self.blank };
            let f = self.key(r, 18.0, if k == MIDDLE { 12.0 } else { 8.0 }, t, 0.0, c);
            let f = if k == MIDDLE { f.grow(-6.0) } else { f.grow(-2.0) };
            if let Some((px, iw, ih)) = wall.thumb(k == MIDDLE) { self.ui.image(&px, iw, ih, f, if k == MIDDLE { 13.0 } else { 16.0 }, 1.0); }
            else { self.ui.round(f, 13.0, mix(c, self.bg, 0.4), 1.0); }
            if k != MIDDLE { self.ui.round(f, 16.0, self.bg, 0.45 * (1.0 - t.hover)); }
        }
        let now = &v.around[MIDDLE];
        for (d, x) in [(-1, 22.0), (1, w - 22.0 - 58.0)] {
            let r = rect(x, 318.0, 58.0, 44.0);
            let t = self.ui.press(r, Hit::BrowseWalls(d));
            let f = self.key(r, 15.0, 5.5, t, 0.0, self.blank);
            self.arrow(f.cx() + d as f32 * t.hover * 2.5, f.cy(), d as f32, 6.0, self.ink);
        }
        let t = self.body(15.5, self.ink);
        self.ui.text(t, At::Centre, mid, 330.0, &now.theme);
        let t = self.quiet(12.5);
        let place = if v.applied == Some(now.index) { format!("{} of {} · on the desktop", v.place, v.matches) } else { format!("{} of {}", v.place, v.matches) };
        self.ui.text(t, At::Centre, mid, 351.0, &place);
    }

    fn themes(&mut self, v: &Themes) {
        let w = self.ui.width();
        let count = if v.matches == v.total { format!("{} themes", v.total) } else { format!("{} of {}", v.matches, v.total) };
        self.search("THEMES", &v.query, &count);
        // Four keys in the header.
        let style = format!("Style: {}", v.style);
        let mut x = w - 22.0;
        for (name, hit, lit) in [("Undo", Hit::ThemeUndo, false), ("Accent", Hit::ThemeAccent, false), ("Auto", Hit::ThemeAuto, v.auto), (style.as_str(), Hit::NextStyle, false)] {
            let t = self.body(12.5, self.ink);
            let kw = self.ui.text_width(t, name) + 24.0;
            x -= kw;
            let r = rect(x, 16.0, kw, 32.0);
            let t = self.ui.press(r, hit);
            let on_ = if hit == Hit::ThemeAuto { self.ui.spring(40, lit as u8 as f32, POP, 0.004) } else { 0.0 };
            let c = mix(self.blank, self.lead, on_);
            let f = self.key(r, 11.0, 6.0, t, on_, c);
            let t = self.body(12.5, mix(self.ink, on(self.lead), on_));
            self.ui.text(t, At::Centre, f.cx(), f.cy(), name);
            x -= 8.0;
        }
        if v.rows.is_empty() { return self.nothing(230.0, "NOTHING FOUND", "Backspace to change the search"); }
        // The chosen one: a big slab with its picture and colours.
        let t0 = &v.rows[0];
        let r = rect(22.0, 110.0, w - 44.0, 116.0);
        let t = self.ui.press(r, Hit::Theme(t0.index));
        let f = self.key(r, 22.0, 12.0, t, 0.0, self.lead);
        let pic = rect(f.right() - 158.0, f.y + 8.0, 150.0, f.h - 16.0);
        let mut room = f.w - 40.0;
        if let Some((px, iw, ih)) = t0.cover.as_ref().and_then(|c| c.thumb(true)) { self.ui.image(&px, iw, ih, pic, 15.0, 1.0); room -= 158.0; }
        let ink = on(self.lead);
        let t = self.body(24.0, ink);
        let name = self.ui.fit(t, &t0.name, room);
        self.ui.text(t, At::Left, f.x + 20.0, f.y + 30.0, &name);
        let t = Type { colour: ink, ..self.quiet(12.5) };
        self.ui.text(t, At::Left, f.x + 20.0, f.y + 53.0, &match t0.wallpapers { 1 => "1 wallpaper".into(), n => format!("{n} wallpapers") });
        self.swatches(f.x + 20.0, f.y + 70.0, 25.0, 20.0, &t0.colours);
        for (i, t0) in v.rows.iter().enumerate().skip(1) {
            let r = rect(22.0, 236.0 + (i - 1) as f32 * 40.0, w - 44.0, 38.0);
            let t = self.ui.press(r, Hit::Theme(t0.index));
            if t.hover > 0.0 { self.ui.round(r, 12.0, self.ink, 0.09 * t.hover); }
            let q = self.body(14.5, mix(self.soft, self.ink, 0.5 + 0.5 * t.hover));
            let name = self.ui.fit(q, &t0.name, r.w - 180.0);
            self.ui.text(q, At::Left, r.x + 20.0 + 3.0 * t.hover, r.cy(), &name);
            self.swatches(r.right() - 20.0 - 6.0 * 19.0, r.cy() - 8.0, 19.0, 15.0, &t0.colours);
        }
    }

    /// Six tiles of colour with an edge.
    fn swatches(&mut self, x: f32, y: f32, w: f32, h: f32, colours: &[Rgb; 6]) {
        for (i, c) in colours.iter().enumerate() {
            let r = rect(x + i as f32 * w, y, w - 3.0, h);
            self.ui.round(rect(r.x, r.y, r.w, r.h + 3.0), 4.0, mix(*c, [0; 3], 0.45), 1.0);
            self.ui.round(r, 4.0, *c, 1.0);
        }
    }

    fn power(&mut self, v: &Power) {
        for (i, a) in v.actions.iter().enumerate() {
            let r = rect(22.0 + i as f32 * 84.0, 20.0, 76.0, 92.0);
            let t = self.ui.press(r, Hit::Session(i));
            // Switching off is the one that matters; it warms up under the pointer.
            let hot = if i == 4 { 1.0 } else { t.hover };
            let c = mix(self.blank, if i == 4 { self.lead } else { self.second }, hot);
            let f = self.key(r, 20.0, 10.0, t, 0.0, c);
            let ink = mix(self.ink, on(c), hot * 1.6 - 0.3);
            self.ui.icon(a.icon, f.cx(), f.y + 32.0, 29.0 * (1.0 + 0.10 * t.hover), ink);
            let t = self.body(12.0, ink);
            self.ui.text(t, At::Centre, f.cx(), f.y + 63.0, a.name);
        }
        let t = self.quiet(12.5);
        let cx = self.ui.width() * 0.5;
        self.ui.text(t, At::Centre, cx, 134.0, &v.uptime);
    }
}

impl Style for Solid {
    fn id(&self) -> &'static str { "solid" }
    fn name(&self) -> &'static str { "Solid" }

    fn skin(&self, wall: &ThemePalette) -> ThemePalette {
        // A body steeped in the wallpaper's colour, dark enough to stand on.
        let background = mix([7, 7, 9], wall.lead, 0.10);
        let foreground = mix([255; 3], wall.lead, 0.06);
        ThemePalette {
            background, foreground, foreground_muted: mix(background, foreground, 0.64),
            lead: readable(wall.lead, background, 4.5), second: readable(wall.second, background, 6.0),
            border: mix(background, foreground, 0.16), ..wall.clone()
        }
    }

    fn size(&self, panel: Panel, rows: usize) -> (u32, u32) {
        match panel {
            Panel::ControlCenter => (452, 438),
            Panel::Music => (640, 166),
            Panel::Calendar => (518, 272),
            Panel::Launcher => (500, if rows == 0 { 200 } else { 116 + 48 * rows as u32 }),
            Panel::Clipboard => (520, if rows == 0 { 200 } else { 116 + 52 * rows as u32 }),
            Panel::Wallpaper => (800, 382),
            Panel::Themes => (600, 410),
            Panel::Power => (456, 152),
        }
    }

    fn radius(&self, _: Panel) -> f32 { 28.0 }
    fn moves(&self) -> Moves { Moves { damping: -0.05, grid: 0.0 } }

    fn parts(&self) -> &dyn Parts { self }

    fn draw(&self, ui: &mut Ui, view: &View) {
        let mut desk = Desk::new(ui);
        match view {
            View::ControlCenter(v) => desk.control_center(v),
            View::Music(v) => desk.music(v),
            View::Calendar(v) => desk.calendar(v),
            View::Launcher(v) => desk.launcher(v),
            View::Clipboard(v) => desk.clipboard(v),
            View::Wallpaper(v) => desk.wallpaper(v),
            View::Themes(v) => desk.themes(v),
            View::Power(v) => desk.power(v),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luma(p: &[u8]) -> i32 { p[0] as i32 + p[1] as i32 + p[2] as i32 }

    #[test]
    fn a_numeral_is_lit_from_the_side_the_light_is_on() {
        let (w, h) = (120u32, 140u32);
        let shot = |light| {
            let mut px = vec![0u8; (w * h * 4) as usize];
            chisel(&mut px, w, h, "1", 30.0, 70.0, 100.0, [120, 120, 120], [60; 3], light);
            // The two long edges of the stem.
            let row = &px[(w * 90 * 4) as usize..][..(w * 4) as usize];
            let ink: Vec<i32> = row.chunks_exact(4).map(luma).collect();
            let a = ink.iter().position(|v| *v > 60).unwrap();
            let b = ink.iter().rposition(|v| *v > 60).unwrap();
            (ink[a + 3], ink[b - 3])
        };
        let (l, r) = shot((-500.0, 70.0));
        assert!(l > r + 60, "lit from the left: {l} {r}");
        let (l, r) = shot((700.0, 70.0));
        assert!(r > l + 60, "lit from the right: {l} {r}");
    }

    #[test]
    fn the_width_matches_what_is_drawn() {
        let (w, h) = (400u32, 140u32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        chisel(&mut px, w, h, "21:47", 10.0, 70.0, 90.0, [200; 3], [90; 3], (0.0, 0.0));
        let last = (0..w).rev().find(|x| (0..h).any(|y| px[((y * w + x) * 4 + 3) as usize] > 0)).unwrap();
        let end = 10.0 + chisel_width("21:47", 90.0);
        assert!((last as f32 - end).abs() < 8.0, "{last} {end}");
    }}

/// Small things from the same desk: everything still has a side.
impl Parts for Solid {
    fn bend(&self, h: f32) -> f32 { (h * 0.5).min(22.0) }

    fn say(&self, ui: &mut Ui, how: Say, at: At, x: f32, cy: f32, max: f32, text: &str, c: Rgb) -> f32 {
        let t = face(ui, how, c);
        let text = ui.fit(t, text, max);
        ui.text(t, at, x, cy, &text)
    }
    fn wide(&self, ui: &Ui, how: Say, text: &str) -> f32 { ui.text_width(face(ui, how, [0; 3]), text) }

    fn figures(&self, ui: &mut Ui, text: &str, cx: f32, cy: f32) {
        let c = ui.pal.lead;
        let side = mix(c, ui.pal.background, 0.62);
        for (dy, c) in [(1.6, side), (0.8, side), (0.0, c)] {
            ui.text(Type { font: display(), px: 18.5, track: 0.03, colour: c }, At::Centre, cx, cy - 0.8 + dy, text);
        }
    }

    fn mark(&self, ui: &mut Ui, sign: Sign, r: Rect, c: Rgb, plate: bool) {
        let Some(font) = sign.font else { return };
        if plate {
            let f = Desk::new(ui).key(r, r.w * 0.28, r.w * 0.12, Touch::default(), 0.0, c);
            ui.symbol(font, sign.ch, f.cx(), f.cy(), r.w * 0.56, on(c));
        } else {
            ui.symbol(font, sign.ch, r.cx(), r.cy() + 1.4, r.w * 0.86, mix(c, ui.pal.background, 0.62));
            ui.symbol(font, sign.ch, r.cx(), r.cy(), r.w * 0.86, c);
        }
    }

    fn art(&self, ui: &mut Ui, rgba: &[u8], n: u32, r: Rect) {
        let d = r.w * 0.09;
        let side = mix(ui.pal.lead, ui.pal.background, 0.5);
        ui.round(rect(r.x, r.y + d, r.w, r.h), r.w * 0.26, side, 1.0);
        ui.image(rgba, n, n, rect(r.x, r.y - d * 0.5, r.w, r.h), r.w * 0.26, 1.0);
    }

    fn meter(&self, ui: &mut Ui, r: Rect, level: f32, c: Rgb) {
        let mut d = Desk::new(ui);
        let q = r.h * 0.5;
        d.groove(r, q);
        let w = r.h + (r.w - r.h) * level.clamp(0.0, 1.0);
        d.key(rect(r.x, r.y, w, r.h), q, 4.0, Touch::default(), 0.0, c);
    }

    fn beat(&self, ui: &mut Ui, r: Rect, t: f32) {
        let (n, w) = (4, r.w * 0.17);
        for i in 0..n {
            let k = i as f32;
            let h = r.h * (0.34 + 0.62 * ((t * (5.1 + k * 1.3) + k * 1.9).sin() * 0.5 + 0.5));
            let x = r.x + (r.w - w) * k / (n - 1) as f32;
            let c = if i % 2 == 0 { ui.pal.lead } else { ui.pal.second };
            let side = mix(c, ui.pal.background, 0.6);
            ui.round(rect(x, r.bottom() - h + 1.6, w, h), w * 0.4, side, 1.0);
            ui.round(rect(x, r.bottom() - h, w, h), w * 0.4, c, 1.0);
        }
    }

    fn wave(&self, ui: &mut Ui, r: Rect, bars: &[f32; BARS]) {
        let pitch = r.w / BARS as f32;
        let w = pitch * 0.62;
        for (i, k) in bars.iter().enumerate() {
            let h = (r.h * k).max(w);
            let c = mix(ui.pal.lead, ui.pal.second, (k * 1.5 - 0.3).clamp(0.0, 1.0));
            let b = rect(r.x + (i as f32 + 0.19) * pitch, r.cy() - h * 0.5, w, h);
            let side = mix(c, ui.pal.background, 0.62);
            ui.round(b.shift(0.0, 1.8), w * 0.5, side, 1.0);
            ui.round(b, w * 0.5, c, 1.0);
        }
    }

    fn spin(&self, ui: &mut Ui, cx: f32, cy: f32, r: f32, t: f32) {
        // A ball going round in its dish.
        let a = t * 7.0;
        let (c, dish) = (ui.pal.lead, mix(ui.pal.background, ui.pal.foreground, 0.16));
        ui.arc(cx, cy, r, r * 0.55, 0.0, 7.0, false, dish, 1.0);
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        ui.disc(x, y + 1.2, r * 0.42, mix(c, ui.pal.background, 0.6), 1.0);
        ui.disc(x, y, r * 0.42, c, 1.0);
    }

    fn key(&self, ui: &mut Ui, r: Rect, t: Touch, lit: Option<Rgb>) -> (Rect, Rgb) {
        let mut d = Desk::new(ui);
        let c = lit.unwrap_or(mix(d.bg, d.ink, 0.11));
        let ink = if lit.is_some() { on(c) } else { d.ink };
        // The bigger the key, the thicker, but never clumsy.
        let depth = (r.h * 0.12).clamp(2.5, 5.0);
        (d.key(r, (r.h * 0.36).min(13.0), depth, t, 0.0, c), ink)
    }
}

fn face<'a>(ui: &Ui<'a>, how: Say, colour: Rgb) -> Type<'a> {
    let (font, px, track) = match how {
        Say::Head => (display(), 19.0, 0.03),
        Say::Title => (ui.medium, 13.2, 0.0),
        Say::Body => (ui.regular, 11.6, 0.0),
        Say::Note => (ui.medium, 10.4, 0.0),
    };
    Type { font, px, track, colour }
}
