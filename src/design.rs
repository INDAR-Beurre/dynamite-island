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

use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, Instant};

use crate::theme_engine::ThemePalette;

static ACTIVE_PALETTE: OnceLock<RwLock<ThemePalette>> = OnceLock::new();

fn palette_slot() -> &'static RwLock<ThemePalette> {
    ACTIVE_PALETTE.get_or_init(|| RwLock::new(ThemePalette::ocean_glass_fallback()))
}

/// A change of wallpaper, on its way from one skin to the next. Only the
/// thread that draws sees the steps in between; `ACTIVE_PALETTE` is the goal.
struct Reskin {
    from: ThemePalette,
    to: ThemePalette,
    shown: ThemePalette,
    since: Instant,
    /// Set while under way. A panel closed halfway stops asking, and then the
    /// goal counts.
    seen: Option<Instant>,
}
const RESKIN: Duration = Duration::from_millis(520);

thread_local! {
    static SKIN: RefCell<Option<Reskin>> = const { RefCell::new(None) };
}

thread_local! {
    static VERBATIM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` with every colour taken as given, not as a token of the palette.
pub fn verbatim<R>(f: impl FnOnce() -> R) -> R {
    let before = VERBATIM.replace(true);
    let r = f();
    VERBATIM.set(before);
    r
}

/// Start of a frame of an open panel. Returns true while the skin changes.
/// With `settle` the goal is taken at once.
pub fn step_skin(now: Instant, settle: bool) -> bool {
    let goal = palette_slot().read().unwrap_or_else(|e| e.into_inner()).clone();
    SKIN.with_borrow_mut(|skin| {
        let Some(k) = skin.as_mut().filter(|_| !settle) else {
            *skin = Some(Reskin { from: goal.clone(), to: goal.clone(), shown: goal, since: now, seen: None });
            return false;
        };
        if k.to != goal {
            *k = Reskin { from: k.shown.clone(), to: goal, shown: k.shown.clone(), since: now, seen: Some(Instant::now()) };
        }
        if k.seen.is_none() {
            return false;
        }
        let t = now.saturating_duration_since(k.since).as_secs_f32() / RESKIN.as_secs_f32();
        if t >= 1.0 {
            k.shown = k.to.clone();
            k.seen = None;
            return false;
        }
        k.seen = Some(Instant::now());
        k.shown = k.from.towards(&k.to, smoothstep(0.0, 1.0, t));
        true
    })
}

/// Snapshot the live active semantic palette once per draw call.
pub fn palette() -> ThemePalette {
    let changing = SKIN.with_borrow(|k| {
        k.as_ref().filter(|k| k.seen.is_some_and(|t| t.elapsed() < Duration::from_millis(250))).map(|k| k.shown.clone())
    });
    if let Some(p) = changing {
        return p;
    }
    palette_slot().read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Update the live active semantic palette (Ocean Glass, manual theme, or Obsidian).
pub fn set_palette(p: ThemePalette) {
    *palette_slot().write().unwrap_or_else(|e| e.into_inner()) = p;
}

/// Live semantic color getters (prefer these in new/refined panel code).
pub fn bg() -> [u8; 3] { palette().background }
pub fn surf0() -> [u8; 3] { palette().well() }
pub fn surf1() -> [u8; 3] { palette().surface }
pub fn surf2() -> [u8; 3] { palette().surface_elevated }
pub fn ink() -> [u8; 3] { palette().foreground }
pub fn ink2() -> [u8; 3] { palette().ink2() }
pub fn ink3() -> [u8; 3] { palette().foreground_muted }
pub fn ink4() -> [u8; 3] { palette().ink4() }
pub fn primary() -> [u8; 3] { palette().primary }
pub fn secondary() -> [u8; 3] { palette().secondary }
pub fn accent() -> [u8; 3] { palette().accent }
pub fn on_accent() -> [u8; 3] { palette().on_accent }
pub fn accent_wash() -> [u8; 3] { palette().selection }
pub fn border() -> [u8; 3] { palette().border }
pub fn border_active() -> [u8; 3] { palette().border_active }
pub fn selection() -> [u8; 3] { palette().selection }
pub fn green() -> [u8; 3] { palette().success }
pub fn amber() -> [u8; 3] { palette().warning }
pub fn red() -> [u8; 3] { palette().error }
pub fn shadow() -> [u8; 3] { palette().shadow }
/// The wallpaper's own colour, and the one that answers it.
pub fn lead() -> [u8; 3] { palette().lead }
pub fn second() -> [u8; 3] { palette().second }

/// Embedded static Inter UI Regular (wght 450, opsz 14, SIL OFL 1.1, ~41 KB).
pub fn ui_regular() -> &'static fontdue::Font {
    static FONT: OnceLock<fontdue::Font> = OnceLock::new();
    FONT.get_or_init(|| {
        const BYTES: &[u8] = include_bytes!("../assets/fonts/Inter-UI-Regular.ttf");
        fontdue::Font::from_bytes(BYTES, fontdue::FontSettings::default())
            .expect("embedded Inter-UI-Regular.ttf")
    })
}

/// Flush 6-swatch architectural spectrum bar (edge-to-edge chips, exact RGB).
/// Inspired by Pantone / Japanese print chips — zero floating polka dots.
#[allow(clippy::too_many_arguments)]
pub fn spectrum_bar(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    x: f32,
    y: f32,
    bar_w: f32,
    bar_h: f32,
    radius: f32,
    colors: &[(u8, u8, u8); 6],
) {
    let x0 = x.floor() as i32;
    let x1 = (x + bar_w).ceil() as i32;
    let y0 = y.floor() as i32;
    let y1 = (y + bar_h).ceil() as i32;
    let chip_w = bar_w / 6.0;
    for py in y0..y1 {
        for px in x0..x1 {
            let lx = px as f32 + 0.5 - x;
            let ly = py as f32 + 0.5 - y;
            let d = sdf(lx, ly, bar_w, bar_h, radius);
            let a = (0.5 - d).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            let idx = ((lx / chip_w).floor() as isize).clamp(0, 5) as usize;
            let c = colors[idx];
            blend_px(canvas, w, h, px, py, [c.0, c.1, c.2], a);
        }
    }
}

/// Map legacy monochrome sentinel constants to the active semantic palette.
/// Identity when `p.is_obsidian` is true, so classic solid black stays exact.
#[inline]
pub fn resolve_rgb(rgb: [u8; 3], p: &ThemePalette) -> [u8; 3] {
    if p.is_obsidian || VERBATIM.get() {
        return rgb;
    }
    match rgb {
        [0, 0, 0] => p.background,
        [16, 16, 16] => p.well(),
        [18, 18, 18] => p.surface,
        [26, 26, 26] => p.selection,
        [28, 28, 28] => p.surface_elevated,
        [34, 34, 34] => p.border,
        [44, 44, 44] => p.border,
        [245, 245, 245] => p.foreground,
        [195, 195, 195] => p.ink2(),
        [153, 153, 153] => p.foreground_muted,
        [92, 92, 92] => p.ink4(),
        [255, 255, 255] => p.foreground,
        [235, 235, 235] => p.success,
        _ => rgb,
    }
}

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

pub fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
}

/// Lift a colour until it reads as light on black, keeping its hue.
pub fn luminous(c: [u8; 3]) -> [u8; 3] {
    let luma = 0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32;
    mix(c, [255; 3], ((150.0 - luma) / (255.0 - luma).max(1.0)).max(0.0))
}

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
    let p = palette();
    let edge_rgb = if p.is_obsidian {
        EDGE_LIGHT
    } else {
        [p.border[0] as f32, p.border[1] as f32, p.border[2] as f32]
    };
    let alpha_mul = if p.is_obsidian { 1.0 } else { p.border_alpha };
    let ea = ea * alpha_mul;
    let k = ea * cov;
    for c in 0..3 {
        let v = canvas[i + c] as f32;
        canvas[i + c] = (v * (1.0 - ea) + edge_rgb[2 - c] * k).clamp(0.0, 255.0) as u8;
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
    // Snapshot palette once per capsule frame (zero lock overhead per pixel).
    let p = palette();
    let edge_rgb = if p.is_obsidian {
        EDGE_LIGHT
    } else {
        [p.border[0] as f32, p.border[1] as f32, p.border[2] as f32]
    };
    let alpha_mul = if p.is_obsidian { 1.0 } else { p.border_alpha };
    for y in 0..h {
        let ly = (y as f32 + 0.5) / s;
        let edge = ((radius + 1.5) * s).ceil() as u32;
        let skip = if ly > 1.5 && ly < hf - 1.5 && w > 2 * edge { edge..w-edge } else { w..w };
        for x in (0..skip.start).chain(skip.end..w) {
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
            let ea = edge_alpha(d, ly, hf) * alpha_mul;
            if ea <= 0.0 {
                continue;
            }
            let cov = a_byte as f32 / 255.0;
            let k = ea * cov;
            for c in 0..3 {
                let v = canvas[i + c] as f32;
                canvas[i + c] = (v * (1.0 - ea) + edge_rgb[2 - c] * k).clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Fill an entire panel canvas with pure flat solid black `#000000` (zero gradient).
pub fn obsidian_capsule(canvas: &mut [u8], w: u32, h: u32, radius: f32) {
    let (wf, hf) = (w as f32, h as f32);
    let p = palette();
    let bg = p.background;
    let surf_a = if h <= 36 { p.pill_alpha } else { p.panel_alpha };
    // Constant premultiplied interior. Only the four corners need a distance test.
    let solid = [bg[2], bg[1], bg[0], 255].map(|v| (v as f32 * surf_a).round() as u8);
    let edge = (radius.ceil() as u32).min(w/2).min(h/2);
    for y in 0..h {
        let row = &mut canvas[(y*w*4) as usize..((y+1)*w*4) as usize];
        for px in row.chunks_exact_mut(4) { px.copy_from_slice(&solid); }
        if y >= edge && y < h-edge { continue; }
        for x in (0..edge).chain(w-edge..w) {
            let d = sdf(x as f32 + 0.5, y as f32 + 0.5, wf, hf, radius);
            let cov = (0.5 - d).clamp(0.0, 1.0);
            let a = cov * surf_a;
            let i = ((y * w + x) * 4) as usize;
            canvas[i] = (bg[2] as f32 * a).round() as u8;
            canvas[i + 1] = (bg[1] as f32 * a).round() as u8;
            canvas[i + 2] = (bg[0] as f32 * a).round() as u8;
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
    let p = palette();
    let fg = resolve_rgb(st.color, &p);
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
                    let src = fg[2 - ch] as f32;
                    canvas[idx + ch] = (src * c + dst * (1.0 - c)).clamp(0.0, 255.0) as u8;
                }
                let da = canvas[idx + 3] as f32 / 255.0;
                let oa = c + da * (1.0 - c);
                canvas[idx + 3] = (oa * 255.0).round().clamp(0.0, 255.0) as u8;
                if false {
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
    if c >= 1.0 {
        canvas[i..i+4].copy_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
        return;
    }
    for k in 0..3 {
        let dst = canvas[i + k] as f32;
        canvas[i + k] = (rgb[2 - k] as f32 * c + dst * (1.0 - c)) as u8;
    }
    let da = canvas[i + 3] as f32 / 255.0;
    canvas[i + 3] = ((c + da * (1.0 - c)) * 255.0).round().clamp(0.0, 255.0) as u8;
}

fn blend(canvas: &mut [u8], w: u32, h: u32, x: i32, y: i32, rgb: [u8; 3], cov: f32) {
    blend_px(canvas, w, h, x, y, rgb, cov);
}

/// Paint a second look of a control and keep it only where `mask` says so.
/// `rect` (device px) bounds everything `top` touches. Text and icons change
/// colour exactly along the moving edge, because both looks are fully drawn.
pub fn reveal(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    rect: [f32; 4],
    mask: impl Fn(f32, f32) -> f32,
    top: impl FnOnce(&mut [u8]),
) {
    let x0 = (rect[0].floor() as i32).clamp(0, w as i32) as usize;
    let y0 = (rect[1].floor() as i32).clamp(0, h as i32) as usize;
    let x1 = ((rect[0] + rect[2]).ceil() as i32).clamp(x0 as i32, w as i32) as usize;
    let y1 = ((rect[1] + rect[3]).ceil() as i32).clamp(y0 as i32, h as i32) as usize;
    let (row, stride) = ((x1 - x0) * 4, w as usize * 4);
    let mut under = Vec::with_capacity(row * (y1 - y0));
    for y in y0..y1 {
        under.extend_from_slice(&canvas[y * stride + x0 * 4..][..row]);
    }
    top(canvas);
    for y in y0..y1 {
        let line = &mut canvas[y * stride + x0 * 4..][..row];
        let below = &under[(y - y0) * row..][..row];
        for (i, (px, old)) in line.chunks_exact_mut(4).zip(below.chunks_exact(4)).enumerate() {
            let keep = (mask((x0 + i) as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0) * 256.0) as i32;
            if keep >= 256 {
                continue;
            }
            for k in 0..4 {
                px[k] = (old[k] as i32 + (((px[k] as i32 - old[k] as i32) * keep) >> 8)) as u8;
            }
        }
    }
}

/// Mask for `reveal`: colour spreading from `from` until it covers `rect`.
/// The edge ripples while it travels and is gone at both ends.
pub fn flood(rect: [f32; 4], from: (f32, f32), t: f32, s: f32) -> impl Fn(f32, f32) -> f32 {
    let far = |a: f32, lo: f32, len: f32| (a - lo).max(lo + len - a);
    let reach = far(from.0, rect[0], rect[2]).hypot(far(from.1, rect[1], rect[3])) + 6.0 * s;
    let r = reach * t;
    let wave = 5.0 * s * (4.0 * t * (1.0 - t)).clamp(0.0, 1.0);
    move |x, y| {
        let (dx, dy) = (x - from.0, y - from.1);
        let d = dx.hypot(dy);
        if (d - r).abs() > wave + 1.0 {
            return if d < r { 1.0 } else { 0.0 };
        }
        let a = dy.atan2(dx);
        r + wave * (0.6 * (5.0 * a + 9.0 * t).sin() + 0.4 * (3.0 * a - 6.0 * t).sin()) - d + 0.5
    }
}

/// A disc with a scalloped edge: a circle at `depth` 0, a cookie at 1.
#[allow(clippy::too_many_arguments)]
pub fn cookie(canvas: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, r: f32, depth: f32, turn: f32, rgb: [u8; 3]) {
    if depth <= 0.01 {
        disc_raw(canvas, w, h, cx, cy, r, rgb);
        return;
    }
    let m = r + 1.0;
    for y in (cy - m).floor() as i32..(cy + m).ceil() as i32 {
        for x in (cx - m).floor() as i32..(cx + m).ceil() as i32 {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let d = dx.hypot(dy);
            let edge = if d < r * 0.8 {
                r
            } else {
                r * (1.0 - 0.06 * depth * (1.0 - (9.0 * (dy.atan2(dx) + turn)).cos()))
            };
            blend(canvas, w, h, x, y, rgb, (edge - d + 0.5).clamp(0.0, 1.0));
        }
    }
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
    fill_rr_alpha(canvas, w, h, x, y, rw, rh, radius, rgb, 1.0);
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
    let p = palette();
    let rgb = resolve_rgb(rgb, &p);
    let x0 = ((x - 1.0).floor() as i32).max(0);
    let x1 = ((x + rw + 1.0).ceil() as i32).min(w as i32);
    let y0 = ((y - 1.0).floor() as i32).max(0);
    let y1 = ((y + rh + 1.0).ceil() as i32).min(h as i32);
    // The flat centre of a card always has full shape coverage. Compute
    // the blend once for pixels over the common opaque panel background.
    let left = (x + radius.max(0.0)).ceil() as i32;
    let right = (x + rw - radius.max(0.0)).floor() as i32;
    let bg = [p.background[2], p.background[1], p.background[0], 255];
    let mut solid = bg;
    blend_px(&mut solid, 1, 1, 0, 0, rgb, alpha);
    for py in y0..y1 {
        let start = left.max(x0);
        let end = right.min(x1);
        let inner = start < end && py as f32 >= y && (py + 1) as f32 <= y + rh;
        let (a, b) = if inner { (start, end) } else { (x1, x1) };
        for px in (x0..a).chain(b..x1) {
            let d = sdf(px as f32 + 0.5 - x, py as f32 + 0.5 - y, rw, rh, radius);
            blend(canvas, w, h, px, py, rgb, (0.5 - d).clamp(0.0, 1.0) * alpha);
        }
        if inner {
            let offset = (py as usize * w as usize + a as usize) * 4;
            let line = &mut canvas[offset..offset + (b - a) as usize * 4];
            for px in line.chunks_exact_mut(4) {
                if alpha >= 1.0 || px == bg {
                    px.copy_from_slice(&solid);
                } else {
                    blend_px(px, 1, 1, 0, 0, rgb, alpha);
                }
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
    let p = palette();
    let rgb = resolve_rgb(rgb, &p);
    let x0 = (x - 1.0).floor() as i32;
    let x1 = (x + rw + 1.0).ceil() as i32;
    let y0 = (y - 1.0).floor() as i32;
    let y1 = (y + rh + 1.0).ceil() as i32;
    let half = stroke_w * 0.5;
    let inset = radius.max(stroke_w + 1.0);
    let left = (x + inset).ceil() as i32;
    let right = (x + rw - inset).floor() as i32;
    for py in y0..y1 {
        let row = py as f32 + 0.5 - y;
        let skip = if left < right && row > stroke_w + 0.5 && row < rh - stroke_w - 0.5 {
            left..right
        } else {
            x1..x1
        };
        for px in (x0..skip.start).chain(skip.end..x1) {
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
    let p = palette();
    if p.is_obsidian {
        fill_rr(canvas, w, h, x, y, cw, ch, radius, p.selection);
    } else {
        fill_rr_alpha(canvas, w, h, x, y, cw, ch, radius, p.foreground, 0.085);
    }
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
    let p = palette();
    if p.is_obsidian {
        fill_rr(canvas, w, h, x, y, cw, ch, radius, p.well());
    } else {
        let a = if focused { 0.055 } else { 0.038 };
        fill_rr_alpha(canvas, w, h, x, y, cw, ch, radius, p.foreground, a);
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
    slider_bar_tinted(canvas, w, h, x, y, rw, rh, level, ink());
}

#[allow(clippy::too_many_arguments)]
pub fn slider_bar_tinted(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    x: f32,
    y: f32,
    rw: f32,
    rh: f32,
    level: f32,
    fill: [u8; 3],
) {
    let lv = level.clamp(0.0, 1.0);
    // Clean native capsule slider: smooth 6 px track + subtle circular thumb.
    let track_h = rh * 0.46;
    let ty = y + rh * 0.5;
    let track_y = ty - track_h * 0.5;
    let r = track_h * 0.5;
    let p = palette();
    fill_rr_alpha(canvas, w, h, x, track_y, rw, track_h, r, p.foreground, 0.13);
    let thumb_r = (rh * 0.5).min(rw * 0.5);
    let tx = (x + thumb_r + (rw - thumb_r * 2.0).max(0.0) * lv)
        .clamp(x + thumb_r, x + rw - thumb_r);
    let fill_w = (tx - x).clamp(0.0, rw);
    if fill_w > 0.5 {
        fill_rr(canvas, w, h, x, track_y, fill_w, track_h, r, fill);
    }
    disc_raw(canvas, w, h, tx, ty, thumb_r, p.foreground);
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
    scale: f32,
) -> f32 {
    let st = Style::new(T_MICRO * scale, INK2);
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
    scale: f32,
    _top: [u8; 3],
    _bot: [u8; 3],
    _ink: [u8; 3],
    _rim_rgb: [u8; 3],
    _rim_alpha: f32,
) -> f32 {
    let st = Style::new(T_CAPS * scale, INK3);
    text_mid_r(canvas, w, h, font, label, rx, cy, st)
}

/// Disabled: zero horizontal/vertical separator bars anywhere in the UI.
pub fn rule(_canvas: &mut [u8], _w: u32, _h: u32, _x: f32, _y: f32, _len: f32, _alpha: f32) {}

/// Filled circle.
/// Filled circle with exact unmapped RGB (for true color swatches).
pub fn disc_raw(canvas: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, r: f32, rgb: [u8; 3]) {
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

pub fn disc(canvas: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, r: f32, rgb: [u8; 3]) {
    let p = palette();
    let rgb = resolve_rgb(rgb, &p);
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
    let p = palette();
    let rgb = resolve_rgb(rgb, &p);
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
            let da = canvas[i + 3] as f32 / 255.0;
            canvas[i + 3] = ((c + da * (1.0 - c)) * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_spans_match_per_pixel_coverage() {
        let (w, h) = (48, 32);
        let p = palette();
        let bg = [p.background[2], p.background[1], p.background[0], 255];
        for (x, y, rw, rh, r) in [(2.0, 3.0, 38.0, 20.0, 4.0),
            (-1.5, 10.5, 50.0, 24.0, 16.0), (1.0, -0.5, 42.5, 5.5, 2.75)] {
            for alpha in [0.04, 0.5, 1.0] {
                let mut expected = bg.repeat((w * h) as usize);
                expected[1000..2200].fill(0);
                let mut actual = expected.clone();
                fill_rr_alpha(&mut actual, w, h, x, y, rw, rh, r, INK, alpha);
                for py in 0..h as i32 {
                    for px in 0..w as i32 {
                        let d = sdf(px as f32 + 0.5 - x, py as f32 + 0.5 - y, rw, rh, r);
                        blend_px(&mut expected, w, h, px, py, resolve_rgb(INK, &p),
                            (0.5 - d).clamp(0.0, 1.0) * alpha);
                    }
                }
                assert!(actual == expected, "card at {x},{y}, alpha {alpha}");
            }
        }
    }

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
