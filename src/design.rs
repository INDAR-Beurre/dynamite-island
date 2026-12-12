//! design.rs — Dynamite Island's Obsidian Precision Glass visual language.
//!
//! One source of truth for the island's entire surface system:
//! - Obsidian depth surfaces & top-lit specular glass rims
//! - Refined ink hierarchy & sapphire-periwinkle accent system
//! - SDF-based rounded glass cards, recessed wells, pill sliders,
//!   sculpted keycaps, status badges, radial ambient glow, and crisp type.
//!
//! Pure raster code on premultiplied Argb8888 (BGRA byte order) canvases,
//! with `alpha = (0.5 - sdf).clamp(0, 1)`.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// Specular sweep position during a morph (0..1 across the capsule, NaN
/// when idle).
static SWEEP_BITS: AtomicU32 = AtomicU32::new(0x7fc0_0000); // quiet NaN

/// Arm (0..1) or disarm (NaN / out of range) the specular sweep.
pub fn set_sweep(v: f32) {
    SWEEP_BITS.store(v.to_bits(), Ordering::Relaxed);
}

fn sweep_now() -> Option<f32> {
    let v = f32::from_bits(SWEEP_BITS.load(Ordering::Relaxed));
    if v.is_finite() && (0.0..=1.0).contains(&v) {
        Some(v)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Palette & Tokens
// ---------------------------------------------------------------------------

/// Primary ink — crisp pure white.
pub const INK: [u8; 3] = [245, 245, 245];
/// Secondary ink — clean neutral light gray.
pub const INK2: [u8; 3] = [195; 3];
/// Tertiary ink — muted neutral gray.
pub const INK3: [u8; 3] = [153; 3];
/// Quaternary ink — quiet dark gray (hints, adjacent month dates).
pub const INK4: [u8; 3] = [92; 3];

pub const ACCENT: [u8; 3] = [255; 3];
pub const ACCENT_TOP: [u8; 3] = ACCENT;
pub const ACCENT_BOT: [u8; 3] = ACCENT;
pub const ON_ACCENT: [u8; 3] = [0; 3];
pub const ACCENT_WASH: [u8; 3] = [26; 3];
pub const ACCENT_WASH_TOP: [u8; 3] = ACCENT_WASH;
pub const ACCENT_WASH_BOT: [u8; 3] = ACCENT_WASH;
pub const ACCENT_RIM: [u8; 3] = [44; 3];

pub const GREEN: [u8; 3] = [235; 3];
pub const AMBER: [u8; 3] = [205; 3];
pub const RED: [u8; 3] = [205; 3];

/// Pure plain solid black canvas — zero gradient, zero tint.
pub const CANVAS_TOP: [u8; 3] = [0, 0, 0];
pub const CANVAS_BOT: [u8; 3] = [0, 0, 0];

pub const SURF0: [u8; 3] = [16; 3];
pub const SURF1: [u8; 3] = [18; 3];
pub const SURF1_TOP: [u8; 3] = SURF1;
pub const SURF1_BOT: [u8; 3] = SURF1;
pub const SURF2: [u8; 3] = [28; 3];
pub const SURF2_TOP: [u8; 3] = SURF2;
pub const SURF2_BOT: [u8; 3] = SURF2;

/// Type scale (logical px).
pub const T_TITLE: f32 = 17.0;
pub const T_SUB: f32 = 13.5;
pub const T_BODY: f32 = 11.5;
pub const T_CAPS: f32 = 10.0;
pub const T_MICRO: f32 = 9.5;

/// Caps tracking, as a fraction of px.
pub const TRACK_CAPS: f32 = 0.12;

// ---------------------------------------------------------------------------
// Geometry & Material Helpers
// ---------------------------------------------------------------------------

/// Signed distance to an axis-aligned rounded rect (negative inside).
pub fn sdf(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let r = r.min(w * 0.5).min(h * 0.5);
    let qx = (x - w * 0.5).abs() - (w * 0.5 - r);
    let qy = (y - h * 0.5).abs() - (h * 0.5 - r);
    let ax = qx.max(0.0);
    let ay = qy.max(0.0);
    (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline(always)]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Flat subtle neutral 1 px hairline around pure black capsules so they
/// separate cleanly from dark windows without any glossy or 3D glass look.
pub const EDGE_LIGHT: [f32; 3] = [34.0, 34.0, 34.0];

/// Completely uniform, whisper-subtle 1 px hairline (zero top-lit bevel,
/// zero gradient, zero shine).
pub fn edge_alpha(d: f32, _y: f32, h: f32) -> f32 {
    if d > 0.25 || h <= 0.0 {
        return 0.0;
    }
    let e = (-d).max(0.0);
    if e > 1.15 {
        return 0.0;
    }
    let band = 1.0 - smoothstep(0.55, 1.15, e);
    0.90 * band
}

/// Blend one BGRA canvas pixel at `i` toward the subtle flat neutral hairline.
pub fn edge_pass(canvas: &mut [u8], i: usize, d: f32, y: f32, h: f32, cov: f32) {
    let ea = edge_alpha(d, y, h);
    if ea <= 0.0 {
        return;
    }
    let k = ea * cov;
    for c in 0..3 {
        let v = canvas[i + c] as f32;
        canvas[i + c] = (v * (1.0 - ea) + EDGE_LIGHT[2 - c] * k).clamp(0.0, 255.0) as u8;
    }
}

/// Flat uniform 1 px custom-tinted edge (no 3D top lighting).
pub fn edge_pass_tinted(
    canvas: &mut [u8],
    i: usize,
    d: f32,
    _y: f32,
    h: f32,
    cov: f32,
    rgb: [u8; 3],
    peak: f32,
) {
    if d > 0.25 || h <= 0.0 {
        return;
    }
    let e = (-d).max(0.0);
    if e > 1.15 {
        return;
    }
    let band = 1.0 - smoothstep(0.55, 1.15, e);
    let ea = peak * band;
    if ea <= 0.0 {
        return;
    }
    let k = ea * cov;
    for c in 0..3 {
        let v = canvas[i + c] as f32;
        canvas[i + c] = (v * (1.0 - ea) + rgb[2 - c] as f32 * k).clamp(0.0, 255.0) as u8;
    }
}

/// Legacy shade curve kept for unit test compatibility (not applied in live rendering).
pub fn shade(d: f32, _x: f32, y: f32, w: f32, h: f32) -> f32 {
    if d > 0.0 || w <= 0.0 || h <= 0.0 {
        return 0.0;
    }
    let e = -d;
    let ny = ((y / h) * 2.0 - 1.0).clamp(-1.0, 1.0);
    let light = (0.66 - 0.48 * ny).clamp(0.0, 1.0);
    let spec = (1.0 - smoothstep(0.0, 0.9, e)).powi(2);
    let edge = 1.0 - smoothstep(0.0, 3.0, e);
    let lit = light.powf(1.6);
    let mut add = spec * lit * 44.0 + edge * lit * 9.0;
    let t = (y / h).clamp(0.0, 1.0);
    if h > 40.0 {
        add += 7.5 * (1.0 - t).powf(2.4);
        add += 4.5 * (1.0 - t).powf(1.8);
    } else {
        add += 2.2 * (1.0 - t).powf(2.0);
    }
    add -= 2.5 * smoothstep(0.76, 1.0, t);
    add.clamp(-4.0, 56.0)
}

/// Pure matte black capsule finish: zero top sheen, zero bevel, zero blur tint,
/// zero specular sweep — only a whisper-subtle flat 1 px neutral outer hairline.
pub fn material(canvas: &mut [u8], w: u32, h: u32, radius: f32, s: f32) {
    if w == 0 || h == 0 || s <= 0.0 {
        return;
    }
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let _ = sweep_now();
    for y in 0..h {
        let ly = (y as f32 + 0.5) / s;
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let a_byte = canvas[i + 3];
            if a_byte == 0 {
                continue;
            }
            let lx = (x as f32 + 0.5) / s;
            let d = sdf(lx, ly, wf, hf, radius);
            if d > 0.25 || d < -1.2 {
                continue;
            }
            let cov = a_byte as f32 / 255.0;
            edge_pass(canvas, i, d, ly, hf, cov);
        }
    }
}

/// Fill an entire panel canvas with pure flat solid black `#000000` (zero gradient).
pub fn obsidian_capsule(canvas: &mut [u8], w: u32, h: u32, radius: f32) {
    let (wf, hf) = (w as f32, h as f32);
    for y in 0..h {
        for x in 0..w {
            let d = sdf(x as f32 + 0.5, y as f32 + 0.5, wf, hf, radius);
            let a = (0.5 - d).clamp(0.0, 1.0);
            let i = ((y * w + x) * 4) as usize;
            canvas[i] = 0;
            canvas[i + 1] = 0;
            canvas[i + 2] = 0;
            canvas[i + 3] = if a <= 0.0 { 0 } else { (a * 255.0).round() as u8 };
        }
    }
}

// ---------------------------------------------------------------------------
// Typography
// ---------------------------------------------------------------------------

/// A text style. `track` is a fraction of `px` added between glyphs.
#[derive(Clone, Copy)]
pub struct Style {
    pub px: f32,
    pub color: [u8; 3],
    pub track: f32,
}

impl Style {
    pub const fn new(px: f32, color: [u8; 3]) -> Self {
        Self {
            px,
            color,
            track: 0.0,
        }
    }
    pub const fn tracked(px: f32, color: [u8; 3], track: f32) -> Self {
        Self { px, color, track }
    }
    pub fn alpha(mut self, a: f32) -> Self {
        let a = a.clamp(0.0, 1.0);
        self.color = [
            (self.color[0] as f32 * a) as u8,
            (self.color[1] as f32 * a) as u8,
            (self.color[2] as f32 * a) as u8,
        ];
        self
    }
}

/// Uppercase micro-label style.
pub fn caps(px: f32, color: [u8; 3]) -> Style {
    Style::tracked(px, color, TRACK_CAPS)
}

struct Laid {
    glyphs: Vec<(fontdue::Metrics, Arc<[u8]>)>,
    width: f32,
    ascent: f32,
    height: f32,
}

fn layout(font: &fontdue::Font, text: &str, st: Style) -> Option<Laid> {
    let lm = font.horizontal_line_metrics(st.px)?;
    let track = st.track * st.px;
    let n = text.chars().count();
    let mut glyphs = Vec::with_capacity(n);
    let mut width = 0.0f32;
    for (i, ch) in text.chars().enumerate() {
        let (m, cov) = crate::lock_timer::rasterize_cached(font, ch, st.px);
        width += m.advance_width;
        if i + 1 < n {
            width += track;
        }
        glyphs.push((m, cov));
    }
    Some(Laid {
        glyphs,
        width,
        ascent: lm.ascent,
        height: lm.ascent - lm.descent,
    })
}

/// Ink width of `text` in this style.
pub fn width(font: &fontdue::Font, text: &str, st: Style) -> f32 {
    layout(font, text, st).map(|l| l.width).unwrap_or(0.0)
}

/// Height of the line box (ascent - descent) for a style.
pub fn line_h(font: &fontdue::Font, st: Style) -> f32 {
    font.horizontal_line_metrics(st.px)
        .map(|lm| lm.ascent - lm.descent)
        .unwrap_or(st.px)
}

/// Draw `text` with its line-box TOP at `y`, left edge at `x`.
pub fn text(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &fontdue::Font,
    s: &str,
    x: f32,
    y: f32,
    st: Style,
) -> f32 {
    draw_at(canvas, w, h, font, s, x, y, st, Align::Left)
}

/// Draw `text` centred horizontally on `cx`, line-box top at `y`.
pub fn text_c(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &fontdue::Font,
    s: &str,
    cx: f32,
    y: f32,
    st: Style,
) -> f32 {
    draw_at(canvas, w, h, font, s, cx, y, st, Align::Centre)
}

/// Draw `text` with its right edge at `rx`.
pub fn text_r(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &fontdue::Font,
    s: &str,
    rx: f32,
    y: f32,
    st: Style,
) -> f32 {
    draw_at(canvas, w, h, font, s, rx, y, st, Align::Right)
}

/// Draw `text` vertically centred on `cy`, left edge at `x`.
pub fn text_mid(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &fontdue::Font,
    s: &str,
    x: f32,
    cy: f32,
    st: Style,
) -> f32 {
    let lh = line_h(font, st);
    text(canvas, w, h, font, s, x, cy - lh * 0.5, st)
}

/// Draw `text` centred on both axes of (`cx`, `cy`).
pub fn text_mid_c(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &fontdue::Font,
    s: &str,
    cx: f32,
    cy: f32,
    st: Style,
) -> f32 {
    let lh = line_h(font, st);
    text_c(canvas, w, h, font, s, cx, cy - lh * 0.5, st)
}

/// Draw `text` right-aligned and vertically centred on `cy`.
pub fn text_mid_r(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &fontdue::Font,
    s: &str,
    rx: f32,
    cy: f32,
    st: Style,
) -> f32 {
    let lh = line_h(font, st);
    text_r(canvas, w, h, font, s, rx, cy - lh * 0.5, st)
}

/// Truncate `s` with an ellipsis so its width fits within `max_w`.
pub fn ellipsize(font: &fontdue::Font, s: &str, max_w: f32, st: Style) -> String {
    if width(font, s, st) <= max_w {
        return s.to_string();
    }
    let ell = "…";
    let ell_w = width(font, ell, st);
    let budget = (max_w - ell_w).max(0.0);
    let mut out = String::new();
    for ch in s.chars() {
        out.push(ch);
        if width(font, &out, st) > budget {
            out.pop();
            break;
        }
    }
    out.push('…');
    out
}

enum Align {
    Left,
    Centre,
    Right,
}

#[allow(clippy::too_many_arguments)]
fn draw_at(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &fontdue::Font,
    s: &str,
    anchor: f32,
    y: f32,
    st: Style,
    align: Align,
) -> f32 {
    if s.is_empty() || w == 0 || h == 0 {
        return 0.0;
    }
    let Some(l) = layout(font, s, st) else {
        return 0.0;
    };
    let track = st.track * st.px;
    let mut pen = match align {
        Align::Left => anchor,
        Align::Centre => anchor - l.width * 0.5,
        Align::Right => anchor - l.width,
    };
    let baseline = y + l.ascent;
    for (i, (m, cov)) in l.glyphs.iter().enumerate() {
        let gx0 = (pen + m.xmin as f32).round() as i32;
        let gy0 = (baseline - m.ymin as f32 - m.height as f32).round() as i32;
        for gy in 0..m.height as i32 {
            for gx in 0..m.width as i32 {
                let (px, py) = (gx0 + gx, gy0 + gy);
                if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 {
                    continue;
                }
                let c = cov[(gy as usize) * m.width as usize + gx as usize] as f32 / 255.0;
                if c <= 0.0 {
                    continue;
                }
                let idx = (((py as u32) * w + px as u32) * 4) as usize;
                // BGRA canvas, RGB Style.color -> channel 2 - ch.
                for ch in 0..3 {
                    let dst = canvas[idx + ch] as f32;
                    let src = st.color[2 - ch] as f32;
                    canvas[idx + ch] = (src * c + dst * (1.0 - c)).clamp(0.0, 255.0) as u8;
                }
            }
        }
        pen += m.advance_width;
        if i + 1 < l.glyphs.len() {
            pen += track;
        }
    }
    l.width
}

// ---------------------------------------------------------------------------
// Shapes & Glass Primitives
// ---------------------------------------------------------------------------

#[inline(always)]
pub fn blend_px(canvas: &mut [u8], w: u32, h: u32, x: i32, y: i32, rgb: [u8; 3], cov: f32) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 || cov <= 0.0 {
        return;
    }
    let c = cov.clamp(0.0, 1.0);
    let i = ((y as u32 * w + x as u32) * 4) as usize;
    for k in 0..3 {
        let dst = canvas[i + k] as f32;
        canvas[i + k] = (rgb[2 - k] as f32 * c + dst * (1.0 - c)) as u8;
    }
    canvas[i + 3] = 255;
}

fn blend(canvas: &mut [u8], w: u32, h: u32, x: i32, y: i32, rgb: [u8; 3], cov: f32) {
    blend_px(canvas, w, h, x, y, rgb, cov);
}

/// Fill a rounded rect.
pub fn fill_rr(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    x: f32,
    y: f32,
    rw: f32,
    rh: f32,
    radius: f32,
    rgb: [u8; 3],
) {
    let x0 = (x - 1.0).floor() as i32;
    let x1 = (x + rw + 1.0).ceil() as i32;
    let y0 = (y - 1.0).floor() as i32;
    let y1 = (y + rh + 1.0).ceil() as i32;
    for py in y0..y1 {
        for px in x0..x1 {
            let d = sdf(px as f32 + 0.5 - x, py as f32 + 0.5 - y, rw, rh, radius);
            blend(canvas, w, h, px, py, rgb, (0.5 - d).clamp(0.0, 1.0));
        }
    }
}

/// Fill a rounded rect with alpha blending over the existing canvas.
#[allow(clippy::too_many_arguments)]
pub fn fill_rr_alpha(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    x: f32,
    y: f32,
    rw: f32,
    rh: f32,
    radius: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    if alpha <= 0.0 {
        return;
    }
    let x0 = (x - 1.0).floor() as i32;
    let x1 = (x + rw + 1.0).ceil() as i32;
    let y0 = (y - 1.0).floor() as i32;
    let y1 = (y + rh + 1.0).ceil() as i32;
    for py in y0..y1 {
        for px in x0..x1 {
            let d = sdf(px as f32 + 0.5 - x, py as f32 + 0.5 - y, rw, rh, radius);
            let a = (0.5 - d).clamp(0.0, 1.0) * alpha;
            if a > 0.0 {
                blend(canvas, w, h, px, py, rgb, a);
            }
        }
    }
}

/// Fill a rounded rect with a vertical gradient (top -> bottom).
#[allow(clippy::too_many_arguments)]
pub fn fill_rr_grad(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    x: f32,
    y: f32,
    rw: f32,
    rh: f32,
    radius: f32,
    top: [u8; 3],
    bottom: [u8; 3],
) {
    let x0 = (x - 1.0).floor() as i32;
    let x1 = (x + rw + 1.0).ceil() as i32;
    let y0 = (y - 1.0).floor() as i32;
    let y1 = (y + rh + 1.0).ceil() as i32;
    for py in y0..y1 {
        let t = (((py as f32 + 0.5) - y) / rh.max(1.0)).clamp(0.0, 1.0);
        let rgb = [
            (top[0] as f32 + (bottom[0] as f32 - top[0] as f32) * t) as u8,
            (top[1] as f32 + (bottom[1] as f32 - top[1] as f32) * t) as u8,
            (top[2] as f32 + (bottom[2] as f32 - top[2] as f32) * t) as u8,
        ];
        for px in x0..x1 {
            let d = sdf(px as f32 + 0.5 - x, py as f32 + 0.5 - y, rw, rh, radius);
            blend(canvas, w, h, px, py, rgb, (0.5 - d).clamp(0.0, 1.0));
        }
    }
}

/// Crisp SDF rounded-rect border stroke (inside the rect edge).
#[allow(clippy::too_many_arguments)]
pub fn stroke_rr(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    x: f32,
    y: f32,
    rw: f32,
    rh: f32,
    radius: f32,
    stroke_w: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    if alpha <= 0.0 || stroke_w <= 0.0 {
        return;
    }
    let x0 = (x - 1.0).floor() as i32;
    let x1 = (x + rw + 1.0).ceil() as i32;
    let y0 = (y - 1.0).floor() as i32;
    let y1 = (y + rh + 1.0).ceil() as i32;
    let half = stroke_w * 0.5;
    for py in y0..y1 {
        for px in x0..x1 {
            let d = sdf(px as f32 + 0.5 - x, py as f32 + 0.5 - y, rw, rh, radius);
            // Center the stroke half a stroke width inside the boundary.
            let ring_d = (d + half).abs() - half;
            let a = (0.5 - ring_d).clamp(0.0, 1.0) * alpha;
            if a > 0.0 {
                blend(canvas, w, h, px, py, rgb, a);
            }
        }
    }
}

/// Flat minimal rounded surface (zero gradient, zero 3D bevel, zero glossy rim).
#[allow(clippy::too_many_arguments)]
pub fn glass_card(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    x: f32,
    y: f32,
    cw: f32,
    ch: f32,
    radius: f32,
    _top: [u8; 3],
    bot: [u8; 3],
    _rim_rgb: [u8; 3],
    _rim_alpha: f32,
) {
    fill_rr(canvas, w, h, x, y, cw, ch, radius, bot);
}

/// Standard flat raised card.
#[allow(clippy::too_many_arguments)]
pub fn card(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    x: f32,
    y: f32,
    cw: f32,
    ch: f32,
    radius: f32,
    fill: [u8; 3],
) {
    fill_rr(canvas, w, h, x, y, cw, ch, radius, fill);
}

#[allow(clippy::too_many_arguments)]
pub fn accent_card(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    x: f32,
    y: f32,
    cw: f32,
    ch: f32,
    radius: f32,
) {
    fill_rr(canvas, w, h, x, y, cw, ch, radius, ACCENT_WASH);
}

#[allow(clippy::too_many_arguments)]
pub fn recessed_well(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    x: f32,
    y: f32,
    cw: f32,
    ch: f32,
    radius: f32,
    focused: bool,
) {
    fill_rr(canvas, w, h, x, y, cw, ch, radius, SURF0);
    if focused {
        stroke_rr(canvas, w, h, x, y, cw, ch, radius, 1.0, ACCENT, 0.18);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn accent_pill_grad(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    x: f32,
    y: f32,
    cw: f32,
    ch: f32,
    radius: f32,
) {
    fill_rr(canvas, w, h, x, y, cw, ch, radius, ACCENT);
}

/// Minimal flat monochrome slider: thin neutral track, crisp pure white fill,
/// clean small white thumb (zero gradient, zero halo, zero blue).
#[allow(clippy::too_many_arguments)]
pub fn slider_bar(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    x: f32,
    y: f32,
    rw: f32,
    rh: f32,
    level: f32,
) {
    let lv = level.clamp(0.0, 1.0);
    // Keep track slim and refined (centered vertically inside the allocated slot).
    let track_h = (rh * 0.55).clamp(4.0, 6.0);
    let ty = y + rh * 0.5;
    let track_y = ty - track_h * 0.5;
    let r = track_h * 0.5;
    fill_rr(canvas, w, h, x, track_y, rw, track_h, r, [34, 34, 34]);
    let fill_w = if lv > 0.005 {
        (rw * lv).max(track_h).min(rw)
    } else {
        0.0
    };
    if fill_w > 0.5 {
        fill_rr(canvas, w, h, x, track_y, fill_w, track_h, r, ACCENT);
    }
    let thumb_r = (track_h * 1.15).clamp(5.0, 7.0);
    let tx = (x + thumb_r + (rw - thumb_r * 2.0).max(0.0) * lv)
        .clamp(x + thumb_r * 0.6, x + rw - thumb_r * 0.6);
    disc(canvas, w, h, tx, ty, thumb_r, ACCENT);
}

#[allow(clippy::too_many_arguments)]
pub fn glow_radial(
    _canvas: &mut [u8],
    _w: u32,
    _h: u32,
    _cx: f32,
    _cy: f32,
    _r: f32,
    _rgb: [u8; 3],
    _peak_alpha: f32,
) {
}

/// Plain minimal hint text (no boxed keycaps).
#[allow(clippy::too_many_arguments)]
pub fn keycap(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &fontdue::Font,
    label: &str,
    x: f32,
    cy: f32,
    _ch: f32,
) -> f32 {
    let st = Style::new(T_MICRO, INK2);
    text_mid(canvas, w, h, font, label, x, cy, st)
}

/// Plain right-aligned muted label (no boxed pill badges).
#[allow(clippy::too_many_arguments)]
pub fn badge_r(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &fontdue::Font,
    label: &str,
    rx: f32,
    cy: f32,
    _ch: f32,
    _top: [u8; 3],
    _bot: [u8; 3],
    _ink: [u8; 3],
    _rim_rgb: [u8; 3],
    _rim_alpha: f32,
) -> f32 {
    let st = Style::new(T_CAPS, INK3);
    text_mid_r(canvas, w, h, font, label, rx, cy, st)
}

/// Disabled: zero horizontal/vertical separator bars anywhere in the UI.
pub fn rule(_canvas: &mut [u8], _w: u32, _h: u32, _x: f32, _y: f32, _len: f32, _alpha: f32) {}

/// Filled circle.
pub fn disc(canvas: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, r: f32, rgb: [u8; 3]) {
    let x0 = (cx - r - 1.0).floor() as i32;
    let x1 = (cx + r + 1.0).ceil() as i32;
    let y0 = (cy - r - 1.0).floor() as i32;
    let y1 = (cy + r + 1.0).ceil() as i32;
    for py in y0..y1 {
        for px in x0..x1 {
            let dx = px as f32 + 0.5 - cx;
            let dy = py as f32 + 0.5 - cy;
            let d = (dx * dx + dy * dy).sqrt() - r;
            blend(canvas, w, h, px, py, rgb, (0.5 - d).clamp(0.0, 1.0));
        }
    }
}

/// Filled circle with alpha blending.
#[allow(clippy::too_many_arguments)]
pub fn disc_alpha(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    r: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    if alpha <= 0.0 {
        return;
    }
    let x0 = (cx - r - 1.0).floor() as i32;
    let x1 = (cx + r + 1.0).ceil() as i32;
    let y0 = (cy - r - 1.0).floor() as i32;
    let y1 = (cy + r + 1.0).ceil() as i32;
    for py in y0..y1 {
        for px in x0..x1 {
            let dx = px as f32 + 0.5 - cx;
            let dy = py as f32 + 0.5 - cy;
            let d = (dx * dx + dy * dy).sqrt() - r;
            let a = (0.5 - d).clamp(0.0, 1.0) * alpha;
            if a > 0.0 {
                blend(canvas, w, h, px, py, rgb, a);
            }
        }
    }
}

/// Ring of the given stroke width.
pub fn ring(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    r: f32,
    stroke: f32,
    rgb: [u8; 3],
) {
    let x0 = (cx - r - stroke - 1.0).floor() as i32;
    let x1 = (cx + r + stroke + 1.0).ceil() as i32;
    let y0 = (cy - r - stroke - 1.0).floor() as i32;
    let y1 = (cy + r + stroke + 1.0).ceil() as i32;
    for py in y0..y1 {
        for px in x0..x1 {
            let dx = px as f32 + 0.5 - cx;
            let dy = py as f32 + 0.5 - cy;
            let d = (dx * dx + dy * dy).sqrt() - r;
            let a = (stroke * 0.5 - d.abs()).clamp(0.0, 1.0);
            blend(canvas, w, h, px, py, rgb, a);
        }
    }
}

/// Horizontal capsule (chip) with centred text and subtle top hairline.
#[allow(clippy::too_many_arguments)]
pub fn chip(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &fontdue::Font,
    label: &str,
    cx: f32,
    cy: f32,
    pad_x: f32,
    ch: f32,
    fill: [u8; 3],
    ink: [u8; 3],
    px: f32,
) {
    let st = caps(px, ink);
    let tw = width(font, label, st);
    let cw = tw + pad_x * 2.0;
    card(
        canvas,
        w,
        h,
        cx - cw * 0.5,
        cy - ch * 0.5,
        cw,
        ch,
        ch * 0.5,
        fill,
    );
    text_mid_c(canvas, w, h, font, label, cx, cy, st);
}

/// Material Symbols glyph centred on (cx, cy) at `px`.
#[allow(clippy::too_many_arguments)]
pub fn icon(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &fontdue::Font,
    ch: char,
    cx: f32,
    cy: f32,
    px: f32,
    rgb: [u8; 3],
) {
    let (m, cov) = crate::lock_timer::rasterize_cached(font, ch, px);
    let lh = font
        .horizontal_line_metrics(px)
        .map(|lm| lm.ascent - lm.descent)
        .unwrap_or(px);
    let gx0 = (cx - m.advance_width * 0.5 + m.xmin as f32).round() as i32;
    let gy0 = (cy - lh * 0.5 + (lh - (m.ymin as f32 + m.height as f32))).round() as i32;
    for gy in 0..m.height as i32 {
        for gx in 0..m.width as i32 {
            let (px_x, px_y) = (gx0 + gx, gy0 + gy);
            if px_x < 0 || px_y < 0 || px_x >= w as i32 || px_y >= h as i32 {
                continue;
            }
            let c = cov[(gy as usize) * m.width as usize + gx as usize] as f32 / 255.0;
            if c <= 0.0 {
                continue;
            }
            let i = (((px_y as u32) * w + px_x as u32) * 4) as usize;
            for k in 0..3 {
                let dst = canvas[i + k] as f32;
                canvas[i + k] = (rgb[2 - k] as f32 * c + dst * (1.0 - c)) as u8;
            }
            canvas[i + 3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shade_profile_is_a_lit_top_edge() {
        let (w, h) = (67.0f32, 25.0f32);
        let r = 12.5;
        let top = shade(sdf(33.5, 1.0, w, h, r), 33.5, 1.0, w, h);
        let mid = shade(sdf(33.5, 12.5, w, h, r), 33.5, 12.5, w, h);
        let bot = shade(sdf(33.5, 24.0, w, h, r), 33.5, 24.0, w, h);
        assert!(top > 5.0 && top < 30.0, "top {top}");
        assert!(mid > 0.0 && mid < 5.0, "mid {mid}");
        assert!(bot < 1.0, "bot {bot}");
        let rim = shade(sdf(33.5, 0.2, w, h, r), 33.5, 0.2, w, h);
        assert!(rim > 25.0, "rim {rim}");
    }
}
