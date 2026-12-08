//! design.rs — the island's shared visual language.
//!
//! One place for the things every panel was inventing on its own:
//! the ink ramp, the surface ramp, the accent, the type scale, the
//! hairline, and the material pass that gives a flat black capsule a
//! lit top edge and a body.
//!
//! Everything here is pure raster code on the same premultiplied
//! Argb8888 (BGRA byte order) canvas the panels already use, with the
//! same AA convention: `alpha = (0.5 - sdf).clamp(0, 1)`.
//!
//! The module is deliberately self-contained (it re-implements the
//! tiny glyph blit rather than borrowing main.rs's private helpers)
//! so any panel can `use crate::design as ui;` without touching the
//! state machine.
//!
//! # Material
//!
//! `material()` runs once over a finished panel canvas. It reads the
//! capsule SDF (not the alpha channel, so content drawn to the edge
//! cannot fool it) and adds:
//!   * a top-lit rim  — 1.4 px, white, ~26/255 at the top edge and
//!     ~8/255 at the bottom, so the capsule reads as a lit object;
//!   * a vertical sheen — ~9/255 at the top fading over the first
//!     third, which is what separates "black plastic" from "void";
//!   * a faint bottom shade — keeps the lower edge from glowing.
//! It is additive over the (opaque) fill, so it never changes the
//! panel's silhouette or the frost sampling.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// Specular sweep position during a morph (0..1 across the capsule, NaN
/// when idle). The renderer sets it from the morph progress so the glass
/// catches a travelling highlight exactly once per transition — the
/// cheapest possible read of "liquid" motion, and the thing that makes
/// a 233 ms resize feel like a material rather than a rectangle.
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
// Tokens
// ---------------------------------------------------------------------------

/// Primary ink.
pub const INK: [u8; 3] = [255, 255, 255];
/// Secondary ink — body copy, labels that must stay readable.
pub const INK2: [u8; 3] = [198, 203, 214];
/// Tertiary ink — supporting lines, inactive labels.
pub const INK3: [u8; 3] = [146, 152, 166];
/// Quaternary ink — section caps, hints, disabled.
pub const INK4: [u8; 3] = [104, 109, 122];

/// The one accent. Periwinkle, cool, sits between the black panel and
/// the sky in the wallpaper; used for "today", active toggles, the
/// selected row and the focus ring — never for decoration.
pub const ACCENT: [u8; 3] = [124, 162, 245];
/// Ink that sits ON the accent.
pub const ON_ACCENT: [u8; 3] = [16, 20, 30];
/// A 20% accent wash for tinted surfaces.
pub const ACCENT_WASH: [u8; 3] = [42, 54, 82];

/// Semantic status colours (used sparingly).
pub const GREEN: [u8; 3] = [126, 206, 150];
pub const AMBER: [u8; 3] = [238, 190, 116];
pub const RED: [u8; 3] = [236, 124, 124];

/// Raised surface inside a panel (tile, card, row).
pub const SURF1: [u8; 3] = [23, 24, 29];
/// Hover / selected surface.
pub const SURF2: [u8; 3] = [34, 36, 43];
/// Deepest recess (slider track, artwork well).
pub const SURF0: [u8; 3] = [13, 14, 17];

/// Type scale (logical px). Sizes are the only weight lever Quicksand
/// gives us, so the ramp is deliberately wide.
pub const T_TITLE: f32 = 18.0;
pub const T_SUB: f32 = 13.5;
pub const T_BODY: f32 = 11.5;
pub const T_CAPS: f32 = 10.0;
pub const T_MICRO: f32 = 9.5;

/// Caps tracking, as a fraction of px.
pub const TRACK_CAPS: f32 = 0.14;

// ---------------------------------------------------------------------------
// Geometry helpers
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

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Cool highlight the lit edge pass blends toward (RGB).
pub const EDGE_LIGHT: [f32; 3] = [228.0, 234.0, 248.0];

/// Blend weight of the explicit lit edge at a capsule point (iter135).
/// `d` is the capsule SDF, `y` the point's offset in a capsule `h` tall.
/// The band covers the whole AA strip: it runs from 1.6 px inside
/// (`d = -1.6`) out to +0.5, i.e. through the outermost partial-coverage
/// pixel. Stopping at `d = 0` left that pixel bare black over the
/// wallpaper, which printed a 1 px dark notch wherever the boundary is
/// diagonal (the arc corners) instead of pixel-aligned (the straight
/// edges). Inside the band it peaks at 0.80 * `lit`, where `lit` runs
/// from 1 at the top edge (ny = -1) to 0.6 at the bottom (ny = +1): the
/// bottom rim must still clear the backdrop or it reads as a shadow seam
/// (~111 luma over the critic's 90-luma wallpaper), but stays dimmer
/// than the top so the capsule is lit from above. This is a blend, not
/// an additive term, so it is independent of the `shade` clamp: on a
/// black fill the additive rim caps at ~25/255 and reads as nothing.
pub fn edge_alpha(d: f32, y: f32, h: f32) -> f32 {
    if d > 0.5 || h <= 0.0 {
        return 0.0;
    }
    let e = -d;
    if e > 1.6 {
        return 0.0;
    }
    let ny = ((y / h) * 2.0 - 1.0).clamp(-1.0, 1.0);
    // Top-lit: 1 at the top rim, 0.6 at the bottom. The lower rim clears
    // the wallpaper but stays the dimmer of the two.
    let lit = (0.80 - 0.20 * ny).clamp(0.0, 1.0);
    // Full strength out to ~0.9 px, feathered to zero at 1.6 px so the
    // band does not print a hard 1 px seam.
    let band = 1.0 - smoothstep(0.9, 1.6, e);
    0.80 * lit * band
}

/// Blend one BGRA canvas pixel at `i` toward `EDGE_LIGHT` (iter135).
/// `cov` is the AA coverage when the canvas is premultiplied (the 2x
/// top-row painter); pass 1.0 for a straight-colour canvas (the panel
/// material pass). No-op outside the edge band.
pub fn edge_pass(canvas: &mut [u8], i: usize, d: f32, y: f32, h: f32, cov: f32) {
    let ea = edge_alpha(d, y, h);
    if ea <= 0.0 {
        return;
    }
    let k = ea * cov;
    for c in 0..3 {
        let v = canvas[i + c] as f32;
        // canvas is BGRA, EDGE_LIGHT is RGB.
        canvas[i + c] = (v * (1.0 - ea) + EDGE_LIGHT[2 - c] * k).clamp(0.0, 255.0) as u8;
    }
}

/// Additive material brightness (0..~40) for a point inside a capsule.
/// `d` is the capsule SDF (<= 0 inside), `(w, h)` the capsule size.
/// Shared with the collapsed pill, which paints straight into the
/// stage canvas and therefore cannot use the post-pass.
pub fn shade(d: f32, x: f32, y: f32, w: f32, h: f32) -> f32 {
    if d > 0.0 || w <= 0.0 || h <= 0.0 {
        return 0.0;
    }
    let e = -d;
    // Top edge catches the light, the bottom edge stays nearly dark.
    let ny = ((y / h) * 2.0 - 1.0).clamp(-1.0, 1.0);
    let light = (0.66 - 0.48 * ny).clamp(0.0, 1.0);
    // Two-band edge: a hard ~0.9 px specular line (the glass lip) over a
    // soft 3.4 px thickness band (the wall of the glass). One band alone
    // reads as plastic; two read as a lit volume.
    let spec = (1.0 - smoothstep(0.0, 0.9, e)).powi(2);
    let edge = 1.0 - smoothstep(0.0, 3.4, e);
    // Light falls off faster than linearly toward the bottom, so the lip
    // reads as lit from above instead of outlined all the way round.
    let lit = light.powf(1.7);
    let mut add = spec * lit * 54.0 + edge * lit * 12.0;
    // Caustic: light bent through the wall and thrown back inside, a
    // band 4..18 px in from the edge, strongest on the lit side. Only
    // for tall surfaces — on a 25 px pill the band covers the whole body
    // and reads as blotchy paint.
    if h > 40.0 {
        let band = smoothstep(3.0, 7.5, e) * (1.0 - smoothstep(7.5, 18.0, e));
        add += band * (0.55 - 0.45 * ny).max(0.0) * 7.0;
    }
    let t = (y / h).clamp(0.0, 1.0);
    // Body sheen: the panel is not a hole — but only for tall surfaces.
    // On the 24-28 px pill these two terms covered the whole body and
    // read as a grey wash (critic: 16/255 in the top interior against an
    // exactly-black reference), so the pill keeps a 1/255 floor instead:
    // it truncates to 0 in the 8-bit canvas and the body stays black.
    if h > 40.0 {
        add += 9.0 * (1.0 - t).powf(2.3);
        // Body gradient: a few LSB of vertical falloff, so the glass has
        // a top and a bottom even in the middle of a large panel. Without
        // it a 438x447 panel is a void and the island vanishes mid-morph.
        add += 6.0 * (1.0 - t).powf(2.0);
    } else {
        add += 0.7 * (1.0 - t).powf(2.0);
    }
    // Bottom shade, so the lower rim does not glow.
    add -= 4.5 * smoothstep(0.74, 1.0, t);
    add.clamp(-6.0, 72.0)
}

/// Apply the material pass to a finished panel canvas.
/// `radius` and `s` are in logical units (`s` = device px per logical px).
pub fn material(canvas: &mut [u8], w: u32, h: u32, radius: f32, s: f32) {
    // iter132: the surface stays BLACK. The brief asked for liquid-glass
    // *motion*, not a glass material — the rim/sheen/grain pass is off.
    if true { let _ = (canvas, w, h, radius, s); return; }
    if w == 0 || h == 0 || s <= 0.0 {
        return;
    }
    let (wf, hf) = (w as f32 / s, h as f32 / s);
    let sweep = sweep_now();
    for y in 0..h {
        let ly = (y as f32 + 0.5) / s;
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            if canvas[i + 3] == 0 {
                continue;
            }
            let lx = (x as f32 + 0.5) / s;
            let d = sdf(lx, ly, wf, hf, radius);
            if d > 0.0 {
                continue;
            }
            let e = -d;
            let ny = ((ly / hf) * 2.0 - 1.0).clamp(-1.0, 1.0);
            let t = (ly / hf).clamp(0.0, 1.0);
            let mut add = shade(d, lx, ly, wf, hf);
            // Specular sweep: one soft diagonal highlight crossing the
            // capsule during a morph. Costs two multiplies per pixel.
            if let Some(p) = sweep {
                let head = -46.0 + p * (wf + 92.0);
                let dx = lx - head - (ly / hf) * 26.0;
                let band = (-(dx * dx) / 1800.0).exp();
                add += band * 30.0 * (1.0 - 0.55 * t);
            }
            if add <= 0.0 {
                continue;
            }
            // Chromatic fringe: a hint of dispersion at the lip — cool on
            // the lit top edge, warm at the bottom. 2-4/255, never a tint.
            let fringe = 1.0 - smoothstep(0.0, 2.4, e);
            let fr = fringe * 3.4 * (0.55 - 0.45 * ny);
            let fb = fringe * 4.2 * (0.45 + 0.45 * ny);
            // Ordered grain: 1 LSB of dither kills the banding a pure
            // gradient shows on 8-bit panels.
            let g = (((x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)) >> 5) & 3)
                as f32
                - 1.5;
            let cov = canvas[i + 3] as f32 / 255.0;
            let a = (add + g * 0.8) * cov;
            let v0 = canvas[i] as f32 + a + fb * cov;
            let v1 = canvas[i + 1] as f32 + a;
            let v2 = canvas[i + 2] as f32 + a + fr * cov;
            canvas[i] = v0.clamp(0.0, 255.0) as u8;
            canvas[i + 1] = v1.clamp(0.0, 255.0) as u8;
            canvas[i + 2] = v2.clamp(0.0, 255.0) as u8;
            // iter135: explicit lit edge, independent of the additive
            // clamp above. The canvas here is straight colour (not
            // premultiplied), so cov = 1.
            edge_pass(canvas, i, d, ly, hf, 1.0);
        }
    }
}

// ---------------------------------------------------------------------------
// Type
// ---------------------------------------------------------------------------

/// A text style. `track` is a fraction of `px` added between glyphs
/// (not after the last one), so widths stay true ink widths.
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

/// Uppercase micro-label: the section header voice of the whole UI.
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
/// Returns the ink width.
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

/// Draw `text` centred on both axes of the box (`cx`, `cy`).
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

/// Draw `text` right-aligned and vertically centred.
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
                // src-over with the style colour (canvas is opaque here,
                // except at capsule AA edges where the glyph cannot land).
                for ch in 0..3 {
                    let dst = canvas[idx + ch] as f32;
                    let src = st.color[ch] as f32;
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
// Shapes
// ---------------------------------------------------------------------------

fn blend(canvas: &mut [u8], w: u32, h: u32, x: i32, y: i32, rgb: [u8; 3], cov: f32) {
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

/// Fill a rounded rect with a vertical gradient (top -> bottom).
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

/// A raised card: surface, a 1 px top-lit hairline, and a soft inner
/// top sheen. This is the tile/row primitive.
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
    fill_rr_grad(
        canvas,
        w,
        h,
        x,
        y,
        cw,
        ch,
        radius,
        [
            (fill[0] as f32 + 5.0).min(255.0) as u8,
            (fill[1] as f32 + 5.0).min(255.0) as u8,
            (fill[2] as f32 + 6.0).min(255.0) as u8,
        ],
        fill,
    );
    // Hairline: brightest along the top edge, fading down the sides.
    let steps = ((cw + ch) * 2.0) as i32;
    for i in 0..steps {
        // top edge
        let px = x + (i as f32 / steps as f32) * cw;
        let t = (px - x) / cw.max(1.0);
        let edge = (1.0 - (2.0 * t - 1.0).abs()).powf(0.6);
        hairline_px(canvas, w, h, px, y + 0.5, 0.10 * edge);
    }
    // side/bottom hairline, much fainter
    for i in 0..steps {
        let py = y + (i as f32 / steps as f32) * ch;
        hairline_px(canvas, w, h, x + 0.5, py, 0.035);
        hairline_px(canvas, w, h, x + cw - 0.5, py, 0.035);
    }
}

fn hairline_px(canvas: &mut [u8], w: u32, h: u32, x: f32, y: f32, a: f32) {
    if a <= 0.0 {
        return;
    }
    let px = x.floor() as i32;
    let py = y.floor() as i32;
    blend(canvas, w, h, px, py, INK, a * 0.5);
    blend(canvas, w, h, px + 1, py, INK, a * 0.25);
}

/// A 1 px rule.
pub fn rule(canvas: &mut [u8], w: u32, h: u32, x: f32, y: f32, len: f32, alpha: f32) {
    let x0 = x.floor() as i32;
    let x1 = (x + len).ceil() as i32;
    for px in x0..x1 {
        blend(canvas, w, h, px, y.floor() as i32, INK, alpha);
    }
}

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

/// Horizontal capsule (chip) with centred text.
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
    fill_rr(canvas, w, h, cx - cw * 0.5, cy - ch * 0.5, cw, ch, ch * 0.5, fill);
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
        // 67x25 pill: top interior, mid, bottom interior.
        let (w, h) = (67.0f32, 25.0f32);
        let r = 14.0;
        let top = shade(sdf(33.5, 1.0, w, h, r), 33.5, 1.0, w, h);
        let mid = shade(sdf(33.5, 12.5, w, h, r), 33.5, 12.5, w, h);
        let bot = shade(sdf(33.5, 24.0, w, h, r), 33.5, 24.0, w, h);
        assert!(top > 7.0 && top < 26.0, "top {top}");
        assert!(mid > 0.0 && mid < 4.0, "mid {mid}");
        assert!(bot < 0.0, "bot {bot}");
        // Rim at the very edge is much brighter than the body.
        let rim = shade(sdf(33.5, 0.2, w, h, r), 33.5, 0.2, w, h);
        assert!(rim > 40.0, "rim {rim}");
    }


}
