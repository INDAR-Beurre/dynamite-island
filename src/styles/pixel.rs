//! Pixel: the island as a handheld game. One grid, four colours and their
//! dithers, own letters and figures, and a little fellow who runs along with
//! the music.

use super::pixel_art::{BIG, SPRITES, TEXT};
use super::*;
use crate::motion;

pub struct Pixel;

/// Logical px per pixel. Even, so it lands on whole device px at 1.5 and 2.
const P: f32 = 2.0;

/// Accented letters fall back to their base.
fn plain(c: char) -> &'static [char] {
    match c {
        'ä' => &['a', 'e'], 'ö' => &['o', 'e'], 'ü' => &['u', 'e'], 'ß' => &['s', 's'],
        'Ä' => &['A', 'e'], 'Ö' => &['O', 'e'], 'Ü' => &['U', 'e'],
        'á' | 'à' | 'â' | 'å' | 'ã' => &['a'], 'é' | 'è' | 'ê' | 'ë' => &['e'], 'í' | 'ì' | 'î' | 'ï' => &['i'],
        'ó' | 'ò' | 'ô' | 'õ' | 'ø' => &['o'], 'ú' | 'ù' | 'û' => &['u'], 'ç' => &['c'], 'ñ' => &['n'],
        'Á' | 'À' | 'Â' | 'Å' => &['A'], 'É' | 'È' | 'Ê' => &['E'], 'Ó' | 'Ô' | 'Ø' => &['O'], 'Ç' => &['C'], 'Ñ' => &['N'],
        '–' | '—' => &['-'], '’' | '‘' => &['\''], '“' | '”' | '„' => &['"'], _ => &[],
    }
}

fn letter(c: char) -> (u8, [u8; 9]) {
    TEXT.binary_search_by_key(&c, |g| g.0).map(|i| (TEXT[i].1, TEXT[i].2))
        // An empty box: something is there that these letters do not have.
        .unwrap_or((4, [30, 18, 18, 18, 18, 18, 30, 0, 0]))
}

fn letters(text: &str) -> impl Iterator<Item = (u8, [u8; 9])> + '_ {
    text.chars().flat_map(|c| {
        let p = plain(c);
        let one = p.is_empty().then_some(c);
        p.iter().copied().chain(one)
    }).map(letter)
}

/// Snap to the grid.
fn g(v: f32) -> f32 { (v / P).round() * P }

struct Screen<'u, 'a> {
    ui: &'u mut Ui<'a>,
    /// Darkest to lightest: screen, shadow, dim, then the two signature
    /// colours, and white.
    bg: Rgb, deep: Rgb, dim: Rgb, lead: Rgb, second: Rgb, white: Rgb, soft: Rgb,
}

impl<'u, 'a> Screen<'u, 'a> {
    fn new(ui: &'u mut Ui<'a>) -> Self {
        let p = &ui.pal;
        let (bg, lead, second, white, soft) = (p.background, p.lead, p.second, p.foreground, p.foreground_muted);
        Self { ui, bg, deep: mix(bg, lead, 0.16), dim: mix(bg, lead, 0.36), lead, second, white, soft }
    }

    fn bar(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgb) { self.ui.fill(rect(g(x), g(y), g(w), g(h)), c, 1.0); }

    /// A box with its corner pixels missing.
    fn chip(&mut self, r: Rect, c: Rgb) {
        self.bar(r.x + P, r.y, r.w - 2.0 * P, P, c);
        self.bar(r.x, r.y + P, r.w, r.h - 2.0 * P, c);
        self.bar(r.x + P, r.bottom() - P, r.w - 2.0 * P, P, c);
    }

    /// Every other pixel, like a chessboard; `level` 0..=3 quarters filled.
    fn dither(&mut self, r: Rect, c: Rgb, level: u8) {
        self.ui.cells(r, P, c, |x, y| match level { 0 => false, 1 => x & 1 == 0 && y & 1 == 0, 2 => (x + y) & 1 == 0, _ => !(x & 1 == 1 && y & 1 == 1) });
    }

    fn width(&self, text: &str, k: f32) -> f32 { letters(text).map(|l| (l.0 as f32 + 1.0) * P * k).sum::<f32>() - P * k }

    /// Text with pixels `k` times the grid; `cy` is the middle of a capital.
    fn text(&mut self, text: &str, at: At, x: f32, cy: f32, k: f32, c: Rgb) -> f32 {
        let (u, wide) = (P * k, self.width(text, k));
        let mut x = g(match at { At::Left => x, At::Centre => x - wide * 0.5, At::Right => x - wide });
        let y = g(cy - 3.5 * u);
        for (w, rows) in letters(text) {
            for (j, row) in rows.iter().enumerate() {
                let mut i = 0;
                while i < w {
                    if row >> (4 - i) & 1 == 0 { i += 1; continue; }
                    let from = i;
                    while i < w && row >> (4 - i) & 1 == 1 { i += 1; }
                    self.ui.fill(rect(x + from as f32 * u, y + j as f32 * u, (i - from) as f32 * u, u), c, 1.0);
                }
            }
            x += (w as f32 + 1.0) * u;
        }
        wide
    }

    fn fit(&self, text: &str, max: f32) -> String {
        if self.width(text, 1.0) <= max { return text.to_string(); }
        let mut out = String::new();
        let mut wide = self.width("..", 1.0) + 2.0 * P;
        for c in text.chars() {
            wide += self.width(&c.to_string(), 1.0) + P;
            if wide > max { break; }
            out.push(c);
        }
        out.trim_end().to_string() + ".."
    }

    fn big_width(text: &str, u: f32) -> f32 { text.chars().map(|c| if c == ':' { 3.0 } else { 8.0 }).sum::<f32>() * u - u }

    /// Large figures with pixels of `u` logical px and a hard shadow.
    fn big(&mut self, text: &str, x: f32, y: f32, u: f32, c: Rgb, shadow: Rgb) {
        for (d, c) in [(u, shadow), (0.0, c)] {
            let mut x = g(x) + d;
            for ch in text.chars() {
                let Some((_, rows)) = BIG.iter().find(|b| b.0 == ch) else { continue };
                for (j, row) in rows.iter().enumerate() {
                    for i in 0..7 {
                        if row >> (6 - i) & 1 == 1 { self.ui.fill(rect(x + i as f32 * u, g(y) + d + j as f32 * u, u, u), c, 1.0); }
                    }
                }
                x += if ch == ':' { 3.0 } else { 8.0 } * u;
            }
        }
    }

    /// A 12 x 12 picture with pixels of `k` grid units, top left at `x`, `y`.
    fn sprite(&mut self, name: &str, x: f32, y: f32, k: f32, ink: Rgb, tone: Rgb) {
        let Some((_, rows)) = SPRITES.iter().find(|s| s.0 == name) else { return debug_assert!(false, "{name}") };
        let (x, y, u) = (g(x), g(y), P * k);
        for (j, (a, b)) in rows.iter().enumerate() {
            for i in 0..12 {
                let c = if a >> (11 - i) & 1 == 1 { ink } else if b >> (11 - i) & 1 == 1 { tone } else { continue };
                self.ui.fill(rect(x + i as f32 * u, y + j as f32 * u, u, u), c, 1.0);
            }
        }
    }

    /// A picture in blocks of `u` logical px, colours cut down to a few steps.
    fn blocks(&mut self, px: &[u8], iw: u32, ih: u32, r: Rect, u: f32) {
        let (nx, ny) = ((r.w / u).round() as i32, (r.h / u).round() as i32);
        let k = (iw as f32 / nx as f32).min(ih as f32 / ny as f32);
        for y in 0..ny {
            for x in 0..nx {
                let at = |v: i32, n: i32, len: u32| (len as f32 * 0.5 + (v as f32 - n as f32 * 0.5) * k).max(0.0) as usize;
                let (x0, y0) = (at(x, nx, iw), at(y, ny, ih));
                let (x1, y1) = (at(x + 1, nx, iw).clamp(x0 + 1, iw as usize), at(y + 1, ny, ih).clamp(y0 + 1, ih as usize));
                let (mut sum, mut n) = ([0u32; 3], 0);
                for sy in (y0..y1).step_by(((y1 - y0) / 3).max(1)) {
                    for sx in (x0..x1).step_by(((x1 - x0) / 3).max(1)) {
                        let p = &px[(sy * iw as usize + sx) * 4..];
                        for c in 0..3 { sum[c] += p[c] as u32; }
                        n += 1;
                    }
                }
                // Six steps per channel, alternating rounding: ordered dither.
                let nudge = if (x + y) & 1 == 0 { 12.0 } else { -12.0 };
                let c = sum.map(|v| (((v as f32 / n.max(1) as f32 + nudge) / 51.0).round() * 51.0).clamp(0.0, 255.0) as u8);
                self.ui.fill(rect(r.x + x as f32 * u, r.y + y as f32 * u, u, u), c, 1.0);
            }
        }
    }

    /// A push button: it stands on a shadow and drops onto it.
    fn button(&mut self, r: Rect, t: Touch, face: Rgb, line: Rgb) -> Rect {
        let down = g(4.0 * t.press.clamp(0.0, 1.0));
        let b = rect(r.x, r.y + down, r.w, r.h - 4.0);
        if down < 4.0 { self.chip(rect(r.x, r.y + 4.0, r.w, r.h - 4.0), mix(self.bg, [0; 3], 0.55)); }
        self.chip(b, if t.hover > 0.5 { self.white } else { line });
        self.chip(b.grow(-P), face);
        b
    }

    /// Stars, a planet and two ridges that shift against each other as the
    /// pointer moves.
    fn sky(&mut self, h: f32, planet: (f32, f32, f32)) {
        let w = self.ui.width();
        let at = motion::light((w * 0.5, h));
        let lean = ((at.0 / w) - 0.5).clamp(-0.6, 0.6);
        self.ui.fill(rect(0.0, 0.0, w, h), self.deep, 1.0);
        let (bg, dim, lead) = (self.bg, self.dim, self.lead);
        self.dither(rect(0.0, h * 0.42, w, h * 0.2), dim, 1);
        self.dither(rect(0.0, h * 0.62, w, h * 0.38), dim, 2);
        for i in 0..34u32 {
            let k = i.wrapping_mul(2654435761);
            let (x, y) = ((k >> 8) % w as u32, (k >> 20) % (h * 0.62) as u32);
            let c = if i % 5 == 0 { self.white } else { self.soft };
            self.bar(x as f32 + lean * -4.0, y as f32 + 4.0, P, P, c);
        }
        // The planet, banded.
        let (cx, cy, r) = (planet.0 - lean * 14.0, planet.1, planet.2);
        let n = (r / 4.0) as i32;
        for j in -n..=n {
            let half = ((r * r - (j as f32 * 4.0).powi(2)).max(0.0).sqrt() / 4.0).round() * 4.0;
            let c = if (j + n) % 5 == 3 { mix(self.second, self.bg, 0.28) } else { self.second };
            self.ui.fill(rect(g(cx / 2.0) * 2.0 - half, g(cy) + j as f32 * 4.0, 2.0 * half, 4.0), c, 1.0);
        }
        for (depth, base, tall, c) in [(18.0, 0.80, 15.0, mix(self.bg, lead, 0.62)), (40.0, 0.95, 13.0, bg)] {
            let mut x = 0.0;
            while x < w {
                let p = (x + lean * depth) * 0.021 * if depth > 20.0 { 1.7 } else { 1.0 };
                let y = h * base - tall * (0.6 * p.sin() + 0.4 * (p * 2.3 + 1.0).sin()).abs() * 1.6;
                let y = (y / 4.0).round() * 4.0;
                if y < h { self.ui.fill(rect(x, y, 4.0, h - y), c, 1.0); }
                x += 4.0;
            }
        }
    }

    fn arrow(&mut self, cx: f32, cy: f32, dir: f32, k: f32, c: Rgb) {
        for i in 0..4 {
            let i = i as f32;
            let x = if dir > 0.0 { cx - 4.0 * k + i * P * k } else { cx + 2.0 * k - i * P * k };
            self.bar(x, cy - (4.0 - i) * P * k + P * k * 0.5, P * k, (4.0 - i) * 2.0 * P * k - P * k, c);
        }
    }

    fn head(&mut self, title: &str, query: &str, count: &str) {
        let w = self.ui.width();
        self.text(title, At::Left, 24.0, 32.0, 2.0, self.lead);
        let r = rect(24.0, 54.0, w - 48.0, 32.0);
        self.chip(r, self.dim);
        self.chip(r.grow(-P), self.bg);
        let nw = self.text(count, At::Right, r.right() - 14.0, r.cy(), 1.0, self.soft);
        self.arrow(r.x + 18.0, r.cy(), 1.0, 1.0, self.second);
        let x = r.x + 32.0;
        if query.is_empty() {
            self.text("Type to search", At::Left, x, r.cy(), 1.0, self.soft);
        } else {
            let q = self.fit(query, r.w - nw - 78.0);
            let q = self.text(&q, At::Left, x, r.cy(), 1.0, self.white);
            self.bar(x + q + 4.0, r.cy() - 7.0, 8.0, 14.0, self.second);
        }
    }

    fn nothing(&mut self, cy: f32, title: &str, hint: &str) {
        let cx = self.ui.width() * 0.5;
        self.sprite("chest", cx - 24.0, cy - 58.0, 2.0, self.dim, self.second);
        self.text(title, At::Centre, cx, cy + 12.0, 1.0, self.white);
        self.text(hint, At::Centre, cx, cy + 34.0, 1.0, self.soft);
    }

    /// Bar beside a list that is longer than what fits.
    fn pager(&mut self, offset: usize, shown: usize, total: usize, y: f32, h: f32) {
        if total <= shown { return; }
        let x = self.ui.width() - 18.0;
        self.dither(rect(x, y, 4.0, h), self.dim, 2);
        let len = g((h * shown as f32 / total as f32).max(16.0));
        let at = self.ui.spring(2, offset as f32 / (total - shown) as f32, TRACK, 0.002);
        self.bar(x, y + (h - len) * at, 4.0, len, self.lead);
    }

    // ------------------------------------------------------------------

    fn control_center(&mut self, v: &Cc) {
        let w = self.ui.width();
        self.sky(128.0, (w - 150.0, 58.0, 32.0));
        self.big(&v.time, 26.0, 24.0, 6.0, self.white, self.bg);
        let day = format!("{} {}", v.weekday, v.date);
        for (dx, dy) in [(-P, 0.0), (P, 0.0), (0.0, -P), (0.0, P), (P, P)] { self.text(&day, At::Left, 26.0 + dx, 106.0 + dy, 1.0, self.bg); }
        self.text(&day, At::Left, 26.0, 106.0, 1.0, self.white);
        // Mail.
        let n = v.unread.unwrap_or(0);
        let mw = if n > 9 { 68.0 } else { 56.0 };
        let r = rect(w - 24.0 - mw, 84.0, mw, 36.0);
        let t = self.ui.press(r, Hit::Notifications);
        let b = self.button(r, t, if n > 0 { self.lead } else { self.deep }, if n > 0 { self.white } else { self.dim });
        let ink = if n > 0 { self.bg } else { self.soft };
        if n > 0 {
            self.sprite("letter", b.x + 6.0, b.y + 4.0, 1.0, ink, ink);
            self.text(&n.min(99).to_string(), At::Centre, b.x + (mw + 30.0) * 0.5, b.cy(), 1.0, ink);
        } else { self.sprite("letter", b.cx() - 12.0, b.y + 4.0, 1.0, ink, ink); }
        // Battery cells, top right.
        if let Some(p) = v.battery {
            let r = rect(w - 74.0, 16.0, 50.0, 20.0);
            self.chip(r, self.white);
            self.bar(r.right(), r.y + 6.0, P, 8.0, self.white);
            self.chip(r.grow(-P), self.bg);
            let cells = (p as f32 / 20.0).ceil() as i32;
            for i in 0..cells { self.bar(r.x + 4.0 + i as f32 * 8.6, r.y + 4.0, 6.0, 12.0, if p <= 20 { self.second } else { self.lead }); }
        }
        // Four items.
        let (gap, sw) = (12.0, g((w - 48.0 - 36.0) / 4.0));
        for (i, k) in v.toggles.iter().enumerate() {
            let r = rect(24.0 + i as f32 * (sw + gap), 142.0, sw, 112.0);
            let t = self.ui.press(r, Hit::Toggle(i));
            let lit = self.ui.spring(10 + i as u32, k.on as u8 as f32, POP, 0.004);
            let on = lit > 0.5;
            let b = self.button(r, t, if on { self.lead } else { self.deep }, if on { self.white } else { self.dim });
            // Switched on, the item jumps.
            let hop = self.ui.once(10 + i as u32, k.on as u8 as f32, 0.42).filter(|_| k.on).map_or(0.0, |t| (4.0 * t * (1.0 - t) * 14.0 / 4.0).round() * 4.0);
            let (ink, tone) = if on { (self.bg, self.white) } else { (self.soft, self.dim) };
            if hop > 0.0 { self.dither(rect(b.cx() - 16.0, b.y + 58.0, 32.0, 4.0), self.bg, 2); }
            self.sprite(k.icon, b.cx() - 24.0, b.y + 10.0 - hop, 2.0, ink, tone);
            let name = ["Wi-Fi", "Caffeine", "Bluetooth", "Night"][i];
            self.text(name, At::Centre, b.cx(), b.y + 72.0, 1.0, if on { self.bg } else { self.white });
            let state = self.fit(&k.state, sw - 12.0);
            self.text(&state, At::Centre, b.cx(), b.y + 92.0, 1.0, if on { mix(self.bg, self.lead, 0.25) } else { self.soft });
        }
        // Two energy bars.
        for (k, (level, icon, c, more)) in [(v.display, "sun", self.lead, Hit::DisplaySettings), (v.sound, "volume", self.second, Hit::SoundOutputs)].into_iter().enumerate() {
            let y = 268.0 + k as f32 * 44.0;
            self.sprite(icon, 24.0, y + 6.0, 1.0, c, c);
            let r = rect(56.0, y, w - 56.0 - 116.0, 36.0);
            self.chip(r, self.dim);
            self.chip(r.grow(-P), self.bg);
            const N: usize = 16;
            let step = (r.w - 12.0) / N as f32;
            if let Some(level) = level {
                let (at, t) = self.ui.slide(r, k as u8, Track::Across { x0: r.x + 8.0, x1: r.right() - 8.0 }, level);
                let full = at * N as f32;
                for i in 0..N {
                    let part = (full - i as f32).clamp(0.0, 1.0);
                    let cell = rect(g(r.x + 7.0 + i as f32 * step), r.y + 8.0, g(step - 4.0), 20.0);
                    self.dither(cell, self.dim, 1);
                    if part > 0.0 {
                        let h = g(20.0 * part).max(P);
                        let last = part < 1.0 || i as f32 + 1.0 >= full;
                        let lift = if last && t.press > 0.5 { 4.0 } else { 0.0 };
                        self.bar(cell.x, cell.bottom() - h - lift, cell.w, h + 2.0 * lift, c);
                        self.bar(cell.x, cell.bottom() - h - lift, cell.w, P, self.white);
                    }
                }
                self.text(&format!("{}", (level * 100.0).round() as i32), At::Right, w - 68.0, y + 18.0, 1.0, self.white);
            } else {
                self.text("None", At::Left, r.x + 14.0, r.cy(), 1.0, self.soft);
            }
            let b = rect(w - 24.0 - 36.0, y, 36.0, 36.0);
            let t = self.ui.press(b, more);
            let f = self.button(b, t, self.deep, self.dim);
            self.arrow(f.cx() + 2.0, f.cy(), 1.0, 1.0, self.white);
        }
        // Mode select.
        let at = self.ui.spring(30, v.profile as f32, GLIDE, 0.004);
        let pw = (w - 48.0) / 3.0;
        self.dither(rect(24.0, 360.0, w - 48.0, P), self.dim, 3);
        for (i, name) in PROFILES.iter().enumerate() {
            let r = rect(24.0 + i as f32 * pw, 366.0, pw, 34.0);
            let t = self.ui.press(r, Hit::Profile(i));
            let here = i == v.profile;
            self.text(name, At::Centre, r.cx() + 6.0, r.cy(), 1.0, if here || t.hover > 0.5 { self.white } else { self.soft });
        }
        let i = at.round().clamp(0.0, 2.0) as usize;
        let near = (1.0 - (at - i as f32).abs() * 2.0).clamp(0.0, 1.0);
        let half = self.width(PROFILES[i], 1.0) * 0.5;
        self.arrow(24.0 + (at + 0.5) * pw - half - 6.0, 383.0 - g(10.0 * (1.0 - near)), 1.0, 1.0, self.second);
    }

    fn music(&mut self, v: &Song) {
        let w = self.ui.width();
        let (ground, h) = (146.0, self.ui.height());
        let play = v.playing && v.title.is_some();
        let t0 = if play { self.ui.clock() } else { 0.0 };
        let Some(title) = &v.title else {
            self.sky(ground, (w - 96.0, 62.0, 36.0));
            self.big(&v.time, 34.0, 26.0, 8.0, self.white, self.bg);
            self.text(&format!("{}, {}", v.weekday, v.date), At::Left, 34.0, 122.0, 1.0, self.white);
            self.ground(ground, h);
            self.sprite("stand", w - 200.0, ground - 48.0, 2.0, self.white, self.bg);
            self.text("No music playing", At::Right, w - 24.0, ground + 18.0, 1.0, self.white);
            return;
        };
        self.dither(rect(0.0, ground - 22.0, w, 22.0), self.deep, 2);
        // Cover.
        let r = rect(24.0, 22.0, 96.0, 96.0);
        self.chip(r.grow(4.0), self.white);
        self.chip(r.grow(P), self.bg);
        match &v.cover {
            Some(px) => self.blocks(px, COVER as u32, COVER as u32, r, 4.0),
            None => { self.ui.fill(r, self.deep, 1.0); self.sprite("coin", r.x, r.y, 4.0, self.lead, self.white); }
        }
        let x = 142.0;
        let room = w - 220.0 - x;
        let a = self.fit(title, room);
        self.text(&a, At::Left, x + P, 36.0 + P, 1.0, self.dim);
        self.text(&a, At::Left, x, 36.0, 1.0, self.white);
        if let Some(a) = &v.artist { let a = self.fit(a, room); self.text(&a, At::Left, x, 60.0, 1.0, self.lead); }
        self.text(&format!("{} / {}", v.elapsed, v.total), At::Left, x, 84.0, 1.0, self.soft);
        for (i, name) in ["previous", if v.playing { "pause" } else { "play" }, "next"].into_iter().enumerate() {
            let r = [rect(w - 204.0, 28.0, 44.0, 44.0), rect(w - 152.0, 18.0, 76.0, 64.0), rect(w - 68.0, 28.0, 44.0, 44.0)][i];
            let t = self.ui.press(r, Hit::Transport(i as u8));
            let b = self.button(r, t, if i == 1 { self.lead } else { self.deep }, if i == 1 { self.white } else { self.dim });
            let k = if i == 1 { 2.0 } else { 1.0 };
            let ink = if i == 1 { self.bg } else { self.white };
            let (sx, sy) = if i == 1 { (b.cx() - 24.0, b.cy() - 20.0) } else { (b.cx() - 12.0, b.cy() - 10.0) };
            self.sprite(name, sx, sy, k, ink, ink);
        }
        // The way through the song: coins ahead, the fellow in between, and
        // the flag at the end.
        self.ground(ground, h);
        let (x0, x1) = (138.0, w - 104.0);
        let at = self.ui.spring(2, v.progress, TRACK, 0.0005);
        let me = x0 + (x1 - x0) * at;
        let mut c = x0 + 56.0;
        while c < x1 + 4.0 {
            if c > me + 34.0 {
                let bob = if play { (((t0 * 5.0 + c * 0.02).sin() * 1.4).round() * P).abs() } else { 0.0 };
                self.sprite("coin", c, ground - 34.0 - bob, 1.0, self.second, self.white);
            }
            c += 28.0;
        }
        self.sprite("flag", x1 + 36.0, ground - 48.0, 2.0, self.lead, self.white);
        let step = (t0 * 9.0) as i32;
        let (pose, up): (&str, f32) = if play { (if step % 2 == 0 { "run0" } else { "run1" }, if step % 4 == 1 { 4.0 } else { 0.0 }) } else { ("stand", 0.0) };
        // Off with a leap when the music starts.
        self.ui.spring(40, play as u8 as f32, GLIDE, 0.01);
        let leap = self.ui.once(40, 1.0, 0.55).filter(|_| play).map_or(0.0, |t| (4.0 * t * (1.0 - t) * 26.0 / 4.0).round() * 4.0);
        let pose = if leap > 0.0 { "run1" } else { pose };
        self.sprite(pose, me, ground - 48.0 - up.max(leap), 2.0, self.white, self.bg);
    }

    /// Bricks to run on.
    fn ground(&mut self, y: f32, h: f32) {
        let w = self.ui.width();
        self.ui.fill(rect(0.0, y, w, h - y), self.dim, 1.0);
        self.ui.fill(rect(0.0, y, w, 4.0), self.lead, 1.0);
        let mut row = 0;
        let mut yy = y + 12.0;
        while yy < h {
            self.ui.fill(rect(0.0, yy, w, P), self.deep, 1.0);
            let mut x = if row % 2 == 0 { 14.0 } else { 0.0 };
            while x < w { self.ui.fill(rect(x, yy + P, P, 8.0), self.deep, 1.0); x += 28.0; }
            yy += 10.0;
            row += 1;
        }
    }

    fn calendar(&mut self, v: &Month) {
        let h = self.ui.height();
        // Left: today, on its own screen.
        self.ui.fill(rect(0.0, 0.0, 176.0, h), self.deep, 1.0);
        self.dither(rect(0.0, h - 88.0, 176.0, 40.0), self.dim, 1);
        self.dither(rect(0.0, h - 48.0, 176.0, 48.0), self.dim, 2);
        let day = v.day.to_string();
        let u = 8.0;
        self.big(&day, 90.0 - Self::big_width(&day, u) * 0.5, 66.0, u, self.lead, self.bg);
        self.text(v.weekday, At::Centre, 90.0, 188.0, 1.0, self.white);
        let (x0, y0, cw, ch) = (194.0, 82.0, 44.0, 32.0);
        let mid = x0 + 3.5 * cw;
        self.text(&format!("{} {}", v.name, v.year), At::Centre, mid, 34.0, 1.0, self.white);
        for (d, x) in [(-1, x0), (1, x0 + 7.0 * cw - 40.0)] {
            let r = rect(x, 16.0, 36.0, 36.0);
            let t = self.ui.press(r, Hit::Month(d));
            let b = self.button(r, t, self.deep, self.dim);
            self.arrow(b.cx() + if d > 0 { 2.0 } else { 0.0 }, b.cy(), d as f32, 1.0, self.white);
        }
        for (i, n) in WEEKDAYS.iter().enumerate() {
            let here = v.today.is_some_and(|t| t.1 == i);
            self.text(&n[..2], At::Centre, x0 + (i as f32 + 0.5) * cw - 2.0, 68.0, 1.0, if here { self.second } else { self.soft });
        }
        for (row, week) in v.days.iter().enumerate() {
            for (col, (day, here)) in week.iter().enumerate() {
                let r = rect(x0 + col as f32 * cw, y0 + row as f32 * ch, cw - 4.0, ch - 4.0);
                let today = v.today == Some((row, col));
                // Days already played are filled in.
                let done = *here && v.today.is_some_and(|t| (row, col) < t);
                if today {
                    self.chip(r.grow(P), self.white);
                    self.chip(r, self.lead);
                } else if *here {
                    self.chip(r, if done { self.dim } else { self.deep });
                }
                let c = if today { self.bg } else if *here { self.white } else { mix(self.bg, self.soft, 0.55) };
                self.text(&day.to_string(), At::Centre, r.cx(), r.cy(), 1.0, c);
            }
        }
    }

    /// The pointing hand of every menu ever, moving in steps.
    fn cursor(&mut self, y0: f32, pitch: f32, selected: usize) -> f32 {
        let y = self.ui.spring(1, y0 + selected as f32 * pitch, GLIDE, 0.15);
        let y = (y / 4.0).round() * 4.0;
        let w = self.ui.width();
        self.chip(rect(24.0, y, w - 52.0, pitch - 4.0), self.lead);
        self.dither(rect(26.0, y + pitch - 10.0, w - 56.0, 4.0), mix(self.lead, self.bg, 0.35), 2);
        self.arrow(40.0, y + pitch * 0.5 - 2.0, 1.0, 1.0, self.bg);
        y
    }

    fn launcher(&mut self, v: &Apps) {
        let count = if v.total == 1 { "1 app".into() } else { format!("{} apps", v.total) };
        self.head("Apps", &v.query, &count);
        if v.rows.is_empty() { return self.nothing(168.0, "Nothing found", "Backspace to change the search"); }
        let (y0, pitch, w) = (98.0, 40.0, self.ui.width());
        let touch: Vec<Touch> = (0..v.rows.len()).map(|i| self.ui.press(rect(24.0, y0 + i as f32 * pitch, w - 52.0, pitch - 4.0), Hit::Launch(i))).collect();
        let sy = self.cursor(y0, pitch, v.selected);
        for (i, a) in v.rows.iter().enumerate() {
            let y = y0 + i as f32 * pitch;
            let on = (sy - y).abs() < pitch * 0.5;
            if touch[i].hover > 0.5 && !on { self.dither(rect(26.0, y, w - 56.0, pitch - 4.0), self.dim, 1); }
            let push = if touch[i].press > 0.5 { 4.0 } else { 0.0 };
            let x = 56.0 + push;
            match a.icon {
                Some(px) => self.icon(px, rect(x, y + 6.0, 24.0, 24.0)),
                None => {
                    self.chip(rect(x, y + 6.0, 24.0, 24.0), if on { self.bg } else { self.dim });
                    self.text(&a.name.chars().next().unwrap_or(' ').to_string(), At::Centre, x + 12.0, y + 18.0, 1.0, self.white);
                }
            }
            let name = self.fit(a.name, w - 150.0);
            self.text(&name, At::Left, x + 38.0, y + 18.0, 1.0, if on { self.bg } else { self.white });
        }
        self.pager(v.offset, v.rows.len(), v.total, y0, pitch * v.rows.len() as f32 - 4.0);
    }

    /// An app icon on the grid; see-through pixels stay out.
    fn icon(&mut self, px: &[u8], r: Rect) {
        for y in 0..12usize {
            for x in 0..12usize {
                let (mut sum, mut a) = ([0u32; 3], 0u32);
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = &px[((y * 2 + dy) * 24 + x * 2 + dx) * 4..];
                    a += p[3] as u32;
                    for c in 0..3 { sum[c] += p[c] as u32 * p[3] as u32; }
                }
                if a > 420 { self.ui.fill(rect(r.x + x as f32 * P, r.y + y as f32 * P, P, P), sum.map(|v| (v / a) as u8), 1.0); }
            }
        }
    }

    fn clipboard(&mut self, v: &Clips) {
        let count = if v.total == 1 { "1 item".into() } else { format!("{} items", v.total) };
        self.head("Clipboard", &v.query, &count);
        if v.rows.is_empty() {
            return if v.query.is_empty() { self.nothing(168.0, "Nothing copied yet", "What you copy shows up here") }
                   else { self.nothing(168.0, "Nothing found", "Backspace to change the search") };
        }
        let (y0, pitch, w) = (98.0, 44.0, self.ui.width());
        let touch: Vec<Touch> = (0..v.rows.len()).map(|i| self.ui.press(rect(24.0, y0 + i as f32 * pitch, w - 52.0, pitch - 4.0), Hit::Clip(i))).collect();
        let sy = self.cursor(y0, pitch, v.selected);
        for (i, c) in v.rows.iter().enumerate() {
            let y = y0 + i as f32 * pitch;
            let on = (sy - y).abs() < pitch * 0.5;
            if touch[i].hover > 0.5 && !on { self.dither(rect(26.0, y, w - 56.0, pitch - 4.0), self.dim, 1); }
            let x = 56.0 + if touch[i].press > 0.5 { 4.0 } else { 0.0 };
            let ink = if on { self.bg } else { self.white };
            if let Some(px) = &c.image {
                self.blocks(px, 32, 32, rect(x, y + 4.0, 32.0, 32.0), 2.0);
            } else {
                for (k, len) in [20.0, 24.0, 14.0].into_iter().enumerate() { self.bar(x + 4.0, y + 12.0 + 6.0 * k as f32, len, P, if on { self.bg } else { self.lead }); }
            }
            let label = self.fit(&c.label, w - 160.0);
            self.text(&label, At::Left, x + 46.0, y + 20.0, 1.0, ink);
        }
        self.pager(v.offset, v.rows.len(), v.total, y0, pitch * v.rows.len() as f32 - 4.0);
    }

    fn wallpaper(&mut self, v: &Walls) {
        let w = self.ui.width();
        let count = if v.matches == v.total { format!("{} pictures", v.total) } else { format!("{} of {}", v.matches, v.total) };
        self.head("Wallpapers", &v.query, &count);
        if v.around.is_empty() { return self.nothing(230.0, "Nothing found", "Backspace to change the search"); }
        let (mid, cy) = (w * 0.5, 210.0);
        for k in [1usize, 5, 2, 4, 3] {
            let d = k as f32 - MIDDLE as f32;
            let (cw, ch) = [(288.0, 176.0), (160.0, 96.0), (112.0, 72.0)][d.abs() as usize];
            let cx = mid + d.signum() * [0.0, 236.0, 314.0][d.abs() as usize];
            let r = rect(g(cx - cw * 0.5), g(cy - ch * 0.5), cw, ch);
            let wall = &v.around[k];
            let t = self.ui.press(r.grow(4.0), Hit::Wallpaper(wall.index));
            let line = if k == MIDDLE { self.lead } else if t.hover > 0.5 { self.white } else { self.dim };
            self.chip(r.grow(6.0), self.bg);
            self.chip(r.grow(4.0), line);
            self.chip(r.grow(P), self.bg);
            let Some((px, iw, ih)) = wall.thumb(k == MIDDLE) else { self.ui.fill(r, self.deep, 1.0); continue };
            if k == MIDDLE {
                // A new choice comes into focus: from big blocks to the picture.
                self.ui.spring(5, wall.index as f32, TRACK, 0.5);
                match self.ui.once(5, wall.index as f32, 0.36) {
                    Some(t) => self.blocks(&px, iw, ih, r, [16.0, 8.0, 8.0, 4.0][(t * 4.0) as usize % 4]),
                    // The thumbs have round corners; cut inside them.
                    None => self.ui.image_in(&px, iw, ih, r.grow(6.0), 1.0, |x, y| (r.w * 0.5 - (x - r.cx()).abs()).min(r.h * 0.5 - (y - r.cy()).abs())),
                }
            } else {
                self.blocks(&px, iw, ih, r, 4.0);
                if t.hover < 0.5 { self.ui.fill(r, self.bg, 0.5); }
            }
        }
        let now = &v.around[MIDDLE];
        for (d, x) in [(-1, 24.0), (1, w - 24.0 - 56.0)] {
            let r = rect(x, 322.0, 56.0, 44.0);
            let t = self.ui.press(r, Hit::BrowseWalls(d));
            let b = self.button(r, t, self.deep, self.dim);
            self.arrow(b.cx() + if d > 0 { 4.0 } else { 0.0 }, b.cy(), d as f32, 2.0, self.white);
        }
        self.text(&now.theme, At::Centre, mid, 332.0, 1.0, self.white);
        let place = format!("{} / {}{}", v.place, v.matches, if v.applied == Some(now.index) { "  In use" } else { "" });
        self.text(&place, At::Centre, mid, 354.0, 1.0, self.soft);
    }

    fn themes(&mut self, v: &Themes) {
        let w = self.ui.width();
        let count = if v.matches == v.total { format!("{} themes", v.total) } else { format!("{} of {}", v.matches, v.total) };
        self.head("Themes", &v.query, &count);
        let mut x = w - 24.0;
        for (name, hit, lit) in [("Undo", Hit::ThemeUndo, false), ("Accent", Hit::ThemeAccent, false), ("Auto", Hit::ThemeAuto, v.auto), (&*format!("Style: {}", v.style), Hit::NextStyle, false)] {
            let kw = g(self.width(name, 1.0) + 20.0);
            x -= kw;
            let r = rect(x, 14.0, kw, 32.0);
            let t = self.ui.press(r, hit);
            let b = self.button(r, t, if lit { self.lead } else { self.deep }, if lit { self.white } else { self.dim });
            self.text(name, At::Centre, b.cx(), b.cy(), 1.0, if lit { self.bg } else { self.white });
            x -= 8.0;
        }
        if v.rows.is_empty() { return self.nothing(230.0, "Nothing found", "Backspace to change the search"); }
        let a = &v.rows[0];
        let r = rect(24.0, 100.0, w - 48.0, 120.0);
        let t = self.ui.press(r, Hit::Theme(a.index));
        let b = self.button(r, t, self.deep, self.lead);
        let pic = rect(b.right() - 172.0, b.y + 10.0, 160.0, 96.0);
        let mut room = b.w - 32.0;
        if let Some((px, iw, ih)) = a.cover.as_ref().and_then(|c| c.thumb(false)) { self.blocks(&px, iw, ih, pic, 4.0); room -= 172.0; }
        let name = self.fit(&a.name, room);
        self.text(&name, At::Left, b.x + 16.0, b.y + 24.0, 1.0, self.white);
        self.text(&match a.wallpapers { 1 => "1 wallpaper".into(), n => format!("{n} wallpapers") }, At::Left, b.x + 16.0, b.y + 46.0, 1.0, self.soft);
        for (i, c) in a.colours.iter().enumerate() {
            // Colours stand up one after the other when a theme is chosen.
            let s = rect(b.x + 16.0 + i as f32 * 36.0, b.y + 66.0, 32.0, 32.0);
            self.chip(s, mix(*c, [0; 3], 0.4));
            self.chip(rect(s.x, s.y, s.w, s.h - 4.0), *c);
        }
        for (i, a) in v.rows.iter().enumerate().skip(1) {
            let r = rect(24.0, 230.0 + (i - 1) as f32 * 40.0, w - 48.0, 36.0);
            let t = self.ui.press(r, Hit::Theme(a.index));
            let on = t.hover > 0.5;
            if on { self.dither(r, self.dim, 1); self.arrow(r.x + 14.0, r.cy(), 1.0, 1.0, self.second); }
            let name = self.fit(&a.name, r.w - 220.0);
            self.text(&name, At::Left, r.x + 32.0, r.cy(), 1.0, if on { self.white } else { self.soft });
            for (i, c) in a.colours.iter().enumerate() { self.chip(rect(r.right() - 152.0 + i as f32 * 24.0, r.cy() - 8.0, 20.0, 16.0), *c); }
        }
    }

    fn power(&mut self, v: &Power) {
        for (i, a) in v.actions.iter().enumerate() {
            let r = rect(24.0 + i as f32 * 96.0, 22.0, 84.0, 84.0);
            let t = self.ui.press(r, Hit::Session(i));
            let hot = t.hover > 0.5;
            let c = if i == 4 { self.lead } else { self.second };
            let (face, line) = if hot { (c, self.white) } else if i == 4 { (self.deep, self.lead) } else { (self.deep, self.dim) };
            let b = self.button(r, t, face, line);
            let ink = if hot { self.bg } else if i == 4 { self.lead } else { self.white };
            self.sprite(a.icon, b.cx() - 24.0, b.cy() - 22.0 - if hot { 4.0 } else { 0.0 }, 2.0, ink, if hot { self.white } else { self.dim });
            self.text(a.name, At::Centre, b.cx(), 122.0, 1.0, if hot { self.white } else { self.soft });
        }
        let cx = self.ui.width() * 0.5;
        self.text(&v.uptime, At::Centre, cx, 150.0, 1.0, self.soft);
    }
}

impl Style for Pixel {
    fn id(&self) -> &'static str { "pixel" }
    fn name(&self) -> &'static str { "Pixel" }

    fn skin(&self, wall: &ThemePalette) -> ThemePalette {
        let background = mix([5, 5, 12], wall.lead, 0.07);
        let foreground = mix([255; 3], wall.second, 0.08);
        ThemePalette {
            background, foreground, foreground_muted: mix(background, foreground, 0.62),
            lead: readable(wall.lead, background, 5.0), second: readable(wall.second, background, 6.0),
            border: wall.lead, ..wall.clone()
        }
    }

    fn size(&self, panel: Panel, rows: usize) -> (u32, u32) {
        match panel {
            Panel::ControlCenter => (500, 412),
            Panel::Music => (640, 176),
            Panel::Calendar => (520, 288),
            Panel::Launcher => (512, if rows == 0 { 232 } else { 108 + 40 * rows as u32 }),
            Panel::Clipboard => (560, if rows == 0 { 232 } else { 108 + 44 * rows as u32 }),
            Panel::Wallpaper => (820, 384),
            Panel::Themes => (640, 404),
            Panel::Power => (516, 172),
        }
    }

    fn radius(&self, _: Panel) -> f32 { 16.0 }
    fn corners(&self) -> Corners { Corners::Steps(4.0) }
    fn frame(&self) -> Option<(f32, Rgb)> { Some((4.0, crate::design::palette().lead)) }
    fn moves(&self) -> Moves { Moves { damping: 0.12, grid: 4.0 } }

    fn parts(&self) -> &dyn Parts { self }

    fn draw(&self, ui: &mut Ui, view: &View) {
        let mut s = Screen::new(ui);
        match view {
            View::ControlCenter(v) => s.control_center(v),
            View::Music(v) => s.music(v),
            View::Calendar(v) => s.calendar(v),
            View::Launcher(v) => s.launcher(v),
            View::Clipboard(v) => s.clipboard(v),
            View::Wallpaper(v) => s.wallpaper(v),
            View::Themes(v) => s.themes(v),
            View::Power(v) => s.power(v),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_printable_character_has_a_letter() {
        for c in ' '..='~' { assert!(TEXT.binary_search_by_key(&c, |g| g.0).is_ok(), "no {c:?}"); }
        assert!(TEXT.windows(2).all(|p| p[0].0 < p[1].0));
        assert_eq!(letters("Übung").count(), 6);
    }
}

/// Fine print: one pixel per device pixel pair, whole at any scale.
fn fine(ui: &Ui) -> f32 { ui.s.round().max(1.0) / ui.s / P }

fn size(ui: &Ui, how: Say) -> f32 { if matches!(how, Say::Head | Say::Title) { 1.0 } else { fine(ui) } }

impl Parts for Pixel {
    fn bend(&self, h: f32) -> f32 { if h < 50.0 { 12.0 } else { 16.0 } }

    fn say(&self, ui: &mut Ui, how: Say, at: At, x: f32, cy: f32, max: f32, text: &str, c: Rgb) -> f32 {
        let k = size(ui, how);
        let mut s = Screen::new(ui);
        let text = s.fit(text, max / k);
        s.text(&text, at, x, cy, k, c)
    }
    fn wide(&self, ui: &Ui, how: Say, text: &str) -> f32 {
        let k = size(ui, how);
        letters(text).map(|l| (l.0 as f32 + 1.0) * P * k).sum::<f32>()
    }

    fn figures(&self, ui: &mut Ui, text: &str, cx: f32, cy: f32) {
        let mut s = Screen::new(ui);
        let c = s.white;
        s.text(text, At::Centre, cx, cy, 1.0, c);
    }

    fn mark(&self, ui: &mut Ui, sign: Sign, r: Rect, c: Rgb, plate: bool) {
        let Some(font) = sign.font else { return };
        let mut s = Screen::new(ui);
        let (mut px, mut ink) = (r.w * 0.9 / P, c);
        if plate {
            let (bg, white) = (s.bg, s.white);
            s.chip(r, white);
            s.chip(r.grow(-P), c);
            (px, ink) = (r.w * 0.62 / P, bg);
        }
        // The symbol as a game would have drawn it: few pixels, no greys.
        let (m, cov) = s.ui.glyph(font, sign.ch, px.round());
        let (x, y) = (g(r.cx() - m.width as f32 * P * 0.5), g(r.cy() - m.height as f32 * P * 0.5));
        for j in 0..m.height {
            for i in 0..m.width {
                if cov[j * m.width + i] > 100 { s.ui.fill(rect(x + i as f32 * P, y + j as f32 * P, P, P), ink, 1.0); }
            }
        }
    }

    fn art(&self, ui: &mut Ui, rgba: &[u8], n: u32, r: Rect) {
        let mut s = Screen::new(ui);
        let r = rect(g(r.x), g(r.y), g(r.w), g(r.h));
        if r.w >= 30.0 {
            let c = s.lead;
            s.chip(r, c);
            s.blocks(rgba, n, n, r.grow(-P), P);
        } else { s.blocks(rgba, n, n, r, P); }
    }

    fn meter(&self, ui: &mut Ui, r: Rect, level: f32, c: Rgb) {
        let mut s = Screen::new(ui);
        let r = rect(g(r.x), g(r.y), g(r.w), g(r.h));
        let (dim, bg, white) = (s.dim, s.bg, s.white);
        s.chip(r, dim);
        s.chip(r.grow(-P), bg);
        let n = ((r.w - 6.0) / 8.0).floor().max(1.0);
        let x0 = g(r.x + (r.w - n * 8.0 + P) * 0.5);
        for i in 0..n as i32 {
            let part = (level * n - i as f32).clamp(0.0, 1.0);
            let cell = rect(x0 + i as f32 * 8.0, r.y + 4.0, 6.0, r.h - 8.0);
            s.dither(cell, dim, 1);
            let h = g(cell.h * part);
            if h > 0.0 {
                s.bar(cell.x, cell.bottom() - h, cell.w, h, c);
                s.bar(cell.x, cell.bottom() - h, cell.w, P, white);
            }
        }
    }

    fn beat(&self, ui: &mut Ui, r: Rect, t: f32) {
        let mut s = Screen::new(ui);
        let n = ((r.w + P) / 6.0).floor() as i32;
        // Eight steps a second, as if somebody counted.
        let t = (t * 8.0).floor() / 8.0;
        for i in 0..n {
            let k = i as f32;
            let h = (r.h * (0.25 + 0.75 * ((t * (5.0 + k) + k * 2.1).sin() * 0.5 + 0.5)) / P).round() * P;
            let (x, c) = (r.x + k * 6.0, if i % 2 == 0 { s.lead } else { s.second });
            s.bar(x, r.bottom() - h, 4.0, h, c);
            let white = s.white;
            s.bar(x, r.bottom() - h, 4.0, P, white);
        }
    }

    fn wave(&self, ui: &mut Ui, r: Rect, bars: &[f32; BARS]) {
        let mut s = Screen::new(ui);
        let n = ((r.w / 6.0) as usize).min(BARS);
        let x0 = g(r.cx() - n as f32 * 3.0 + 1.0);
        for i in 0..n {
            // The loudest of the levels this column stands for.
            let (a, b) = (i * BARS / n, ((i + 1) * BARS / n).max(i * BARS / n + 1));
            let k = bars[a..b].iter().fold(0.0f32, |m, v| m.max(*v));
            let half = (r.h * 0.5 * k / P).round().max(0.5) * P;
            let c = if k > 0.6 { s.second } else { s.lead };
            let (x, cy, white) = (x0 + i as f32 * 6.0, g(r.cy()), s.white);
            s.bar(x, cy - half, 4.0, 2.0 * half, c);
            if half > 3.0 { s.bar(x, cy - half, 4.0, P, white); }
        }
    }

    fn spin(&self, ui: &mut Ui, cx: f32, cy: f32, r: f32, t: f32) {
        let mut s = Screen::new(ui);
        let lit = (t * 12.0) as i32;
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::FRAC_PI_4;
            let age = (lit - i).rem_euclid(8);
            let c = match age { 0 => s.white, 1 | 2 => s.lead, _ => s.dim };
            s.bar(cx + r * a.cos() - P, cy + r * a.sin() - P, 4.0, 4.0, c);
        }
    }

    fn key(&self, ui: &mut Ui, r: Rect, t: Touch, lit: Option<Rgb>) -> (Rect, Rgb) {
        let mut s = Screen::new(ui);
        let r = rect(g(r.x), g(r.y), g(r.w), g(r.h));
        let (face, line, ink) = match lit { Some(c) => (c, s.white, s.bg), None => (s.deep, s.dim, s.white) };
        (s.button(r, t, face, line), ink)
    }

    fn stroke(&self, ui: &mut Ui, points: &[(f32, f32)], width: f32, c: Rgb, k: f32) {
        let steps: Vec<_> = points.windows(2).flat_map(|p| {
            let n = ((p[1].0 - p[0].0).abs().max((p[1].1 - p[0].1).abs()) / P).round().max(1.0);
            (0..=n as i32).map(move |i| (p[0].0 + (p[1].0 - p[0].0) * i as f32 / n, p[0].1 + (p[1].1 - p[0].1) * i as f32 / n))
        }).collect();
        for p in &steps[..(steps.len() as f32 * k.clamp(0.0, 1.0)).round() as usize] {
            ui.fill(rect(g(p.0 - P * 0.5), g(p.1 - P * 0.5), P, if width > 2.0 { 2.0 * P } else { P }), c, 1.0);
        }
    }
}
