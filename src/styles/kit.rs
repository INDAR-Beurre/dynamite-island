//! What a style draws with. All coordinates are panel-local logical px.

use fontdue::Font;

use super::{Hit, Slide, Track};
use crate::design;
use crate::motion;
use crate::theme_engine::ThemePalette;

pub type Rgb = [u8; 3];
/// The two signature colours are far apart in hue but both strong on dark.
pub use crate::design::mix;
pub use crate::motion::{Feel, GLIDE, POP, SLOSH, TRACK};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect { Rect { x, y, w, h } }

impl Rect {
    pub fn cx(&self) -> f32 { self.x + self.w * 0.5 }
    pub fn cy(&self) -> f32 { self.y + self.h * 0.5 }
    pub fn right(&self) -> f32 { self.x + self.w }
    pub fn bottom(&self) -> f32 { self.y + self.h }
    pub fn grow(&self, d: f32) -> Self { rect(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d) }
    pub fn shift(&self, dx: f32, dy: f32) -> Self { rect(self.x + dx, self.y + dy, self.w, self.h) }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

/// How a control is being touched right now, both 0..1 and springy: `press`
/// swings a little below 0 when let go.
#[derive(Clone, Copy, Debug, Default)]
pub struct Touch { pub hover: f32, pub press: f32 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At { Left, Centre, Right }

/// A way to set text. `track` is letter spacing as a fraction of the size.
#[derive(Clone, Copy)]
pub struct Type<'f> { pub font: &'f Font, pub px: f32, pub track: f32, pub colour: Rgb }

/// Perceived brightness, 0..255.
pub fn luma(c: Rgb) -> f32 { 0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32 }

/// WCAG contrast ratio, 1..21. Text needs 4.5, large text and controls 3.
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let lum = |c: Rgb| {
        let f = |v: u8| { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
        0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
    };
    let (a, b) = (lum(a), lum(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `c` moved towards black or white until it has `ratio` against `on`.
pub fn readable(c: Rgb, on: Rgb, ratio: f32) -> Rgb {
    let to = if contrast([255; 3], on) > contrast([0; 3], on) { [255; 3] } else { [0; 3] };
    (0..=20).map(|i| mix(c, to, i as f32 / 20.0)).find(|c| contrast(*c, on) >= ratio).unwrap_or(to)
}

/// Length of (x, y). `f32::hypot` is a library call that also minds overflow;
/// here it would run once per pixel.
#[inline(always)]
pub fn dist(x: f32, y: f32) -> f32 { (x * x + y * y).sqrt() }

/// First row, and from where to where each row is covered.
type Whole = (i32, Vec<(i32, i32)>);

pub struct Ui<'a> {
    /// Premultiplied BGRA, `w * h * 4` bytes, in device px.
    pub canvas: &'a mut [u8],
    pub w: u32,
    pub h: u32,
    /// Device px per logical px.
    pub s: f32,
    /// This style's skin, possibly on its way from one wallpaper to the next.
    pub pal: ThemePalette,
    /// Inter, medium and regular.
    pub medium: &'a Font,
    pub regular: &'a Font,
    pub(super) icons: Option<&'a Font>,
    pub(super) areas: Vec<(Rect, Hit)>,
}

impl<'a> Ui<'a> {
    pub(super) fn new(canvas: &'a mut [u8], w: u32, h: u32, s: f32, pal: ThemePalette, font: &'a Font, icons: Option<&'a Font>) -> Self {
        Self { canvas, w, h, s, pal, medium: font, regular: design::ui_regular(), icons, areas: Vec::new() }
    }

    pub fn width(&self) -> f32 { self.w as f32 / self.s }
    pub fn height(&self) -> f32 { self.h as f32 / self.s }

    // ----- pressing and moving

    /// `r` does `hit` when pressed. Call it before drawing the control, and
    /// let the control answer to the returned touch.
    pub fn press(&mut self, r: Rect, hit: Hit) -> Touch {
        let key = motion::STYLE_TOUCH + self.areas.len() as u32;
        self.areas.push((r, hit));
        let at = [r.x, r.y, r.w, r.h];
        let hover = motion::hover(key, at);
        Touch { hover, press: motion::pressed(key, at) }
    }

    /// A level that is set by pressing or dragging within `r`. Returns the
    /// level to draw, which follows the real one smoothly.
    pub fn slide(&mut self, r: Rect, which: u8, track: Track, level: f32) -> (f32, Touch) {
        let t = self.press(r, Hit::Slide(Slide { which, track }));
        (self.spring(1000 + which as u32, level.clamp(0.0, 1.0), TRACK, 0.001), t)
    }

    /// Current value of a spring heading for `target`. `key` is yours to
    /// choose, below 1000 and unique within a menu. `eps` is how close counts
    /// as arrived. Without movement (stills, animations off) it is `target`.
    pub fn spring(&self, key: u32, target: f32, feel: Feel, eps: f32) -> f32 {
        motion::to(motion::STYLE + key, target, feel, eps)
    }

    /// 0..1 for `secs` after spring `key` got the new target `target`, for
    /// something that happens once: a burst, a ripple, a flash.
    pub fn once(&self, key: u32, target: f32, secs: f32) -> Option<f32> {
        motion::once(motion::STYLE + key, target, secs)
    }

    /// Seconds, running while this is called every frame. It keeps the menu
    /// redrawing at 30 Hz, so use it only for something that shows real
    /// activity, like music playing. 0 in stills.
    pub fn clock(&self) -> f32 { motion::clock() }

    // ----- shapes

    /// One device pixel. A menu is opaque all over, so only colour is mixed.
    #[inline]
    pub fn blend(&mut self, x: i32, y: i32, c: Rgb, a: f32) {
        let k = (a * 256.0) as i32;
        if k <= 0 || x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 { return; }
        let i = (y as usize * self.w as usize + x as usize) * 4;
        let p = &mut self.canvas[i..i + 4];
        if k >= 256 { return p.copy_from_slice(&[c[2], c[1], c[0], 255]); }
        for j in 0..3 { p[j] = (p[j] as i32 + (((c[2 - j] as i32 - p[j] as i32) * k + 128) >> 8)) as u8; }
    }

    /// The same colour and coverage from `x0` to `x1` on device row `y`.
    fn run(&mut self, y: i32, x0: i32, x1: i32, c: Rgb, a: f32) {
        let k = (a * 256.0) as i32;
        let (x0, x1) = (x0.max(0), x1.min(self.w as i32));
        if k <= 0 || y < 0 || y >= self.h as i32 || x0 >= x1 { return; }
        let row = y as usize * self.w as usize;
        let line = &mut self.canvas[(row + x0 as usize) * 4..(row + x1 as usize) * 4];
        let c = [c[2], c[1], c[0], 255];
        if k >= 256 { for p in line.chunks_exact_mut(4) { p.copy_from_slice(&c); } return; }
        let (keep, add) = (256 - k as u32, c.map(|v| v as u32 * k as u32 + 128));
        for p in line.chunks_exact_mut(4) {
            for j in 0..4 { p[j] = ((p[j] as u32 * keep + add[j]) >> 8) as u8; }
        }
    }

    /// Row by row what `cover` says, except from `core.0` to `core.1`, where
    /// everything is covered.
    #[inline]
    fn row(&mut self, y: i32, x0: i32, x1: i32, core: (i32, i32), c: Rgb, a: f32, cover: impl Fn(f32) -> f32) {
        if x0 >= x1 { return; }
        let core = if core.0 < core.1 { (core.0.clamp(x0, x1), core.1.clamp(x0, x1)) } else { (x1, x1) };
        for x in (x0..core.0).chain(core.1..x1) {
            let k = cover(x as f32 + 0.5);
            if k > 0.0 { self.blend(x, y, c, k.min(1.0) * a); }
        }
        self.run(y, core.0, core.1, c, a);
    }

    /// Square cells of `size`, those that `on` says so, given the cell's
    /// column and row from the menu's corner.
    pub fn cells(&mut self, r: Rect, size: f32, c: Rgb, on: impl Fn(i32, i32) -> bool) {
        let d = size * self.s;
        let near = |v: f32| (v / size).round() as i32;
        let (x0, y0) = (near(r.x), near(r.y));
        let (x1, y1) = (x0 + near(r.w), y0 + near(r.h));
        let whole = (d - d.round()).abs() < 0.01;
        for y in y0..y1 {
            for x in x0..x1 {
                if !on(x, y) { continue; }
                if whole {
                    let d = d.round() as i32;
                    for j in y * d..(y + 1) * d { self.run(j, x * d, (x + 1) * d, c, 1.0); }
                } else { self.fill(rect(x as f32 * size, y as f32 * size, size, size), c, 1.0); }
            }
        }
    }

    /// Paint device pixels within the logical box `r`, where `cover` gives the
    /// coverage 0..1 at a logical position.
    pub fn shade(&mut self, r: Rect, c: Rgb, a: f32, cover: impl Fn(f32, f32) -> f32) {
        let s = self.s;
        let (x0, x1) = (((r.x * s).floor() as i32).max(0), ((r.right() * s).ceil() as i32).min(self.w as i32));
        let (y0, y1) = (((r.y * s).floor() as i32).max(0), ((r.bottom() * s).ceil() as i32).min(self.h as i32));
        for y in y0..y1 {
            for x in x0..x1 {
                let k = cover((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
                if k > 0.0 { self.blend(x, y, c, k.min(1.0) * a); }
            }
        }
    }

    /// Sharp-cornered rectangle, antialiased at fractional edges.
    pub fn fill(&mut self, r: Rect, c: Rgb, a: f32) {
        let s = self.s;
        let (l, t, rt, b) = (r.x * s, r.y * s, r.right() * s, r.bottom() * s);
        if a >= 1.0 && [l, t, rt, b].iter().all(|v| (v - v.round()).abs() < 0.01) {
            let (x0, x1) = ((l.round() as i32).clamp(0, self.w as i32) as usize, (rt.round() as i32).clamp(0, self.w as i32) as usize);
            let (y0, y1) = ((t.round() as i32).clamp(0, self.h as i32) as usize, (b.round() as i32).clamp(0, self.h as i32) as usize);
            for y in y0..y1 {
                if x1 <= x0 { break; }
                let row = &mut self.canvas[(y * self.w as usize + x0) * 4..(y * self.w as usize + x1) * 4];
                for px in row.chunks_exact_mut(4) { px.copy_from_slice(&[c[2], c[1], c[0], 255]); }
            }
            return;
        }
        for y in (t.floor() as i32).max(0)..(b.ceil() as i32).min(self.h as i32) {
            let ky = ((y + 1) as f32).min(b) - (y as f32).max(t);
            let (x0, x1) = ((l.floor() as i32).max(0), (rt.ceil() as i32).min(self.w as i32));
            let core = (l.ceil() as i32, rt.floor() as i32);
            self.row(y, x0, x1, core, c, ky.min(1.0) * a, |x| (x + 0.5).min(rt) - (x - 0.5).max(l));
        }
    }

    pub fn round(&mut self, r: Rect, radius: f32, c: Rgb, a: f32) { self.round_part(r, radius, c, a, f32::MIN, f32::MAX); }

    /// Only the rows of `round` between `from` and `to`, for what will
    /// not be covered by the next thing drawn.
    pub fn round_part(&mut self, r: Rect, radius: f32, c: Rgb, a: f32, from: f32, to: f32) {
        if a <= 0.0 || r.w <= 0.0 || r.h <= 0.0 { return; }
        let s = self.s;
        let (x, y, w, h) = (r.x * s, r.y * s, r.w * s, r.h * s);
        let q = (radius * s).min(w * 0.5).min(h * 0.5).max(0.0);
        let (x0, x1) = (((x - 1.0).floor() as i32).max(0), ((x + w + 1.0).ceil() as i32).min(self.w as i32));
        if x0 >= x1 { return; }
        let (from, to) = ((y - 1.0).max(from * s), (y + h + 1.0).min(to * s));
        for py in (from.floor() as i32).max(0)..(to.ceil() as i32).min(self.h as i32) {
            let v = (py as f32 + 0.5 - y - h * 0.5).abs() - h * 0.5 + q;
            let sd = |px: f32| {
                let u = (px - x - w * 0.5).abs() - w * 0.5 + q;
                dist(u.max(0.0), v.max(0.0)) + u.max(v).min(0.0) - q
            };
            // Between the corners a row is flat, but its first and last can
            // be covered in part.
            let inset = if v <= 0.0 { 0.0 } else { q } + 0.5;
            let core = ((x + inset).ceil() as i32, (x + w - inset).floor() as i32);
            let flat = (0.5 - v + q).clamp(0.0, 1.0);
            if flat < 1.0 && core.0 < core.1 {
                let (l, m) = (core.0.clamp(x0, x1), core.1.clamp(x0, x1));
                self.run(py, l, m, c, flat * a);
                for px in (x0..l).chain(m..x1) { self.blend(px, py, c, (0.5 - sd(px as f32 + 0.5)).clamp(0.0, 1.0) * a); }
            } else {
                self.row(py, x0, x1, core, c, a, |px| 0.5 - sd(px));
            }
        }
    }

    /// Line along the inside of a rounded rectangle.
    pub fn round_line(&mut self, r: Rect, radius: f32, width: f32, c: Rgb, a: f32) {
        let s = self.s;
        design::stroke_rr(self.canvas, self.w, self.h, r.x * s, r.y * s, r.w * s, r.h * s, radius * s, width * s, c, a);
    }

    pub fn disc(&mut self, cx: f32, cy: f32, r: f32, c: Rgb, a: f32) {
        let s = self.s;
        let (cx, cy, r) = (cx * s, cy * s, r * s);
        if r <= 0.0 { return; }
        for y in ((cy - r - 1.0).floor() as i32).max(0)..((cy + r + 1.0).ceil() as i32).min(self.h as i32) {
            let dy = y as f32 + 0.5 - cy;
            let half = |r: f32| (r * r - dy * dy).max(0.0).sqrt();
            let (o, i) = (half(r + 0.5), if r > 0.5 { half(r - 0.5) } else { 0.0 });
            let core = ((cx - i).ceil() as i32, (cx + i).floor() as i32);
            self.row(y, ((cx - o).floor() as i32).max(0), ((cx + o).ceil() as i32).min(self.w as i32), if i > 0.0 { core } else { (0, 0) },
                     c, a, |x| r - dist(x - cx, dy) + 0.5);
        }
    }

    /// A shape of your own as a bitmap: `cover` gives the coverage at device
    /// px from the middle, up to `half` away. Stamp it as often as needed.
    pub fn stamp(half: f32, cover: impl Fn(f32, f32) -> f32) -> (i32, Vec<u8>) {
        let n = half.ceil() as i32;
        let mut out = Vec::with_capacity((4 * n * n) as usize);
        for y in -n..n { for x in -n..n { out.push((cover(x as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8); } }
        (n, out)
    }

    pub fn press_stamp(&mut self, stamp: &(i32, Vec<u8>), cx: f32, cy: f32, c: Rgb) {
        let n = stamp.0;
        let (x0, y0) = ((cx * self.s).round() as i32 - n, (cy * self.s).round() as i32 - n);
        for (y, row) in stamp.1.chunks_exact(2 * n as usize).enumerate() {
            let y = y0 + y as i32;
            let full = |k: &u8| *k == 255;
            let (a, b) = (row.iter().position(full), row.iter().rposition(full));
            // Whole from the first full pixel to the last: true of anything round.
            let core = match (a, b) { (Some(a), Some(b)) if row[a..=b].iter().all(full) => (a, b + 1), _ => (row.len(), row.len()) };
            for x in (0..core.0).chain(core.1..row.len()) { self.blend(x0 + x as i32, y, c, row[x] as f32 * (1.001 / 255.0)); }
            self.run(y, x0 + core.0 as i32, x0 + core.1 as i32, c, 1.0);
        }
    }

    /// A round glow in the box `r` with corners of `radius`, strongest at
    /// `(lx, ly)` and gone `reach` away.
    #[allow(clippy::too_many_arguments)]
    pub fn glow(&mut self, r: Rect, radius: f32, lx: f32, ly: f32, reach: f32, c: Rgb, a: f32) {
        let s = self.s;
        let (l, t, rt, b, q) = (r.x * s, r.y * s, r.right() * s, r.bottom() * s, radius * s);
        let (lx, ly, m) = (lx * s, ly * s, reach * s);
        for y in (t.max(ly - m).floor() as i32).max(0)..(b.min(ly + m).ceil() as i32).min(self.h as i32) {
            let py = y as f32 + 0.5;
            let dy = py - ly;
            let half = (m * m - dy * dy).max(0.0).sqrt();
            let v = (t + q - py).max(py - b + q);
            for x in (l.max(lx - half).floor() as i32).max(0)..(rt.min(lx + half).ceil() as i32).min(self.w as i32) {
                let px = x as f32 + 0.5;
                let g = 1.0 - ((px - lx) * (px - lx) + dy * dy).sqrt() / m;
                if g <= 0.0 { continue; }
                let u = (l + q - px).max(px - rt + q);
                let keep = if u > 0.0 && v > 0.0 { q - dist(u, v) + 0.5 } else { q - u.max(v) + 0.5 };
                if keep > 0.0 { self.blend(x, y, c, g * g * keep.min(1.0) * a); }
            }
        }
    }

    /// Ring segment with its middle at radius `r`. Angles in radians, 0 to the
    /// right, clockwise. `round` ends stick out by half the width.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, width: f32, from: f32, sweep: f32, round: bool, c: Rgb, a: f32) {
        use std::f32::consts::TAU;
        let (from, sweep) = if sweep < 0.0 { (from + sweep, -sweep) } else { (from, sweep) };
        if sweep <= 0.0 && !round { return; }
        let (s, half, m) = (self.s, width * 0.5, r + width * 0.5 + 1.0);
        let end = |t: f32| (cx + r * t.cos(), cy + r * t.sin());
        let (e0, e1) = (end(from), end(from + sweep));
        let hole = (r - half) * s - 1.0;
        let cover = move |x: f32, y: f32| {
            let (dx, dy) = (x - cx, y - cy);
            let d = dist(dx, dy);
            let band = (half - (d - r).abs()) * s + 0.5;
            if band <= 0.0 { return 0.0; }
            if sweep >= TAU { return band; }
            let t = (dy.atan2(dx) - from).rem_euclid(TAU);
            if t <= sweep {
                if round { return band; }
                return band.min(1.0) * (t.min(sweep - t) * d * s + 0.5).min(1.0);
            }
            if !round { return 0.0; }
            (half - dist(x - e0.0, y - e0.1).min(dist(x - e1.0, y - e1.1))) * s + 0.5
        };
        for y in (((cy - m) * s).floor() as i32).max(0)..(((cy + m) * s).ceil() as i32).min(self.h as i32) {
            // Nothing is drawn outside the ring, nor in its middle.
            let dy = y as f32 + 0.5 - cy * s;
            let half = |r: f32| if r > dy.abs() { (r * r - dy * dy).sqrt() } else { 0.0 };
            let (o, i) = (half(m * s), half(hole));
            let (x0, x1) = (((cx * s - o).floor() as i32).max(0), ((cx * s + o).ceil() as i32).min(self.w as i32));
            if x0 >= x1 { continue; }
            let (h0, h1) = if i > 1.0 { (((cx * s - i).ceil() as i32).clamp(x0, x1), ((cx * s + i).floor() as i32).clamp(x0, x1)) } else { (x1, x1) };
            for x in (x0..h0).chain(h1..x1) {
                let k = cover((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
                if k > 0.0 { self.blend(x, y, c, k.min(1.0) * a); }
            }
        }
    }

    /// Straight line with round ends.
    #[allow(clippy::too_many_arguments)]
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: Rgb, a: f32) {
        let (s, half) = (self.s, width * 0.5);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len = (dx * dx + dy * dy).max(1e-6);
        let m = half + 1.0;
        self.shade(rect(x0.min(x1) - m, y0.min(y1) - m, dx.abs() + 2.0 * m, dy.abs() + 2.0 * m), c, a, move |x, y| {
            let t = (((x - x0) * dx + (y - y0) * dy) / len).clamp(0.0, 1.0);
            (half - dist(x - x0 - t * dx, y - y0 - t * dy)) * s + 0.5
        });
    }

    /// Any polygon, antialiased, even-odd rule.
    pub fn poly(&mut self, points: &[(f32, f32)], c: Rgb, a: f32) { self.poly_around(points, c, a, None); }

    /// Polygons on top of each other, the lowest first. What lies wholly
    /// under an opaque one above it is not drawn at all.
    pub fn stack(&mut self, layers: &[(Vec<(f32, f32)>, Rgb, f32)]) {
        let mut above: Option<Whole> = None;
        let mut holes = Vec::with_capacity(layers.len());
        for (points, _, a) in layers.iter().rev() {
            holes.push(above.clone());
            if *a >= 1.0 { above = Some(self.whole(points)); }
        }
        for ((points, c, a), hole) in layers.iter().zip(holes.iter().rev()) { self.poly_around(points, *c, *a, hole.as_ref()); }
    }

    /// The columns that `points` covers fully, row by row.
    fn whole(&mut self, points: &[(f32, f32)]) -> Whole {
        let mut out: Whole = (0, Vec::new());
        self.scan(points, |_, y, _, _, core, _, _| {
            if out.1.is_empty() { out.0 = y; }
            // Rows come in order; one that is missing has nothing.
            out.1.resize((y - out.0) as usize, (0, 0));
            out.1.push((core.0 as i32, core.1 as i32));
        });
        out
    }

    fn poly_around(&mut self, points: &[(f32, f32)], c: Rgb, a: f32, hole: Option<&Whole>) {
        self.scan(points, |ui, y, lo, hi, core, step, part| {
            let mut full = 0.0;
            for x in lo..core.0 {
                full += step[x];
                let k: f32 = full + part[x];
                if k > 0.002 { ui.blend(x as i32, y, c, if k > 0.998 { a } else { k * a }); }
            }
            let (l, r) = (core.0 as i32, core.1 as i32);
            match hole.and_then(|h| h.1.get((y - h.0) as usize)) {
                Some(h) if h.0 < h.1 => { ui.run(y, l, r.min(h.0), c, a); ui.run(y, l.max(h.1), r, c, a); }
                _ => ui.run(y, l, r, c, a),
            }
            full = 1.0;
            for x in core.1..hi {
                full += step[x];
                let k: f32 = full + part[x];
                if k > 0.002 { ui.blend(x as i32, y, c, if k > 0.998 { a } else { k * a }); }
            }
        });
    }

    /// Goes through the rows of a polygon: `to(self, y, first, last, whole
    /// part, steps in full cover, cover in part)`.
    fn scan(&mut self, points: &[(f32, f32)], mut to: impl FnMut(&mut Self, i32, usize, usize, (usize, usize), &[f32], &[f32])) {
        const SUB: i32 = 5;
        const PART: f32 = 1.0 / SUB as f32;
        if points.len() < 3 { return; }
        let s = self.s;
        let (mut t, mut b) = (f32::MAX, f32::MIN);
        for p in points { t = t.min(p.1 * s); b = b.max(p.1 * s); }
        let w = self.w as usize;
        // Per pixel: what covers it in part, and where full cover begins and ends.
        let mut part = vec![0f32; w + 1];
        let mut step = vec![0f32; w + 1];
        let mut xs: Vec<f32> = Vec::with_capacity(8);
        // Edges as (top, bottom, x at the top, x per row).
        let edges: Vec<[f32; 4]> = (0..points.len()).filter_map(|i| {
            let (p, q) = (points[i], points[(i + 1) % points.len()]);
            let (p, q) = if p.1 <= q.1 { (p, q) } else { (q, p) };
            (p.1 < q.1).then(|| [p.1 * s, q.1 * s, p.0 * s, (q.0 - p.0) / (q.1 - p.1)])
        }).collect();
        let mut near: Vec<[f32; 4]> = Vec::with_capacity(8);
        for y in (t.floor() as i32).max(0)..(b.ceil() as i32).min(self.h as i32) {
            near.clear();
            near.extend(edges.iter().filter(|e| e[0] <= (y + 1) as f32 && e[1] > y as f32));
            let (mut lo, mut hi) = (w, 0usize);
            // Covered in all parts of the row, if it is one piece.
            let (mut c0, mut c1, mut whole) = (0usize, w, true);
            for k in 0..SUB {
                let yy = y as f32 + (k as f32 + 0.5) * PART;
                xs.clear();
                xs.extend(near.iter().filter(|e| e[0] <= yy && e[1] > yy).map(|e| e[2] + (yy - e[0]) * e[3]));
                xs.sort_unstable_by(f32::total_cmp);
                whole &= xs.len() == 2;
                for e in xs.chunks_exact(2) {
                    let (l, r) = (e[0].clamp(0.0, w as f32), e[1].clamp(0.0, w as f32));
                    let (i0, i1) = (l.ceil() as usize, r as usize);
                    (c0, c1) = (c0.max(i0), c1.min(i1));
                    if r <= l { continue; }
                    lo = lo.min(l as usize);
                    hi = hi.max((r.ceil() as usize).min(w));
                    if i0 > i1 { part[i1] += (r - l) * PART; continue; }
                    step[i0] += PART;
                    step[i1] -= PART;
                    if l < i0 as f32 { part[i0 - 1] += (i0 as f32 - l) * PART; }
                    part[i1] += (r - i1 as f32) * PART;
                }
            }
            if lo >= hi { continue; }
            let core = if whole && c0 < c1 { (c0, c1) } else { (hi, hi) };
            to(self, y, lo, hi, core, &step, &part);
            part[lo..=hi].fill(0.0);
            step[lo..=hi].fill(0.0);
        }
    }

    // ----- text and pictures

    fn style(&self, t: Type) -> design::Style { design::Style { px: t.px * self.s, color: t.colour, track: t.track } }

    /// One line of text, centred vertically on `cy`. Returns its width.
    pub fn text(&mut self, t: Type, at: At, x: f32, cy: f32, text: &str) -> f32 {
        let (st, s) = (self.style(t), self.s);
        let (c, w, h) = (&mut *self.canvas, self.w, self.h);
        let wide = match at {
            At::Left => design::text_mid(c, w, h, t.font, text, x * s, cy * s, st),
            At::Centre => design::text_mid_c(c, w, h, t.font, text, x * s, cy * s, st),
            At::Right => design::text_mid_r(c, w, h, t.font, text, x * s, cy * s, st),
        };
        wide / s
    }

    pub fn text_width(&self, t: Type, text: &str) -> f32 { design::width(t.font, text, self.style(t)) / self.s }

    /// `text`, shortened with an ellipsis to fit `max` logical px.
    pub fn fit(&self, t: Type, text: &str, max: f32) -> String { design::ellipsize(t.font, text, max * self.s, self.style(t)) }

    /// Coverage bitmap of one glyph at a device size, for drawing letters in
    /// your own way. Cached; use few different sizes.
    pub fn glyph(&self, font: &Font, ch: char, device_px: f32) -> (fontdue::Metrics, std::sync::Arc<[u8]>) {
        crate::lock_timer::rasterize_cached(font, ch, device_px)
    }

    /// Straight-alpha RGBA picture, scaled to cover `r`, corners rounded.
    pub fn image(&mut self, rgba: &[u8], iw: u32, ih: u32, r: Rect, radius: f32, a: f32) {
        let k = self.s;
        // Without the corners and the edges, nothing has to be cut.
        let core = |y: i32| {
            let y = (y as f32 + 0.5) / k;
            let edge = (y - r.y).min(r.bottom() - y);
            if edge * k < 1.0 { return (0, 0); }
            let q = if edge < radius { radius } else { 0.0 };
            (((r.x + q) * k + 0.5).ceil() as i32, ((r.right() - q) * k - 0.5).floor() as i32)
        };
        self.picture(rgba, iw, ih, r, a, core, |x, y| {
            let (dx, dy) = ((x - r.cx()).abs() - r.w * 0.5 + radius, (y - r.cy()).abs() - r.h * 0.5 + radius);
            radius - dist(dx.max(0.0), dy.max(0.0)) - dx.max(dy).min(0.0)
        });
    }

    /// Picture scaled to cover `r` and kept where `inside` (logical px within
    /// the outline, negative outside) allows.
    pub fn image_in(&mut self, rgba: &[u8], iw: u32, ih: u32, r: Rect, a: f32, inside: impl Fn(f32, f32) -> f32) {
        self.picture(rgba, iw, ih, r, a, |_| (0, 0), inside);
    }

    /// `core`: from where to where a device row is inside for certain.
    #[allow(clippy::too_many_arguments)]
    fn picture(&mut self, rgba: &[u8], iw: u32, ih: u32, r: Rect, a: f32, core: impl Fn(i32) -> (i32, i32), inside: impl Fn(f32, f32) -> f32) {
        if rgba.len() < iw as usize * ih as usize * 4 || iw == 0 || ih == 0 { return; }
        let s = self.s;
        // Source px per device px.
        let k = (iw as f32 / (r.w * s)).min(ih as f32 / (r.h * s));
        let taps = (k.ceil() as i32).clamp(1, 4);
        // Where each tap falls in the source: two neighbours and how much
        // of the second, in 64ths.
        let table = |from: i32, to: i32, mid: f32, size: u32| -> Vec<(usize, usize, u32)> {
            (from..to).flat_map(|p| (0..taps).map(move |t| {
                let at = size as f32 * 0.5 + (p as f32 + 0.5 - mid + (t as f32 + 0.5) / taps as f32 - 0.5) * k - 0.5;
                let i = at.floor();
                let keep = |i: i32| i.clamp(0, size as i32 - 1) as usize;
                (keep(i as i32), keep(i as i32 + 1), ((at - i) * 64.0) as u32)
            })).collect()
        };
        let (x0, x1) = (((r.x * s).floor() as i32).max(0), ((r.right() * s).ceil() as i32).min(self.w as i32));
        let (y0, y1) = (((r.y * s).floor() as i32).max(0), ((r.bottom() * s).ceil() as i32).min(self.h as i32));
        if x0 >= x1 || y0 >= y1 { return; }
        let (cols, rows) = (table(x0, x1, r.cx() * s, iw), table(y0, y1, r.cy() * s, ih));
        let n = taps as usize;
        let row = iw as usize * 4;
        for (y, tv) in (y0..y1).zip(rows.chunks_exact(n)) {
            let core = core(y);
            for (x, tu) in (x0..x1).zip(cols.chunks_exact(n)) {
                let keep = if x >= core.0 && x < core.1 { 1.0 } else { (inside((x as f32 + 0.5) / s, (y as f32 + 0.5) / s) * s + 0.5).clamp(0.0, 1.0) };
                if keep <= 0.0 { continue; }
                if n == 1 {
                    let (&(v0, v1, fv), &(u0, u1, fu)) = (&tv[0], &tu[0]);
                    let at = |v: usize, u: usize| -> [u8; 4] { let i = v * row + u * 4; rgba[i..i + 4].try_into().unwrap() };
                    let (p, q, l, m) = (at(v0, u0), at(v0, u1), at(v1, u0), at(v1, u1));
                    if p[3] & q[3] & l[3] & m[3] == 255 {
                        let c = std::array::from_fn(|c| {
                            let (t, b) = (p[c] as u32 * (64 - fu) + q[c] as u32 * fu, l[c] as u32 * (64 - fu) + m[c] as u32 * fu);
                            ((t * (64 - fv) + b * fv + 2048) >> 12) as u8
                        });
                        self.blend(x, y, c, keep * a);
                        continue;
                    }
                }
                let (mut sum, mut alpha) = ([0u32; 3], 0u32);
                for &(v0, v1, fv) in tv {
                    for &(u0, u1, fu) in tu {
                        for (v, u, q) in [(v0, u0, (64 - fu) * (64 - fv)), (v0, u1, fu * (64 - fv)), (v1, u0, (64 - fu) * fv), (v1, u1, fu * fv)] {
                            let p = &rgba[v * row + u * 4..][..4];
                            let q = if p[3] == 255 { q } else { q * p[3] as u32 / 255 };
                            alpha += q;
                            for c in 0..3 { sum[c] += p[c] as u32 * q; }
                        }
                    }
                }
                if alpha == 0 { continue; }
                let c = sum.map(|v| ((v + alpha / 2) / alpha) as u8);
                self.blend(x, y, c, alpha as f32 / (4096 * taps * taps) as f32 * keep * a);
            }
        }
    }

    /// One symbol of an icon font, its ink centred.
    pub fn symbol(&mut self, font: &Font, ch: char, cx: f32, cy: f32, px: f32, c: Rgb) {
        let s = self.s;
        let (m, cov) = crate::lock_timer::rasterize_cached(font, ch, (px * s).round());
        let (x0, y0) = ((cx * s - m.width as f32 * 0.5).round() as i32, (cy * s - m.height as f32 * 0.5).round() as i32);
        for gy in 0..m.height {
            for gx in 0..m.width {
                self.blend(x0 + gx as i32, y0 + gy as i32, c, cov[gy * m.width + gx] as f32 / 255.0);
            }
        }
    }

    /// One of the island's icons, about `px` wide, centred. Names: wifi,
    /// coffee, bluetooth, nightlight, sun, volume, headphones, bell, sleep,
    /// logout, lock, restart, power, previous, play, pause, next. Draw your
    /// own when the style calls for it.
    pub fn icon(&mut self, name: &str, cx: f32, cy: f32, px: f32, c: Rgb) {
        let (s, x, y) = (self.s, cx, cy);
        match name {
            "coffee" => return crate::controlcenter_panel::draw_coffee(self.canvas, self.w, self.h, cx * s, cy * s, s * px / 26.0, (c[0], c[1], c[2])),
            "play" => { let r = px * 0.5; return self.poly(&[(x - r * 0.62, y - r * 0.86), (x + r * 0.88, y), (x - r * 0.62, y + r * 0.86)], c, 1.0); }
            "pause" => {
                let (bw, bh) = (px * 0.26, px * 0.82);
                for k in [-1.0, 1.0] { self.round(rect(x + k * px * 0.22 - bw * 0.5, y - bh * 0.5, bw, bh), bw * 0.3, c, 1.0); }
                return;
            }
            "previous" | "next" => {
                let d = if name == "next" { 1.0 } else { -1.0 };
                let r = px * 0.42;
                self.poly(&[(x - d * r * 0.9, y - r * 0.85), (x + d * r * 0.55, y), (x - d * r * 0.9, y + r * 0.85)], c, 1.0);
                return self.round(rect(x + d * r * 0.75 - px * 0.06, y - r * 0.85, px * 0.12, r * 1.7), px * 0.03, c, 1.0);
            }
            _ => {}
        }
        let ch = match name {
            "wifi" => '\u{E63E}',
            "bluetooth" => '\u{E1A7}',
            "nightlight" => '\u{F03D}',
            "sun" => '\u{E3AB}',
            "volume" => '\u{E050}',
            "headphones" => '\u{E310}',
            "bell" => '\u{E7F5}',
            "sleep" => '\u{E51C}',
            "logout" => '\u{E9BA}',
            "lock" => '\u{E88D}',
            "restart" => '\u{E5D5}',
            "power" => '\u{E8AC}',
            _ => return debug_assert!(false, "no icon {name}"),
        };
        let Some(font) = self.icons else { return };
        self.symbol(font, ch, x, y, px, c);
    }
}
