//! Paper: cut out with scissors and laid on top of each other. Light sheets,
//! soft shadows, letters with a blade's corners. Things turn over, slide out
//! of slots, hang on strings.

use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

use fontdue::Font;

use super::*;
use crate::motion;

pub struct Paper;

fn face(black: bool) -> &'static Font {
    static FONTS: OnceLock<[Font; 2]> = OnceLock::new();
    let load = |b: &[u8]| Font::from_bytes(b, fontdue::FontSettings::default()).expect("embedded font");
    &FONTS.get_or_init(|| [load(include_bytes!("../fonts/Papercut-Regular.ttf")), load(include_bytes!("../fonts/Papercut-Black.ttf"))])[black as usize]
}

/// Steady little irregularities, -1..1.
fn wobble(seed: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9E37_79B1) ^ 0x5bd1_e995;
    h ^= h >> 15;
    h = h.wrapping_mul(0x85EB_CA77);
    h ^= h >> 13;
    (h & 0xffff) as f32 / 32767.5 - 1.0
}

/// A rectangle as scissors leave it: corners a little off, turned by `turn`
/// radians about its centre.
fn cut(r: Rect, off: f32, turn: f32, seed: u32) -> Vec<(f32, f32)> {
    let (s, c) = turn.sin_cos();
    [(-0.5, -0.5), (0.03, -0.5), (0.5, -0.5), (0.5, 0.05), (0.5, 0.5), (-0.04, 0.5), (-0.5, 0.5), (-0.5, -0.02)]
        .iter().enumerate().map(|(i, (fx, fy))| {
            let k = if i % 2 == 0 { off } else { off * 0.5 };
            let x = fx * r.w + wobble(seed * 31 + i as u32) * k;
            let y = fy * r.h + wobble(seed * 57 + 9 + i as u32) * k;
            (r.cx() + x * c - y * s, r.cy() + x * s + y * c)
        }).collect()
}

fn scale_x(p: &mut [(f32, f32)], cx: f32, k: f32) { for q in p { q.0 = cx + (q.0 - cx) * k; } }

/// A letter turned a little, kept for the next frame.
struct Turned { key: (char, u32, u32), w: usize, pad: i32, cov: Vec<u8> }

impl Turned {
    fn get(ch: char, px: f32, tilt: f32, m: &fontdue::Metrics, cov: &[u8]) -> std::rc::Rc<Turned> {
        thread_local!(static KEPT: std::cell::RefCell<Vec<std::rc::Rc<Turned>>> = const { std::cell::RefCell::new(Vec::new()) });
        /// A clock, a title and a number of the largest size are 300 KB.
        const MOST: usize = 600 << 10;
        let key = (ch, px.to_bits(), tilt.to_bits());
        KEPT.with_borrow_mut(|kept| {
            if let Some(i) = kept.iter().position(|t| t.key == key) {
                let t = kept.remove(i);
                kept.push(t.clone());
                return t;
            }
            let (gw, gh) = (m.width as i32, m.height as i32);
            let (mx, my) = (gw as f32 * 0.5, gh as f32 * 0.5);
            let pad = (mx.max(my) * 0.05) as i32 + 1;
            let (sin, cos) = tilt.sin_cos();
            let get = |x: i32, y: i32| if x < 0 || y < 0 || x >= gw || y >= gh { 0.0 } else { cov[(y * gw + x) as usize] as f32 };
            let mut out = Vec::with_capacity(((gw + 2 * pad) * (gh + 2 * pad)) as usize);
            for y in -pad..gh + pad {
                for x in -pad..gw + pad {
                    let (dx, dy) = (x as f32 + 0.5 - mx, y as f32 + 0.5 - my);
                    let (u, v) = (mx + dx * cos + dy * sin - 0.5, my - dx * sin + dy * cos - 0.5);
                    let (fx, fy) = (u - u.floor(), v - v.floor());
                    let (i, j) = (u.floor() as i32, v.floor() as i32);
                    out.push(((get(i, j) * (1.0 - fx) + get(i + 1, j) * fx) * (1.0 - fy) + (get(i, j + 1) * (1.0 - fx) + get(i + 1, j + 1) * fx) * fy).round() as u8);
                }
            }
            let t = std::rc::Rc::new(Turned { key, w: (gw + 2 * pad) as usize, pad, cov: out });
            kept.push(t.clone());
            while kept.iter().map(|t| t.cov.len()).sum::<usize>() > MOST && kept.len() > 1 { kept.remove(0); }
            t
        })
    }
}

struct Table<'u, 'a> { ui: &'u mut Ui<'a>, sheet: Rgb, white: Rgb, ink: Rgb, soft: Rgb, lead: Rgb, second: Rgb, shade: Rgb, wind: (f32, f32) }

impl<'u, 'a> Table<'u, 'a> {
    fn new(ui: &'u mut Ui<'a>) -> Self {
        let (w, h) = (ui.width(), ui.height());
        let at = motion::light((w * 0.5, h * 0.5));
        let p = &ui.pal;
        let (sheet, ink, soft, lead, second) = (p.background, p.foreground, p.foreground_muted, p.lead, p.second);
        let wind = ((at.0 / w - 0.5).clamp(-0.6, 0.6), (at.1 / h - 0.5).clamp(-0.6, 0.6));
        Self { ui, sheet, white: mix(sheet, [255; 3], 0.72), ink, soft, lead, second, shade: mix(ink, lead, 0.25), wind }
    }

    /// Ink that can be read on `c`.
    fn on(&self, c: Rgb) -> Rgb { if contrast(self.ink, c) >= contrast(self.white, c) { self.ink } else { self.white } }

    fn title(&self, px: f32, colour: Rgb) -> Type<'a> { Type { font: face(true), px, track: 0.01, colour } }
    fn label(&self, px: f32, colour: Rgb) -> Type<'a> { Type { font: face(false), px, track: 0.02, colour } }
    fn body(&self, px: f32, colour: Rgb) -> Type<'a> { Type { font: self.ui.medium, px, track: 0.0, colour } }

    /// Lay a piece of paper down, `lift` px above what is under it.
    fn lay(&mut self, points: &[(f32, f32)], c: Rgb, lift: f32) {
        let mut layers: Vec<_> = [(1.0, 0.07), (0.66, 0.09), (0.33, 0.12)].map(|(k, a)| {
            (points.iter().map(|q| (q.0 + lift * 0.30 * k, q.1 + lift * k)).collect(), self.shade, a)
        }).into();
        layers.push((points.to_vec(), c, 1.0));
        self.ui.stack(&layers);
        // The cut edge that faces the light.
        for i in 0..points.len() {
            let (p, q) = (points[i], points[(i + 1) % points.len()]);
            if (q.0 - p.0) > (q.1 - p.1).abs() { self.ui.line(p.0, p.1 + 0.5, q.0, q.1 + 0.5, 0.9, [255; 3], 0.30); }
        }
    }

    fn dot(&mut self, cx: f32, cy: f32, r: f32, c: Rgb, lift: f32) {
        for (k, a) in [(1.0, 0.07), (0.66, 0.09), (0.33, 0.12)] { self.ui.disc(cx + lift * 0.3 * k, cy + lift * k, r, self.shade, a); }
        self.ui.disc(cx, cy, r, c, 1.0);
    }

    /// Letters cut from paper and laid down one by one, none quite straight.
    #[allow(clippy::too_many_arguments)]
    fn letters(&mut self, text: &str, at: At, x: f32, cy: f32, px: f32, lift: f32, c: Rgb) -> f32 {
        let font = face(true);
        let s = self.ui.s;
        let dpx = (px * s).round();
        let gap = 0.015 * dpx;
        let wide: f32 = text.chars().map(|ch| font.metrics(ch, dpx).advance_width + gap).sum::<f32>() - gap;
        let mut pen = x * s - match at { At::Left => 0.0, At::Centre => wide * 0.5, At::Right => wide };
        let cap = font.metrics('0', dpx).height as f32;
        let base = cy * s + cap * 0.5;
        for (i, ch) in text.chars().enumerate() {
            let (m, cov) = self.ui.glyph(font, ch, dpx);
            let tilt = wobble(i as u32 * 7 + ch as u32) * 0.035;
            let (x0, y0) = (pen + m.xmin as f32, base - m.ymin as f32 - m.height as f32 + wobble(i as u32 + 40) * 0.012 * dpx);
            let g = Turned::get(ch, dpx, tilt, &m, &cov);
            let l = lift * s;
            for (dx, dy, c, a) in [(0.3 * l, l, self.shade, 0.10), (0.2 * l, 0.66 * l, self.shade, 0.12), (0.1 * l, 0.33 * l, self.shade, 0.16), (0.0, 0.0, c, 1.0)] {
                let (ox, oy) = ((x0 + dx).round() as i32 - g.pad, (y0 + dy).round() as i32 - g.pad);
                for (y, row) in g.cov.chunks_exact(g.w).enumerate() {
                    for (x, k) in row.iter().enumerate() {
                        if *k > 0 { self.ui.blend(ox + x as i32, oy + y as i32, c, *k as f32 * (a * (1.001 / 255.0))); }
                    }
                }
            }
            pen += m.advance_width + gap;
        }
        wide / s
    }

    /// An opening in the paper: `floor` lies below it, and the edge throws
    /// its shadow in.
    fn slot(&mut self, r: Rect, radius: f32, floor: Rgb) {
        self.ui.round(r, radius, floor, 1.0);
        for (d, a) in [(1.5, 0.20), (3.0, 0.12), (5.0, 0.07)] {
            let s = self.ui.s;
            let (hw, hh) = (r.w * 0.5 - radius, r.h * 0.5 - radius);
            let sd = move |x: f32, y: f32| dist(((x - r.cx()).abs() - hw).max(0.0), ((y - r.cy()).abs() - hh).max(0.0)) - radius;
            // Only along the top and the left can it be seen.
            let (top, left) = (radius + d + 1.0, radius + d * 0.3 + 1.0);
            for part in [rect(r.x, r.y, r.w, top), rect(r.x, r.y + top, left, r.h - top)] {
                self.ui.shade(part, self.shade, a, move |x, y| (0.5 - sd(x, y) * s).clamp(0.0, 1.0) * (0.5 + sd(x - d * 0.3, y - d) * s).clamp(0.0, 1.0));
            }
        }
    }

    /// Sheets with a hole each, one below the other, down to the colour at
    /// the bottom. They shift as the pointer moves over the menu.
    fn well(&mut self, cx: f32, cy: f32, radii: &[f32], colours: &[Rgb]) {
        let mut layers = Vec::with_capacity(16);
        for (i, (r, c)) in radii.iter().zip(colours).enumerate() {
            let k = i as f32;
            let (x, y) = (cx + self.wind.0 * 7.0 * k, cy + self.wind.1 * 5.0 * k);
            let ring = |x: f32, y: f32, r: f32| -> Vec<(f32, f32)> {
                (0..56).map(|j| {
                    let a = j as f32 / 56.0 * TAU;
                    let q = r * (1.0 + 0.075 * (3.0 * a + k * 1.3).sin() + 0.045 * (5.0 * a - k * 0.9).sin());
                    (x + q * a.cos(), y + q * a.sin())
                }).collect()
            };
            layers.push((ring(x, y, *r), mix(*c, self.shade, 0.34), 1.0));
            layers.push((ring(x + 0.9, y + 2.2, r - 0.8), mix(*c, self.shade, 0.22), 1.0));
            layers.push((ring(x + 1.7, y + 4.2, r - 1.6), mix(*c, self.shade, 0.11), 1.0));
            layers.push((ring(x + 2.5, y + 6.4, r - 2.4), *c, 1.0));
        }
        self.ui.stack(&layers);
    }

    fn arrow(&mut self, cx: f32, cy: f32, dir: f32, r: f32, c: Rgb) {
        self.ui.poly(&[(cx - dir * r * 0.6, cy - r), (cx + dir * r * 0.8, cy), (cx - dir * r * 0.6, cy + r), (cx - dir * r * 0.15, cy)], c, 1.0);
    }

    /// Picture turned about the middle of `r`.
    fn print(&mut self, px: &[u8], iw: u32, ih: u32, r: Rect, turn: f32) {
        let (s, (sin, cos)) = (self.ui.s, turn.sin_cos());
        if iw < 2 || ih < 2 || px.len() < iw as usize * ih as usize * 4 { return; }
        // Cut a little inside: the thumbs come with round corners.
        let k = (iw as f32 * 0.95 / r.w).min(ih as f32 * 0.95 / r.h);
        let (hw, hh) = (r.w * 0.5 + 0.5 / s, r.h * 0.5 + 0.5 / s);
        let half = r.h * cos.abs() + r.w * sin.abs();
        // Source position in 65536ths, and how it moves with each pixel.
        let one = 65536.0;
        let (du, dv) = ((cos / s * k * one) as i32, (-sin / s * k * one) as i32);
        let most = ((iw as i32 - 2) << 16 | 0xffff, (ih as i32 - 2) << 16 | 0xffff);
        let (row, w) = (iw as usize * 4, self.ui.w as i32);
        for y in (((r.cy() - half * 0.5) * s) as i32 - 1).max(0)..(((r.cy() + half * 0.5) * s) as i32 + 2).min(self.ui.h as i32) {
            let dy = (y as f32 + 0.5) / s - r.cy();
            // The part of this row that lies between both pairs of edges.
            let (mut lo, mut hi) = ((-hw - dy * sin) / cos, (hw - dy * sin) / cos);
            if sin.abs() > 1e-4 {
                let (a, b) = ((dy * cos - hh) / sin, (dy * cos + hh) / sin);
                (lo, hi) = (lo.max(a.min(b)), hi.min(a.max(b)));
            } else if (dy * cos).abs() > hh { continue; }
            let (x0, x1) = ((((lo + r.cx()) * s).floor() as i32).max(0), (((hi + r.cx()) * s).ceil() as i32).min(w));
            if x0 >= x1 { continue; }
            let dx = (x0 as f32 + 0.5) / s - r.cx();
            let (mut u, mut v) = (dx * cos + dy * sin, dy * cos - dx * sin);
            let (mut su, mut sv) = (((iw as f32 * 0.5 + u * k - 0.5) * one) as i32, ((ih as f32 * 0.5 + v * k - 0.5) * one) as i32);
            for x in x0..x1 {
                let keep = ((r.w * 0.5 - u.abs()).min(r.h * 0.5 - v.abs()) * s + 0.5).min(1.0);
                if keep > 0.0 {
                    let (cu, cv) = (su.clamp(0, most.0), sv.clamp(0, most.1));
                    let (fx, fy) = ((cu >> 8 & 255) as u32, (cv >> 8 & 255) as u32);
                    let i = (cv >> 16) as usize * row + (cu >> 16) as usize * 4;
                    let (a, b) = (&px[i..i + 8], &px[i + row..i + row + 8]);
                    let c = std::array::from_fn(|c| {
                        let (t, l) = (a[c] as u32 * (256 - fx) + a[c + 4] as u32 * fx, b[c] as u32 * (256 - fx) + b[c + 4] as u32 * fx);
                        ((t * (256 - fy) + l * fy + 32768) >> 16) as u8
                    });
                    self.ui.blend(x, y, c, keep);
                }
                u += cos / s;
                v -= sin / s;
                su += du;
                sv += dv;
            }
        }
    }

    fn head(&mut self, title: &str, query: &str, count: &str) {
        let w = self.ui.width();
        self.letters(title, At::Left, 26.0, 34.0, 38.0, 2.5, self.lead);
        let r = rect(24.0, 62.0, w - 48.0, 38.0);
        self.slot(r, 5.0, mix(self.sheet, self.lead, 0.16));
        let q = self.label(16.0, self.soft);
        let nw = self.ui.text(q, At::Right, r.right() - 14.0, r.cy(), count);
        if query.is_empty() {
            self.ui.text(q, At::Left, r.x + 16.0, r.cy(), "Type to search");
        } else {
            let q = self.body(15.0, self.ink);
            let shown = self.ui.fit(q, query, r.w - nw - 60.0);
            let end = self.ui.text(q, At::Left, r.x + 16.0, r.cy(), &shown);
            self.ui.fill(rect(r.x + 19.0 + end, r.cy() - 9.0, 2.0, 18.0), self.lead, 1.0);
        }
    }

    fn nothing(&mut self, cy: f32, title: &str, hint: &str) {
        let w = self.ui.width();
        self.letters(title, At::Centre, w * 0.5, cy - 14.0, 32.0, 2.0, self.lead);
        let t = self.label(16.5, self.soft);
        self.ui.text(t, At::Centre, w * 0.5, cy + 20.0, hint);
    }

    // ------------------------------------------------------------------

    fn control_center(&mut self, v: &Cc) {
        let w = self.ui.width();
        let (lead, second, sheet) = (self.lead, self.second, self.sheet);
        self.well(w - 78.0, 40.0, &[166.0, 126.0, 88.0, 54.0], &[mix(sheet, lead, 0.34), mix(sheet, lead, 0.68), lead, second]);
        self.letters(&v.time, At::Left, 24.0, 58.0, 104.0, 5.0, self.ink);
        let t = self.label(19.0, self.ink);
        self.ui.text(t, At::Left, 26.0, 118.0, &format!("{}, {}", v.weekday, v.date));
        // The bell lies at the bottom of the well.
        let r = rect(w - 78.0 - 27.0, 16.0, 54.0, 54.0);
        let t = self.ui.press(r, Hit::Notifications);
        let n = v.unread.unwrap_or(0);
        let lift = 5.0 + 4.0 * t.hover - 5.0 * t.press;
        self.dot(r.cx(), r.cy() - t.hover * 1.5, 24.0, self.white, lift);
        if n > 0 {
            let q = self.title(27.0, self.ink);
            self.ui.text(q, At::Centre, r.cx(), r.cy() - t.hover * 1.5, &n.min(999).to_string());
        } else { self.ui.icon("bell", r.cx(), r.cy() - t.hover * 1.5, 23.0, self.soft); }
        if let Some(b) = v.battery {
            let c = self.on(lead);
            let tag = cut(rect(w - 84.0, 92.0, 60.0, 28.0), 1.6, 0.04, 77);
            self.lay(&tag, self.white, 4.0);
            let _ = c;
            let q = self.title(18.0, if b <= 20 { readable(second, self.white, 3.0) } else { self.ink });
            self.ui.text(q, At::Centre, w - 54.0, 106.0, &format!("{b}%"));
        }
        // Four cards that turn over.
        let cw = (w - 48.0 - 36.0) / 4.0;
        for (i, k) in v.toggles.iter().enumerate() {
            let r = rect(24.0 + i as f32 * (cw + 12.0), 144.0, cw, 100.0);
            let t = self.ui.press(r, Hit::Toggle(i));
            let turn = self.ui.spring(10 + i as u32, k.on as u8 as f32, GLIDE, 0.004);
            let open = (PI * turn).cos().abs().max(0.03);
            let on = turn > 0.5;
            let c = if on { lead } else { self.white };
            let lift = (4.0 + 5.0 * t.hover - 4.0 * t.press + 10.0 * (1.0 - open)).max(1.0);
            let mut p = cut(r.shift(0.0, -2.0 * t.hover + 2.0 * t.press), 2.4, wobble(i as u32 + 3) * 0.022, i as u32 + 11);
            scale_x(&mut p, r.cx(), open);
            self.lay(&p, c, lift);
            if open < 0.9 { continue; }
            let ink = self.on(c);
            let dy = -2.0 * t.hover + 2.0 * t.press;
            self.ui.icon(k.icon, r.cx(), r.y + 30.0 + dy, 30.0, if on { ink } else { self.soft });
            let q = self.title(17.5, ink);
            self.ui.text(q, At::Centre, r.cx(), r.y + 62.0 + dy, k.name);
            let q = self.label(15.0, mix(ink, c, 0.22));
            let state = self.ui.fit(q, &k.state, cw - 12.0);
            self.ui.text(q, At::Centre, r.cx(), r.y + 81.0 + dy, &state);
        }
        // Two strips drawn out of a slot by their tab.
        for (k, (level, icon, c, more)) in [(v.display, "sun", lead, Hit::DisplaySettings), (v.sound, "volume", second, Hit::SoundOutputs)].into_iter().enumerate() {
            let y = 262.0 + k as f32 * 56.0;
            let r = rect(24.0, y, w - 48.0 - 56.0, 42.0);
            self.slot(rect(r.x, r.y + 5.0, r.w, 32.0), 5.0, mix(sheet, self.shade, 0.22));
            if let Some(level) = level {
                let tab = 58.0;
                let (at, t) = self.ui.slide(r, k as u8, Track::Across { x0: r.x + tab * 0.5, x1: r.right() - tab * 0.5 }, level);
                let x = r.x + (r.w - tab) * at;
                let ink = self.on(c);
                let strip = [(r.x, r.y + 9.0), (x + 12.0, r.y + 8.0), (x + 12.0, r.y + 34.0), (r.x, r.y + 33.0)];
                self.ui.poly(&strip, mix(c, self.shade, 0.10), 1.0);
                let lift = 5.0 + 3.0 * t.hover - 3.0 * t.press;
                self.lay(&cut(rect(x, r.y, tab, r.h), 1.5, 0.05 * (level - at) * 20.0, 30 + k as u32), c, lift);
                let q = self.title(20.0, ink);
                self.ui.text(q, At::Centre, x + tab * 0.5, r.cy(), &format!("{}", (level * 100.0).round() as i32));
                if x > r.x + 34.0 { self.ui.icon(icon, r.x + 20.0, r.cy(), 20.0, ink); }
                else { self.ui.icon(icon, r.right() - 22.0, r.cy(), 20.0, self.ink); }
            } else {
                self.ui.icon(icon, r.x + 20.0, r.cy(), 20.0, self.soft);
                let q = self.label(16.0, self.ink);
                self.ui.text(q, At::Left, r.x + 40.0, r.cy(), if k == 0 { "No display control" } else { "No sound device" });
            }
            let b = rect(w - 24.0 - 42.0, y, 42.0, 42.0);
            let t = self.ui.press(b, more);
            self.dot(b.cx(), b.cy(), 19.0, self.white, 4.0 + 3.0 * t.hover - 3.0 * t.press);
            self.arrow(b.cx() + 2.0 * t.hover, b.cy(), 1.0, 7.0, self.ink);
        }
        // Folder tabs.
        let at = self.ui.spring(30, v.profile as f32, GLIDE, 0.003);
        let (pw, y) = ((w - 48.0) / 3.0, 378.0);
        for (i, name) in PROFILES.iter().enumerate() {
            let r = rect(24.0 + i as f32 * pw, y, pw, 40.0);
            let t = self.ui.press(r, Hit::Profile(i));
            let near = (1.0 - (at - i as f32).abs()).clamp(0.0, 1.0);
            let up = 9.0 * near + 3.0 * t.hover * (1.0 - near);
            let c = mix(self.white, second, near);
            let x = r.x + 5.0;
            let p = [(x, y + 60.0), (x + 7.0, y + 10.0 - up), (x + 13.0, y + 5.0 - up), (x + pw - 23.0, y + 5.0 - up), (x + pw - 17.0, y + 10.0 - up), (x + pw - 10.0, y + 60.0)];
            self.lay(&p, c, 3.0 + 3.0 * near);
            let q = self.title(17.5, mix(self.soft, self.on(second), near));
            self.ui.text(q, At::Centre, r.cx(), y + 24.0 - up * 0.7, name);
        }
    }

    fn scissors(&mut self, x: f32, y: f32, open: f32) {
        // Blades point right, handles left.
        let (steel, grip) = (self.ink, self.second);
        for d in [-1.0f32, 1.0] {
            let a = d * (0.10 + 0.30 * open);
            let (s, c) = a.sin_cos();
            let at = |u: f32, v: f32| (x + u * c - v * s, y + u * s + v * c);
            let (hx, hy) = at(-19.0, d * 6.5);
            self.ui.arc(hx, hy, 6.5, 3.4, 0.0, 7.0, false, grip, 1.0);
            self.ui.poly(&[at(-14.0, d * 5.0), at(-12.0, d * 1.0), at(0.0, -2.6), at(17.0, -2.6), at(27.0, d * 1.2), at(17.0, 2.2), at(0.0, 2.6)], steel, 1.0);
        }
        self.ui.disc(x, y, 1.8, self.white, 1.0);
    }

    fn music(&mut self, v: &Song) {
        let w = self.ui.width();
        let Some(title) = &v.title else {
            let (lead, second, sheet) = (self.lead, self.second, self.sheet);
            self.well(w - 118.0, 78.0, &[176.0, 132.0, 92.0, 52.0], &[mix(sheet, lead, 0.34), mix(sheet, lead, 0.68), lead, second]);
            self.letters(&v.time, At::Left, 28.0, 66.0, 116.0, 5.0, self.ink);
            let t = self.label(20.0, self.ink);
            self.ui.text(t, At::Left, 30.0, 136.0, &format!("{}, {}", v.weekday, v.date));
            let q = self.label(17.0, self.on(second));
            self.ui.text(q, At::Centre, w - 114.0 + self.wind.0 * 20.0, 74.0 + self.wind.1 * 14.0, "No music");
            self.ui.text(q, At::Centre, w - 114.0 + self.wind.0 * 20.0, 94.0 + self.wind.1 * 14.0, "playing");
            return;
        };
        let play = self.ui.spring(1, v.playing as u8 as f32, GLIDE, 0.004);
        let t0 = if v.playing { self.ui.clock() } else { 0.0 };
        // The record slides out of its sleeve to play.
        let (cx, cy) = (92.0 + 56.0 * play, 86.0);
        self.dot(cx, cy, 58.0, self.ink, 4.0);
        for r in [51.0, 44.0, 37.0, 30.0] { self.ui.arc(cx, cy, r, 0.9, 0.0, 7.0, false, self.white, 0.16); }
        self.ui.disc(cx, cy, 21.0, self.second, 1.0);
        for k in 0..2 {
            // What shows that it turns.
            let a = t0 * 2.4 + k as f32 * PI;
            self.ui.arc(cx, cy, 40.0, 15.0, a, 0.42, false, self.white, 0.13);
            self.ui.arc(cx, cy, 15.0, 3.0, a, 1.0, true, self.on(self.second), 0.85);
        }
        self.ui.disc(cx, cy, 3.4, self.sheet, 1.0);
        let r = rect(24.0, 24.0, 124.0, 124.0);
        self.lay(&cut(r, 1.4, -0.025, 5), self.white, 6.0);
        match &v.cover {
            Some(px) => self.print(px, COVER as u32, COVER as u32, r.grow(-6.0), -0.025),
            None => {
                self.lay(&cut(r.grow(-6.0), 1.0, -0.025, 6), self.lead, 1.0);
                let c = self.on(self.lead);
                self.letters(&title.chars().next().unwrap_or('*').to_uppercase().to_string(), At::Centre, r.cx(), r.cy(), 84.0, 3.0, c);
            }
        }
        let x = 224.0;
        let room = w - 196.0 - x;
        let t = self.body(22.0, self.ink);
        let name = self.ui.fit(t, title, room);
        self.ui.text(t, At::Left, x, 44.0, &name);
        if let Some(a) = &v.artist {
            let t = self.body(15.0, self.soft);
            let a = self.ui.fit(t, a, room);
            self.ui.text(t, At::Left, x, 73.0, &a);
        }
        for (i, (bx, r)) in [(w - 162.0, 21.0), (w - 100.0, 31.0), (w - 38.0, 21.0)].into_iter().enumerate() {
            let by = 58.0;
            let t = self.ui.press(rect(bx - r, by - r, 2.0 * r, 2.0 * r), Hit::Transport(i as u8));
            let c = if i == 1 { self.lead } else { self.white };
            let y = by - 1.5 * t.hover + 1.5 * t.press;
            self.dot(bx, y, r, c, 5.0 + 4.0 * t.hover - 5.0 * t.press);
            let ink = self.on(c);
            self.ui.icon(["previous", if v.playing { "pause" } else { "play" }, "next"][i], bx + if i == 1 && !v.playing { 2.0 } else { 0.0 }, y, if i == 1 { 28.0 } else { 19.0 }, ink);
        }
        // Scissors on their way along the dotted line.
        let (x1, y) = (w - 28.0, 120.0);
        let at = x + (x1 - x) * self.ui.spring(2, v.progress, TRACK, 0.0005);
        let open = (at - x) * 0.05;
        let c = self.lead;
        self.ui.poly(&[(x, y - 1.0 - open.min(2.5)), (at, y - 0.6), (at, y + 0.6), (x, y + 1.0 + open.min(2.5))], c, 1.0);
        let mut d = at.max(x + 26.0) + 31.0;
        while d < x1 { self.ui.line(d, y, (d + 6.0).min(x1), y, 2.0, self.soft, 0.75); d += 13.0; }
        let snip = if v.playing { 0.5 + 0.5 * (t0 * 7.0).sin() } else { 0.35 };
        self.scissors(at.max(x + 26.0), y, snip);
        let t = self.label(15.5, self.soft);
        self.ui.text(t, At::Left, x, 147.0, &v.elapsed);
        self.ui.text(t, At::Right, x1, 147.0, &v.total);
    }

    fn calendar(&mut self, v: &Month) {
        // A block of days to tear off.
        let r = rect(28.0, 34.0, 148.0, 196.0);
        for i in (1..4).rev() { self.lay(&cut(r.shift(i as f32 * 1.6, i as f32 * 3.0), 1.2, 0.006 * i as f32, 60 + i), mix(self.white, self.shade, 0.05 * i as f32), 2.5); }
        self.lay(&cut(r, 1.0, 0.0, 60), self.white, 2.0);
        let c = self.on(self.lead);
        self.lay(&cut(rect(r.x - 2.0, r.y - 4.0, r.w + 4.0, 44.0), 1.0, 0.0, 65), self.lead, 3.0);
        let q = self.title(23.0, c);
        self.ui.text(q, At::Centre, r.cx(), r.y + 18.0, v.weekday);
        for x in [r.x + 34.0, r.right() - 34.0] {
            self.ui.disc(x, r.y - 4.0, 5.0, mix(self.sheet, self.shade, 0.5), 1.0);
            self.ui.line(x, r.y - 16.0, x, r.y - 4.0, 4.0, self.ink, 1.0);
        }
        self.letters(&v.day.to_string(), At::Centre, r.cx(), r.y + 118.0, 134.0, 4.0, self.ink);
        // The month.
        let (x0, pitch) = (218.0, 44.0);
        let mid = x0 + 3.0 * pitch;
        self.letters(v.name, At::Centre, mid - 20.0, 36.0, 28.0, 2.0, self.lead);
        let half = { let q = self.title(28.0, self.lead); self.ui.text_width(q, v.name) * 0.5 };
        let q = self.label(19.0, self.soft);
        self.ui.text(q, At::Left, mid - 20.0 + half + 9.0, 38.0, &v.year.to_string());
        for (d, x) in [(-1, x0), (1, x0 + 6.0 * pitch)] {
            let t = self.ui.press(rect(x - 17.0, 18.0, 34.0, 34.0), Hit::Month(d));
            self.dot(x, 35.0, 15.5, self.white, 3.5 + 3.0 * t.hover - 3.0 * t.press);
            self.arrow(x + d as f32 * 2.0 * t.hover, 35.0, d as f32, 6.0, self.ink);
        }
        for (i, n) in WEEKDAYS.iter().enumerate() {
            let here = v.today.is_some_and(|t| t.1 == i);
            let q = self.label(16.0, if here { readable(self.lead, self.sheet, 3.5) } else { self.soft });
            self.ui.text(q, At::Centre, x0 + i as f32 * pitch, 74.0, &n[..2]);
        }
        for (row, week) in v.days.iter().enumerate() {
            for (col, (day, here)) in week.iter().enumerate() {
                let (cx, cy) = (x0 + col as f32 * pitch, 100.0 + row as f32 * 28.0);
                let today = v.today == Some((row, col));
                if today { self.dot(cx, cy, 15.0, self.lead, 3.5); }
                let c = if today { self.on(self.lead) } else if *here { self.ink } else { mix(self.sheet, self.soft, 0.55) };
                let q = if today { self.title(18.0, c) } else { self.label(18.0, c) };
                self.ui.text(q, At::Centre, cx, cy, &day.to_string());
            }
        }
    }

    /// Slip of paper with a torn right end.
    fn slip(&self, r: Rect, seed: u32) -> Vec<(f32, f32)> {
        let mut p = vec![(r.x, r.y + wobble(seed)), (r.right(), r.y)];
        let n = 9;
        for i in 1..n { p.push((r.right() - 3.0 - 3.0 * wobble(seed * 13 + i) - if i % 2 == 0 { 3.0 } else { 0.0 }, r.y + r.h * i as f32 / n as f32)); }
        p.extend([(r.right() - 1.0, r.bottom()), (r.x, r.bottom() + wobble(seed + 5))]);
        p
    }

    fn launcher(&mut self, v: &Apps) {
        let count = if v.total == 1 { "1 app".into() } else { format!("{} apps", v.total) };
        self.head("Apps", &v.query, &count);
        if v.rows.is_empty() { return self.nothing(162.0, "Nothing found", "Backspace to change the search"); }
        let (y0, pitch, w) = (114.0, 46.0, self.ui.width());
        let sel = self.ui.spring(1, v.selected as f32, GLIDE, 0.004);
        // Cards in a box, each before the last; the chosen one is pulled up.
        for (i, a) in v.rows.iter().enumerate() {
            let r = rect(24.0, y0 + i as f32 * pitch, w - 56.0, pitch);
            let t = self.ui.press(r, Hit::Launch(i));
            let near = (1.0 - (sel - i as f32).abs()).clamp(0.0, 1.0);
            let out = 10.0 * near + 4.0 * t.hover * (1.0 - near) - 4.0 * t.press;
            let c = mix(mix(self.white, self.sheet, 0.35 * (i % 2) as f32), self.lead, near);
            let card = rect(r.x + out, r.y + 1.0, r.w - 10.0, pitch + 8.0);
            self.lay(&cut(card, 1.2, 0.0, 80 + i as u32), c, 3.0 + 4.0 * near);
            let cy = r.y + pitch * 0.5 + 1.0;
            let ink = mix(self.ink, self.on(self.lead), near);
            match a.icon {
                Some(px) => self.ui.image(px, 24, 24, rect(card.x + 16.0, cy - 13.0, 26.0, 26.0), 0.0, 1.0),
                None => {
                    self.ui.disc(card.x + 29.0, cy, 13.0, mix(self.second, self.white, 0.5 * near), 1.0);
                    let q = self.title(17.0, self.on(mix(self.second, self.white, 0.5 * near)));
                    self.ui.text(q, At::Centre, card.x + 29.0, cy, &a.name.chars().next().unwrap_or(' ').to_uppercase().to_string());
                }
            }
            let q = self.body(15.0, ink);
            let name = self.ui.fit(q, a.name, w - 160.0);
            self.ui.text(q, At::Left, card.x + 56.0, cy, &name);
        }
        self.bottom_edge(y0 + pitch * v.rows.len() as f32);
        self.pager(v.offset, v.rows.len(), v.total, y0 + 4.0, pitch * v.rows.len() as f32 - 8.0);
    }

    /// The front of the box the cards stand in.
    fn bottom_edge(&mut self, y: f32) {
        let (w, h) = (self.ui.width(), self.ui.height());
        let p = [(-10.0, y + 2.0), (w * 0.3, y + 1.0), (w * 0.7, y + 3.0), (w + 10.0, y + 1.0), (w + 10.0, h + 20.0), (-10.0, h + 20.0)];
        for (d, a) in [(5.0, 0.05), (3.0, 0.07), (1.5, 0.10)] { self.ui.poly(&p.map(|q| (q.0, q.1 - d)), self.shade, a); }
        self.ui.poly(&p, self.sheet, 1.0);
    }

    fn pager(&mut self, offset: usize, shown: usize, total: usize, y: f32, h: f32) {
        if total <= shown { return; }
        let x = self.ui.width() - 15.0;
        self.ui.line(x, y, x, y + h, 1.6, self.soft, 0.6);
        let at = self.ui.spring(2, offset as f32 / (total - shown) as f32, GLIDE, 0.002);
        self.dot(x, y + 6.0 + (h - 12.0) * at, 6.0, self.second, 2.5);
    }

    fn clipboard(&mut self, v: &Clips) {
        let count = if v.total == 1 { "1 item".into() } else { format!("{} items", v.total) };
        self.head("Clipboard", &v.query, &count);
        if v.rows.is_empty() {
            return if v.query.is_empty() { self.nothing(162.0, "Nothing copied yet", "What you copy shows up here") }
                   else { self.nothing(162.0, "Nothing found", "Backspace to change the search") };
        }
        let (y0, pitch, w) = (114.0, 50.0, self.ui.width());
        let sel = self.ui.spring(1, v.selected as f32, GLIDE, 0.004);
        for (i, c) in v.rows.iter().enumerate() {
            let r = rect(24.0, y0 + i as f32 * pitch, w - 56.0, pitch - 6.0);
            let t = self.ui.press(r, Hit::Clip(i));
            let near = (1.0 - (sel - i as f32).abs()).clamp(0.0, 1.0);
            let r = r.shift(9.0 * near + 3.0 * t.hover * (1.0 - near) - 3.0 * t.press, -1.0 * near);
            let r = rect(r.x, r.y, r.w - 9.0 - 14.0 * wobble(i as u32 + 90).abs() * (1.0 - near), r.h);
            let paper = mix(self.white, self.lead, near);
            let p = self.slip(r, 90 + i as u32);
            self.lay(&p, paper, 2.5 + 4.5 * near);
            let ink = mix(self.ink, self.on(self.lead), near);
            let cy = r.cy();
            if let Some(px) = &c.image {
                self.print(px, 32, 32, rect(r.x + 10.0, cy - 16.0, 32.0, 32.0), 0.05 * wobble(i as u32));
            } else {
                for (k, len) in [18.0, 22.0, 12.0].into_iter().enumerate() {
                    let y = cy - 6.5 + 6.5 * k as f32;
                    self.ui.line(r.x + 15.0, y, r.x + 15.0 + len, y, 2.0, ink, 0.55);
                }
            }
            let q = self.body(14.0, ink);
            let label = self.ui.fit(q, &c.label, r.w - 84.0);
            self.ui.text(q, At::Left, r.x + 54.0, cy - 8.0, &label);
            let q = self.label(14.5, mix(ink, paper, 0.25));
            self.ui.text(q, At::Left, r.x + 54.0, cy + 10.5, &c.about);
        }
        self.pager(v.offset, v.rows.len(), v.total, y0 + 4.0, pitch * v.rows.len() as f32 - 14.0);
    }

    fn wallpaper(&mut self, v: &Walls) {
        let w = self.ui.width();
        let count = if v.matches == v.total { format!("{} pictures", v.total) } else { format!("{} of {}", v.matches, v.total) };
        self.head("Wallpapers", &v.query, &count);
        if v.around.is_empty() { return self.nothing(230.0, "Nothing found", "Backspace to change the search"); }
        let mid = w * 0.5;
        // Prints spread on the table. Moving on shuffles them along.
        self.ui.spring(6, v.around[MIDDLE].index as f32, TRACK, 0.5);
        let settle = self.ui.once(6, v.around[MIDDLE].index as f32, 0.34).map_or(0.0, |t| (1.0 - t).powi(3));
        for k in [1usize, 5, 2, 4, 3] {
            let d = k as f32 - MIDDLE as f32;
            let a = d.abs() as usize;
            let (cw, ch) = [(250.0, 156.0), (176.0, 112.0), (138.0, 90.0)][a];
            let (cx, cy) = (mid + d.signum() * [0.0, 208.0, 318.0][a], 226.0 + [0.0, 8.0, 14.0][a]);
            let r = rect(cx - cw * 0.5, cy - ch * 0.5, cw, ch);
            let wall = &v.around[k];
            let t = self.ui.press(r, Hit::Wallpaper(wall.index));
            let turn = d * 0.045 + if a == 0 { -0.012 + settle * 0.10 } else { settle * 0.05 * d.signum() } + 0.02 * t.hover * d.signum();
            let r = r.shift(0.0, -5.0 * t.hover - settle * 10.0 * (a == 0) as u8 as f32);
            self.lay(&cut(r, 0.8, turn, 100 + a as u32), [255; 3], if a == 0 { 9.0 } else { 5.0 } + 4.0 * t.hover - 3.0 * t.press);
            let pic = r.grow(if a == 0 { -8.0 } else { -6.0 });
            match wall.thumb(a == 0) {
                Some((px, iw, ih)) => self.print(&px, iw, ih, pic, turn),
                None => self.ui.poly(&cut(pic, 0.0, turn, 0), mix(self.sheet, self.lead, 0.4), 1.0),
            }
            if a == 0 { let tape = cut(rect(cx - 34.0, r.y - 10.0, 68.0, 20.0), 1.5, -0.05 + turn, 111); self.ui.poly(&tape, self.second, 0.86); }
        }
        let now = &v.around[MIDDLE];
        for (d, x) in [(-1, 52.0), (1, w - 52.0)] {
            let t = self.ui.press(rect(x - 25.0, 322.0, 50.0, 50.0), Hit::BrowseWalls(d));
            self.dot(x, 347.0, 23.0, self.lead, 5.0 + 4.0 * t.hover - 5.0 * t.press);
            self.arrow(x + d as f32 * 2.5 * t.hover, 347.0, d as f32, 9.5, self.on(self.lead));
        }
        let q = self.title(23.0, self.ink);
        self.ui.text(q, At::Centre, mid, 338.0, &now.theme);
        let q = self.label(16.5, self.soft);
        let place = if v.applied == Some(now.index) { format!("{} of {}, on the desktop", v.place, v.matches) } else { format!("{} of {}", v.place, v.matches) };
        self.ui.text(q, At::Centre, mid, 361.0, &place);
    }

    fn themes(&mut self, v: &Themes) {
        let w = self.ui.width();
        let count = if v.matches == v.total { format!("{} themes", v.total) } else { format!("{} of {}", v.matches, v.total) };
        self.head("Themes", &v.query, &count);
        let mut x = w - 24.0;
        let style = format!("Style: {}", v.style);
        for (i, (name, hit, lit)) in [("Undo", Hit::ThemeUndo, false), ("Accent", Hit::ThemeAccent, false), ("Auto", Hit::ThemeAuto, v.auto), (style.as_str(), Hit::NextStyle, false)].into_iter().enumerate() {
            let q = self.title(16.5, self.ink);
            let kw = self.ui.text_width(q, name) + 24.0;
            x -= kw;
            let r = rect(x, 18.0, kw, 32.0);
            let t = self.ui.press(r, hit);
            let c = if lit { self.second } else { self.white };
            self.lay(&cut(r.shift(0.0, -1.5 * t.hover + 1.5 * t.press), 1.5, wobble(i as u32 + 9) * 0.02, 120 + i as u32), c, 3.0 + 3.0 * t.hover - 3.0 * t.press);
            let q = self.title(16.5, self.on(c));
            self.ui.text(q, At::Centre, r.cx(), r.cy() - 1.5 * t.hover + 1.5 * t.press, name);
            x -= 9.0;
        }
        if v.rows.is_empty() { return self.nothing(230.0, "Nothing found", "Backspace to change the search"); }
        let a = &v.rows[0];
        let r = rect(24.0, 116.0, w - 48.0, 124.0);
        let t = self.ui.press(r, Hit::Theme(a.index));
        self.lay(&cut(r, 1.8, 0.0, 130), self.white, 5.0 + 3.0 * t.hover - 4.0 * t.press);
        let mut room = r.w - 40.0;
        if let Some((px, iw, ih)) = a.cover.as_ref().and_then(|c| c.thumb(true)) {
            let p = rect(r.right() - 186.0, r.y + 11.0, 166.0, 102.0);
            self.lay(&cut(p, 0.6, 0.03, 131), [255; 3], 4.0);
            self.print(&px, iw, ih, p.grow(-5.0), 0.03);
            room -= 190.0;
        }
        self.letters(&{ let q = self.title(30.0, self.ink); self.ui.fit(q, &a.name, room) }, At::Left, r.x + 20.0, r.y + 28.0, 30.0, 1.5, self.ink);
        let q = self.label(16.0, self.soft);
        self.ui.text(q, At::Left, r.x + 20.0, r.y + 53.0, &match a.wallpapers { 1 => "1 wallpaper".into(), n => format!("{n} wallpapers") });
        // Paint chips, fanned out.
        for (i, c) in a.colours.iter().enumerate() {
            let k = i as f32;
            let p = rect(r.x + 20.0 + k * (38.0 + 3.0 * t.hover), r.y + 72.0, 42.0, 38.0);
            self.lay(&cut(p, 1.0, 0.02 * (k - 2.5) * t.hover, 140 + i as u32), *c, 3.0);
        }
        for (i, a) in v.rows.iter().enumerate().skip(1) {
            let r = rect(24.0, 252.0 + (i - 1) as f32 * 40.0, w - 48.0, 36.0);
            let t = self.ui.press(r, Hit::Theme(a.index));
            if t.hover > 0.01 { self.lay(&cut(r, 1.2 * t.hover, 0.0, 150 + i as u32), mix(self.sheet, self.white, t.hover), 3.0 * t.hover - 2.0 * t.press); }
            let q = self.label(19.0, self.ink);
            let name = self.ui.fit(q, &a.name, r.w - 220.0);
            self.ui.text(q, At::Left, r.x + 20.0 + 4.0 * t.hover, r.cy(), &name);
            for (i, c) in a.colours.iter().enumerate() { self.dot(r.right() - 146.0 + i as f32 * 24.0, r.cy(), 11.0, *c, 2.0); }
        }
    }

    fn power(&mut self, v: &Power) {
        let w = self.ui.width();
        // A string across, and five tags on it.
        let sag = |x: f32| 16.0 + 10.0 * (PI * x / w).sin();
        for i in 0..40 { let (a, b) = (i as f32 / 40.0 * w, (i + 1) as f32 / 40.0 * w); self.ui.line(a, sag(a), b, sag(b), 1.8, self.ink, 0.8); }
        for (i, a) in v.actions.iter().enumerate() {
            let cx = 68.0 + i as f32 * 92.0;
            let r = rect(cx - 38.0, 34.0, 76.0, 104.0);
            let t = self.ui.press(r, Hit::Session(i));
            // It swings from its knot when touched.
            let swing = self.ui.spring(20 + i as u32, if t.hover > 0.5 { 1.0 } else { 0.0 }, SLOSH, 0.004);
            let turn = wobble(i as u32 + 2) * 0.03 + 0.075 * swing * if i % 2 == 0 { 1.0 } else { -1.0 };
            let (kx, ky) = (cx, sag(cx));
            let (s, c) = turn.sin_cos();
            let at = |x: f32, y: f32| (kx + x * c - y * s, ky + x * s + y * c);
            let hot = if i == 4 { 1.0 } else { t.hover };
            let paper = mix(self.white, if i == 4 { self.lead } else { self.second }, hot);
            let tag = [at(-15.0, 12.0), at(15.0, 12.0), at(37.0, 30.0), at(36.0, 110.0), at(-36.0, 111.0), at(-37.0, 30.0)];
            self.lay(&tag, paper, 5.0 + 4.0 * t.hover - 4.0 * t.press);
            let hole = at(0.0, 23.0);
            self.ui.disc(hole.0, hole.1, 4.2, mix(self.sheet, self.shade, 0.35), 1.0);
            self.ui.line(kx, ky, hole.0, hole.1, 1.8, self.ink, 0.9);
            let ink = self.on(paper);
            let p = at(0.0, 55.0);
            self.ui.icon(a.icon, p.0, p.1, 29.0, ink);
            let p = at(0.0, 91.0);
            let q = self.title(17.0, ink);
            self.ui.text(q, At::Centre, p.0, p.1, a.name);
        }
        let q = self.label(16.5, self.soft);
        self.ui.text(q, At::Centre, w * 0.5, 160.0, &v.uptime);
    }
}

impl Style for Paper {
    fn id(&self) -> &'static str { "paper" }
    fn name(&self) -> &'static str { "Paper" }

    fn skin(&self, wall: &ThemePalette) -> ThemePalette {
        // Light paper that has taken on a good deal of the wallpaper's colour.
        let background = mix([250, 249, 247], wall.lead, 0.20);
        let foreground = mix([24, 20, 30], wall.lead, 0.10);
        ThemePalette {
            background, foreground, foreground_muted: readable(mix(foreground, background, 0.42), background, 4.6),
            lead: readable(wall.lead, background, 2.2), second: readable(wall.second, background, 1.7),
            border: mix(background, foreground, 0.2), ..wall.clone()
        }
    }

    fn size(&self, panel: Panel, rows: usize) -> (u32, u32) {
        match panel {
            Panel::ControlCenter => (460, 424),
            Panel::Music => (660, 172),
            Panel::Calendar => (512, 264),
            Panel::Launcher => (500, if rows == 0 { 218 } else { 132 + 46 * rows as u32 }),
            Panel::Clipboard => (540, if rows == 0 { 218 } else { 124 + 50 * rows as u32 }),
            Panel::Wallpaper => (820, 388),
            Panel::Themes => (640, 424),
            Panel::Power => (504, 180),
        }
    }

    fn radius(&self, _: Panel) -> f32 { 22.0 }
    fn moves(&self) -> Moves { Moves { damping: -0.08, grid: 0.0 } }

    fn parts(&self) -> &dyn Parts { self }

    fn draw(&self, ui: &mut Ui, view: &View) {
        let mut t = Table::new(ui);
        match view {
            View::ControlCenter(v) => t.control_center(v),
            View::Music(v) => t.music(v),
            View::Calendar(v) => t.calendar(v),
            View::Launcher(v) => t.launcher(v),
            View::Clipboard(v) => t.clipboard(v),
            View::Wallpaper(v) => t.wallpaper(v),
            View::Themes(v) => t.themes(v),
            View::Power(v) => t.power(v),
        }
    }
}

fn line<'a>(ui: &Ui<'a>, how: Say, colour: Rgb) -> Type<'a> {
    let (font, px, track) = match how {
        Say::Head => (face(true), 23.0, 0.01),
        // Names and messages come in any script; the cut letters do not.
        Say::Title => (ui.medium, 13.2, 0.0),
        Say::Body => (ui.regular, 11.8, 0.0),
        Say::Note => (ui.medium, 10.6, 0.0),
    };
    Type { font, px, track, colour }
}

impl Parts for Paper {
    fn bend(&self, h: f32) -> f32 { if h < 50.0 { 9.0 } else { 13.0 } }

    fn say(&self, ui: &mut Ui, how: Say, at: At, x: f32, cy: f32, max: f32, text: &str, c: Rgb) -> f32 {
        let t = line(ui, how, c);
        let text = ui.fit(t, text, max);
        ui.text(t, at, x, cy, &text)
    }
    fn wide(&self, ui: &Ui, how: Say, text: &str) -> f32 { ui.text_width(line(ui, how, [0; 3]), text) }

    fn figures(&self, ui: &mut Ui, text: &str, cx: f32, cy: f32) {
        let mut t = Table::new(ui);
        let c = t.ink;
        t.letters(text, At::Centre, cx, cy, 20.5, 1.4, c);
    }

    fn mark(&self, ui: &mut Ui, sign: Sign, r: Rect, c: Rgb, plate: bool) {
        let Some(font) = sign.font else { return };
        let mut t = Table::new(ui);
        if plate {
            t.lay(&cut(r, r.w * 0.05, 0.05, sign.ch as u32), c, r.w * 0.09);
            let ink = t.on(c);
            ui.symbol(font, sign.ch, r.cx(), r.cy(), r.w * 0.58, ink);
        } else {
            let ink = readable(c, t.sheet, 3.0);
            ui.symbol(font, sign.ch, r.cx(), r.cy(), r.w * 0.86, ink);
        }
    }

    fn art(&self, ui: &mut Ui, rgba: &[u8], n: u32, r: Rect) {
        let mut t = Table::new(ui);
        let turn = if r.w < 30.0 { 0.0 } else { -0.05 };
        let white = t.white;
        t.lay(&cut(r, 0.6, turn, 8), white, r.w * 0.09);
        t.print(rgba, n, n, r.grow(-(r.w * 0.06).max(1.2)), turn);
    }

    fn meter(&self, ui: &mut Ui, r: Rect, level: f32, c: Rgb) {
        let mut t = Table::new(ui);
        let floor = mix(t.sheet, t.shade, 0.24);
        t.slot(rect(r.x, r.y + 3.0, r.w, r.h - 6.0), 3.0, floor);
        let tab = if r.w > 70.0 { 12.0 } else { 6.0 };
        let x = r.x + (r.w - tab) * level.clamp(0.0, 1.0);
        let strip = mix(c, t.shade, 0.10);
        t.ui.poly(&[(r.x, r.y + 5.5), (x + 3.0, r.y + 5.0), (x + 3.0, r.bottom() - 4.0), (r.x, r.bottom() - 4.5)], strip, 1.0);
        t.lay(&cut(rect(x, r.y, tab, r.h), 0.8, 0.04, 31), c, 2.4);
    }

    fn beat(&self, ui: &mut Ui, r: Rect, t: f32) {
        let mut p = Table::new(ui);
        let w = r.w / 3.0;
        for i in 0..3 {
            let k = i as f32;
            let h = r.h * (0.38 + 0.6 * ((t * (4.3 + k) + k * 2.3).sin() * 0.5 + 0.5));
            let x = r.x + k * w;
            let c = if i == 1 { p.second } else { p.lead };
            p.lay(&[(x, r.bottom()), (x + w * 0.5, r.bottom() - h), (x + w, r.bottom())], c, 1.4);
        }
    }

    fn wave(&self, ui: &mut Ui, r: Rect, bars: &[f32; BARS]) {
        // A torn edge each way: one sheet in front of the other.
        let mut t = Table::new(ui);
        let pitch = r.w / (BARS - 1) as f32;
        let (lead, second) = (t.lead, t.second);
        for (c, off, k0) in [(second, 1, 1.0), (lead, 0, 0.74)] {
            let edge = |up: f32| (0..BARS).map(move |i| {
                let b = bars[(i + off).min(BARS - 1)] * k0;
                let j = if i % 2 == 0 { 1.0 } else { 0.52 };
                (r.x + i as f32 * pitch, r.cy() - up * (r.h * 0.5 * b * j + 0.9))
            });
            let mut pts: Vec<_> = edge(1.0).collect();
            pts.extend(edge(-1.0).collect::<Vec<_>>().into_iter().rev());
            t.lay(&pts, c, 1.8);
        }
    }

    fn spin(&self, ui: &mut Ui, cx: f32, cy: f32, r: f32, t: f32) {
        // A pinwheel.
        let mut p = Table::new(ui);
        let r = r * 1.25;
        for i in 0..4 {
            let a = t * 5.0 + i as f32 * PI * 0.5;
            let at = |r: f32, a: f32| (cx + r * a.cos(), cy + r * a.sin());
            let c = if i % 2 == 0 { p.lead } else { p.second };
            p.ui.poly(&[(cx, cy), at(r * 0.72, a), at(r, a + 0.72), at(r * 0.5, a + 1.3)], c, 1.0);
        }
        let ink = p.ink;
        p.ui.disc(cx, cy, 1.5, ink, 1.0);
    }

    fn key(&self, ui: &mut Ui, r: Rect, t: Touch, lit: Option<Rgb>) -> (Rect, Rgb) {
        let mut p = Table::new(ui);
        let c = lit.unwrap_or(p.white);
        let b = r.grow(-1.0).shift(0.0, -1.2 * t.hover + 1.2 * t.press);
        let lift = (if r.h < 30.0 { 1.8 } else { 3.0 } + 2.0 * t.hover - 2.0 * t.press).max(0.6);
        p.lay(&cut(b, 1.3, 0.0, (r.y * 3.0) as u32 + r.w as u32), c, lift);
        (b, p.on(c))
    }
}
