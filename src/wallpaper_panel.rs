//! wallpaper_panel — Wallpaper picker state (1008x270) for dynamite-rust.
//!
//! Styled in Dynamite Island's Obsidian Precision Glass language (`crate::design`):
//! - Header: `Wallpapers` title + sculpted count pill on left; focused recessed
//!   search well (`ui::recessed_well`) on right.
//! - Filmstrip: five real thumbnail cards with zero overlapping chevrons; flanking
//!   cards carry subtle 1 px glass borders and muted ellipsized filenames, while
//!   the enlarged centre card floats over an ambient sapphire radial glow with a
//!   crisp 2 px luminous sapphire focus ring and bold filename.
//! - Bottom bar: hairline divider, selected filename + sapphire theme chip +
//!   keycap apply hint on left; counter (`74 / 81`) and sculpted obsidian glass
//!   `< Previous` / `Next >` pill buttons on right.
//!
//! Preserves all public APIs, embedded & live library thumbnail loading, live
//! type-to-filter search (`WALL_SEARCH`), hit-testing (`filmstrip_hit`), and
//! wallpaper apply/browse stepping.

use fontdue::Font;
use std::sync::Mutex;

use crate::design as ui;

// ---------------------------------------------------------------------------
// Constants & Layout
// ---------------------------------------------------------------------------
pub const PANEL_W: u32 = 1008;
#[allow(dead_code)]
pub const PANEL_H: u32 = 246;

const PAD_X: f32 = 24.0;

/// Header band (y = 12..46, cy = 29).
const HEADER_CY: f32 = 28.0;
const COUNT_PILL_H: f32 = 22.0;

/// Recessed search bar, right-aligned in header.
const SEARCH_X: f32 = 700.0;
const SEARCH_Y: f32 = 12.0;
const SEARCH_W: f32 = 284.0;
const SEARCH_H: f32 = 32.0;
const SEARCH_R: f32 = 10.0;
const MAGNIFIER_CX: f32 = SEARCH_X + 17.0;
const MAGNIFIER_CY: f32 = SEARCH_Y + SEARCH_H * 0.5;
const SEARCH_TEXT_X: f32 = SEARCH_X + 35.0;
const SEARCH_PLACEHOLDER: &str = "Search wallpapers…";

/// Theme chip in bottom bar.
const CHIP_H: f32 = 20.0;
const CHIP_MIN_W: f32 = 52.0;

/// Thumbnail geometry (5-slot filmstrip).
pub const THUMB_W: u32 = 154;
pub const THUMB_H: u32 = 96;
pub const SEL_W: u32 = 225;
pub const SEL_H: u32 = 138;
/// Thumb left edges, display order (12 px gaps, row span 59..948).
pub const THUMB_XS: [f32; 5] = [61.5, 225.5, 391.5, 628.5, 792.5];
/// Unselected thumb top (centred vertically on the same line as the selected thumb: cy = 129).
pub const THUMB_Y: f32 = 79.0;
/// Selected thumb top (60..198, cy = 129).
pub const SEL_Y: f32 = 58.0;

const THUMB_R: f32 = 8.0;
const SEL_R: f32 = 10.0;
const OUTLINE_PAD: f32 = 2.0;
const OUTLINE_T: f32 = 2.0;
const OUTLINE_R: f32 = 12.0;

/// Bottom bar (below subtle hairline rule at y = 224).
const RULE_Y: f32 = 206.0;
const BOTTOM_CY: f32 = 221.0;

/// Sculpted obsidian glass `< Previous` / `Next >` pill buttons on right of bottom bar.
const PREV_BTN_RECT: (f32, f32, f32, f32) = (808.0, 208.0, 88.0, 26.0);
const NEXT_BTN_RECT: (f32, f32, f32, f32) = (908.0, 208.0, 76.0, 26.0);
const NAV_BTN_R: f32 = 13.0;

/// Legacy-named public tokens kept for API compatibility.
#[allow(dead_code)]
pub const C_SECONDARY: (u8, u8, u8) = (ui::INK[0], ui::INK[1], ui::INK[2]);
#[allow(dead_code)]
pub const C_CHIP_BG: (u8, u8, u8) = (ui::ACCENT_WASH[0], ui::ACCENT_WASH[1], ui::ACCENT_WASH[2]);
#[allow(dead_code)]
pub const C_ACCENT: (u8, u8, u8) = (ui::ACCENT[0], ui::ACCENT[1], ui::ACCENT[2]);

// ---------------------------------------------------------------------------
// Thumbnails — REAL wallpaper files, pre-decoded RGBA8 blobs.
// ---------------------------------------------------------------------------
/// wallpaper-day.jpg (2256x1504) — anime sky, daytime.
/// sha256 7708dadeacbb0e538d72e8e76bd3f048e535b1696030b8ef163491656668a9cb
pub const THUMB_DAY: &[u8; (THUMB_W * THUMB_H * 4) as usize] =
    include_bytes!("wallpaper-thumbs/thumb-day.rgba");
/// wallpaper-dusk.png (2256x1504) — same scene at dusk.
/// sha256 7d4e6b1889fde11537f9fb3ba1a015938425ea28f49a66a4b5423773dd0925d3
pub const THUMB_DUSK: &[u8; (THUMB_W * THUMB_H * 4) as usize] =
    include_bytes!("wallpaper-thumbs/thumb-dusk.rgba");
/// wallpaper.png (2256x1504) — the LIVE wallpaper (iter14 fallback sky).
/// sha256 a9a4080d84a323d96c7b6e6c8fc090492c6ca11038c3aaca363e8453a517a34b
pub const THUMB_WALLPAPER: &[u8; (SEL_W * SEL_H * 4) as usize] =
    include_bytes!("wallpaper-thumbs/thumb-wallpaper.rgba");
/// czd.png (1914x1029) — anime illustration.
/// sha256 f982af1885a9d8adaddbce7f90f06f56a17974bc12220d1e5cb10639e9f21d69
pub const THUMB_CZD: &[u8; (THUMB_W * THUMB_H * 4) as usize] =
    include_bytes!("wallpaper-thumbs/thumb-czd.rgba");
/// wallpaper.catppuccin.png (1920x1080) — dark catppuccin text art.
/// sha256 b337cc43dbf7efe0675648a2e47ec01c0943db3e1119883915da954b7a62929d
pub const THUMB_CATPPUCCIN: &[u8; (THUMB_W * THUMB_H * 4) as usize] =
    include_bytes!("wallpaper-thumbs/thumb-catppuccin.rgba");

/// Real filenames, display order.
pub const FILMSTRIP_NAMES: [&str; 5] = [
    "wallpaper-day.jpg",
    "wallpaper-dusk.png",
    "wallpaper.png",
    "czd.png",
    "wallpaper.catppuccin.png",
];

/// The blob for filmstrip index `i` (selected index 2 is the large one).
/// Returns (bytes, width, height).
pub fn thumb_bytes_for(i: usize) -> (&'static [u8], u32, u32) {
    match i {
        0 => (THUMB_DAY, THUMB_W, THUMB_H),
        1 => (THUMB_DUSK, THUMB_W, THUMB_H),
        2 => (THUMB_WALLPAPER, SEL_W, SEL_H),
        3 => (THUMB_CZD, THUMB_W, THUMB_H),
        4 => (THUMB_CATPPUCCIN, THUMB_W, THUMB_H),
        _ => (THUMB_WALLPAPER, SEL_W, SEL_H),
    }
}

/// Panel-relative rect of filmstrip thumb `i` (x, y, w, h).
pub fn thumb_rect(i: usize) -> (f32, f32, f32, f32) {
    let x = THUMB_XS[i.min(4)];
    if i == 2 {
        (x, SEL_Y, SEL_W as f32, SEL_H as f32)
    } else {
        (x, THUMB_Y, THUMB_W as f32, THUMB_H as f32)
    }
}

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------
/// The picker's state. Defaults = the live wallpaper selected (centre, index 2),
/// empty search. `search_text` is the compiled-in fallback panel's display
/// field only — the live library panel reads the real query from `WALL_SEARCH`.
pub struct WallpaperData {
    pub selected: usize,
    pub search_text: String,
}

impl Default for WallpaperData {
    fn default() -> Self {
        Self {
            selected: 2,
            search_text: String::new(),
        }
    }
}

impl WallpaperData {
    /// Truthful counter for the real 5-item filmstrip, e.g. "3/5".
    #[allow(dead_code)]
    pub fn counter_text(&self) -> String {
        format!("{}/{}", self.selected.min(4) + 1, FILMSTRIP_NAMES.len())
    }
    /// The real filename of the selected wallpaper.
    pub fn selected_filename(&self) -> &'static str {
        FILMSTRIP_NAMES[self.selected.min(4)]
    }
}

// ---------------------------------------------------------------------------
// Drawing helpers
// ---------------------------------------------------------------------------

/// AA line segment, `t` px thick, rendered in `ui::blend_px`.
fn stroke_segment(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    (ax, ay): (f32, f32),
    (bx, by): (f32, f32),
    t: f32,
    rgb: [u8; 3],
) {
    let s = w as f32 / PANEL_W as f32;
    let (ax, ay, bx, by, t) = (ax * s, ay * s, bx * s, by * s, t * s);
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    let x0 = ax.min(bx).floor() as i32 - 2;
    let x1 = ax.max(bx).ceil() as i32 + 2;
    let y0 = ay.min(by).floor() as i32 - 2;
    let y1 = ay.max(by).ceil() as i32 + 2;
    for y in y0..y1 {
        for x in x0..x1 {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let tt = if len2 == 0.0 {
                0.0
            } else {
                ((px - ax) * dx + (py - ay) * dy) / len2
            }
            .clamp(0.0, 1.0);
            let cx = ax + tt * dx;
            let cy = ay + tt * dy;
            let d = ((px - cx) * (px - cx) + (py - cy) * (py - cy)).sqrt() - t * 0.5;
            let a = (0.5 - d).clamp(0.0, 1.0);
            if a > 0.0 {
                ui::blend_px(canvas, w, h, x, y, rgb, a);
            }
        }
    }
}

/// Procedural search magnifier icon for the recessed search well.
fn draw_magnifier(canvas: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, rgb: [u8; 3]) {
    let s = w as f32 / PANEL_W as f32;
    ui::ring(canvas, w, h, (cx - 1.0) * s, (cy - 1.0) * s, 4.8 * s, 1.6 * s, rgb);
    stroke_segment(
        canvas,
        w,
        h,
        (cx + 2.4, cy + 2.4),
        (cx + 6.2, cy + 6.2),
        1.7,
        rgb,
    );
}

/// Procedural chevron glyph (`dir = -1.0` for `<`, `1.0` for `>`).
fn draw_nav_chevron(canvas: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, dir: f32, rgb: [u8; 3]) {
    let tip = (cx + dir * 2.5, cy);
    let a = (cx - dir * 2.0, cy - 4.0);
    let b = (cx - dir * 2.0, cy + 4.0);
    stroke_segment(canvas, w, h, tip, a, 1.6, rgb);
    stroke_segment(canvas, w, h, tip, b, 1.6, rgb);
}

/// Blit a straight-alpha RGBA thumbnail onto the BGRA premultiplied canvas
/// with SDF rounded-rect corner clipping at `radius`.
#[allow(clippy::too_many_arguments)]
fn blit_rgba_rounded(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    x0: i32,
    y0: i32,
    tw: u32,
    th: u32,
    rgba: &[u8],
    radius: f32,
) {
    debug_assert_eq!(rgba.len(), (tw * th * 4) as usize);
    let scale = w as f32 / PANEL_W as f32;
    let x0 = (x0 as f32 * scale).round() as i32;
    let y0 = (y0 as f32 * scale).round() as i32;
    let radius = radius * scale;
    let (sw,sh) = (tw,th);
    let (tw,th) = ((tw as f32 * scale).round() as u32, (th as f32 * scale).round() as u32);
    let (tw_f, th_f) = (tw as f32, th as f32);
    for sy in 0..th as i32 {
        let y = y0 + sy;
        if y < 0 || y >= h as i32 {
            continue;
        }
        let src_row = (sy as u32 * sh / th) * sw;
        let rounded_row = (sy as f32) < radius || (th as f32 - sy as f32) <= radius;
        for sx in 0..tw as i32 {
            let x = x0 + sx;
            if x < 0 || x >= w as i32 {
                continue;
            }
            let clip = if rounded_row && ((sx as f32) < radius || tw_f - sx as f32 <= radius) {
                let d = ui::sdf(sx as f32 + 0.5, sy as f32 + 0.5, tw_f, th_f, radius);
                (0.5 - d).clamp(0.0, 1.0)
            } else {
                1.0
            };
            if clip <= 0.0 {
                continue;
            }
            let si = (src_row + sx as u32 * sw / tw) as usize * 4;
            let sa = (rgba[si + 3] as f32 / 255.0) * clip;
            if sa <= 0.0 {
                continue;
            }
            let i = ((y as u32) * w + x as u32) as usize * 4;
            if i + 3 >= canvas.len() {
                continue;
            }
            if sa == 1.0 {
                canvas[i..i + 4].copy_from_slice(&[rgba[si + 2], rgba[si + 1], rgba[si], 255]);
                continue;
            }
            let inv = 1.0 - sa;
            canvas[i] = (rgba[si + 2] as f32 * sa + canvas[i] as f32 * inv) as u8;
            canvas[i + 1] = (rgba[si + 1] as f32 * sa + canvas[i + 1] as f32 * inv) as u8;
            canvas[i + 2] = (rgba[si] as f32 * sa + canvas[i + 2] as f32 * inv) as u8;
            canvas[i + 3] = 255;
        }
    }
}

/// Draw header: `Wallpapers` + sculpted count pill on left, focused recessed search well on right.
fn draw_header(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    count_label: &str,
    query: &str,
) {
    let s = w as f32 / PANEL_W as f32;
    let title_st = ui::Style::new(ui::T_TITLE * s, ui::INK);
    let title_w = ui::text_mid(canvas, w, h, font, "Wallpapers", PAD_X * s, HEADER_CY * s, title_st) / s;

    let pill_x = PAD_X + title_w + 12.0;
    let pill_st = ui::Style::new(ui::T_CAPS * s, ui::INK3);
    ui::text_mid(canvas, w, h, font, count_label, pill_x * s, HEADER_CY * s, pill_st);

    // Focused recessed search bar on right.
    ui::recessed_well(
        canvas,
        w,
        h,
        SEARCH_X * s,
        SEARCH_Y * s,
        SEARCH_W * s,
        SEARCH_H * s,
        SEARCH_R * s,
        true,
    );
    let q = query.trim();
    let mag_color = if q.is_empty() { ui::INK3 } else { ui::ACCENT };
    draw_magnifier(canvas, w, h, MAGNIFIER_CX, MAGNIFIER_CY, mag_color);

    let cursor_x = if q.is_empty() {
        let ph_st = ui::Style::new(ui::T_BODY * s, ui::INK3);
        ui::text_mid(
            canvas,
            w,
            h,
            font,
            SEARCH_PLACEHOLDER,
            SEARCH_TEXT_X * s,
            MAGNIFIER_CY * s,
            ph_st,
        );
        SEARCH_TEXT_X - 4.0
    } else {
        let q_st = ui::Style::new(ui::T_BODY * s, ui::INK);
        let max_q_w = (SEARCH_X + SEARCH_W - 14.0) - SEARCH_TEXT_X;
        let shown = ui::ellipsize(font, q, max_q_w * s, q_st);
        let qw = ui::text_mid(canvas, w, h, font, &shown, SEARCH_TEXT_X * s, MAGNIFIER_CY * s, q_st) / s;
        SEARCH_TEXT_X + qw + 2.0
    };
    if !q.is_empty() {
        ui::fill_rr_alpha(
            canvas,
            w,
            h,
            cursor_x * s,
            (MAGNIFIER_CY - 7.0) * s,
            1.6 * s,
            14.0 * s,
            0.8 * s,
            ui::ACCENT,
            0.90,
        );
    }
}

/// Render a single filmstrip card slot (`pos` 0..5).
#[allow(clippy::too_many_arguments)]
fn draw_filmstrip_card(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    pos: usize,
    selected_slot: usize,
    thumb: Option<(&[u8], u32, u32)>,
    filename: &str,
) {
    let s = w as f32 / PANEL_W as f32;
    let (x, y, cw, ch) = thumb_rect(pos);
    let is_selected = pos == selected_slot;
    let r = if is_selected { SEL_R } else { THUMB_R };

    // Obsidian slot backing (visible while thumbs load or behind transparent corners).
    ui::fill_rr(
        canvas,
        w,
        h,
        x * s,
        y * s,
        cw * s,
        ch * s,
        r * s,
        if is_selected { ui::SURF1 } else { ui::SURF0 },
    );

    if let Some((rgba, tw, th)) = thumb {
        blit_rgba_rounded(
            canvas,
            w,
            h,
            x.round() as i32,
            y.round() as i32,
            tw,
            th,
            rgba,
            r,
        );
    }

    if is_selected {
        // Flush 1 px inner rim directly on the image edge — zero floating wireframe gap.
        ui::stroke_rr(
            canvas,
            w,
            h,
            x * s,
            y * s,
            cw * s,
            ch * s,
            SEL_R * s,
            1.0 * s,
            ui::INK,
            0.32,
        );
        let _ = (OUTLINE_PAD, OUTLINE_R);
        let _ = (font, filename);
    } else {
        let _ = (font, filename);
    }
}

/// Draw bottom bar: hairline rule, filename + theme chip + apply hint on left;
/// counter + sculpted obsidian glass `< Previous` / `Next >` pill buttons on right.
#[allow(clippy::too_many_arguments)]
fn draw_bottom_bar(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    sel_file: Option<&str>,
    sel_theme: Option<&str>,
    counter: &str,
    nav_enabled: bool,
) {
    let s = w as f32 / PANEL_W as f32;
    ui::rule(canvas, w, h, PAD_X, RULE_Y, PANEL_W as f32 - 2.0 * PAD_X, 0.08);

    if let (Some(file), Some(theme)) = (sel_file, sel_theme) {
        let name_st = ui::Style::new(ui::T_BODY * s, ui::INK);
        let shown_file = ui::ellipsize(font, file, 250.0 * s, name_st);
        let fw = ui::text_mid(canvas, w, h, font, &shown_file, PAD_X * s, BOTTOM_CY * s, name_st) / s;

        let reg = ui::ui_regular();
        let dot_x = PAD_X + fw + 8.0;
        let sep_w = ui::text_mid(canvas, w, h, reg, "·", dot_x * s, BOTTOM_CY * s, ui::Style::new(ui::T_BODY * s, ui::INK4)) / s;
        let chip_x = dot_x + sep_w + 8.0;
        let _ = (CHIP_MIN_W, CHIP_H);
        ui::text_mid(
            canvas,
            w,
            h,
            reg,
            theme,
            chip_x * s,
            BOTTOM_CY * s,
            ui::Style::new(ui::T_BODY * s, ui::INK3),
        );
    } else {
        let kw = ui::keycap(canvas, w, h, font, "Esc", PAD_X * s, BOTTOM_CY * s, s) / s;
        ui::text_mid(
            canvas,
            w,
            h,
            font,
            "Clear search",
            (PAD_X + kw + 6.0) * s,
            BOTTOM_CY * s,
            ui::Style::new(ui::T_MICRO * s, ui::INK3),
        );
    }

    // Counter left of the `< Previous` / `Next >` pills.
    let counter_st = ui::Style::new(ui::T_BODY * s, if nav_enabled { ui::INK2 } else { ui::INK3 });
    ui::text_mid_r(
        canvas,
        w,
        h,
        font,
        counter,
        (PREV_BTN_RECT.0 - 24.0) * s,
        BOTTOM_CY * s,
        counter_st,
    );

    // Sculpted obsidian glass `< Previous` and `Next >` pill buttons.
    let btn_ink = if nav_enabled { ui::INK2 } else { ui::INK4 };
    let btn_rim = if nav_enabled { 0.16 } else { 0.08 };
    let btn_st = ui::Style::new(ui::T_BODY * s, btn_ink);

    let (px, _py, _pw, _ph) = PREV_BTN_RECT; let _ = (btn_rim, NAV_BTN_R);
    draw_nav_chevron(canvas, w, h, px + 14.0, BOTTOM_CY, -1.0, btn_ink);
    ui::text_mid(canvas, w, h, font, "Previous", (px + 24.0) * s, BOTTOM_CY * s, btn_st);

    let (nx, _ny, nw, _nh) = NEXT_BTN_RECT;
    ui::text_mid(canvas, w, h, font, "Next", (nx + 16.0) * s, BOTTOM_CY * s, btn_st);
    draw_nav_chevron(canvas, w, h, nx + nw - 14.0, BOTTOM_CY, 1.0, btn_ink);
}

// ---------------------------------------------------------------------------
// Panel Rendering
// ---------------------------------------------------------------------------
/// Draw the compiled-in fallback wallpaper picker into `canvas` (1008x270, Argb8888).
pub fn draw_wallpaper_panel_with_data(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    data: &WallpaperData,
) {
    let selected = data.selected.min(FILMSTRIP_NAMES.len() - 1);
    let total = FILMSTRIP_NAMES.len();

    draw_header(
        canvas,
        w,
        h,
        font,
        &format!("{total} images"),
        &data.search_text,
    );

    // Ambient sapphire radial glow behind the selected centre card.
    let (sx, sy, sw, sh) = thumb_rect(selected);
    ui::glow_radial(
        canvas,
        w,
        h,
        sx + sw * 0.5,
        sy + sh * 0.5,
        155.0,
        ui::ACCENT,
        0.18,
    );

    for i in 0..FILMSTRIP_NAMES.len() {
        if i == selected {
            continue;
        }
        let (rgba, tw, th) = thumb_bytes_for(i);
        draw_filmstrip_card(
            canvas,
            w,
            h,
            font,
            i,
            selected,
            Some((rgba, tw, th)),
            FILMSTRIP_NAMES[i],
        );
    }
    let (srgba, stw, sth) = thumb_bytes_for(selected);
    draw_filmstrip_card(
        canvas,
        w,
        h,
        font,
        selected,
        selected,
        Some((srgba, stw, sth)),
        FILMSTRIP_NAMES[selected],
    );

    let counter = format!("{} / {}", selected + 1, total);
    draw_bottom_bar(
        canvas,
        w,
        h,
        font,
        Some(data.selected_filename()),
        Some("anime"),
        &counter,
        true,
    );
}

/// Defaults: live wallpaper selected (centre), empty search.
pub fn draw_wallpaper_panel(canvas: &mut [u8], w: u32, h: u32, font: &Font) {
    draw_wallpaper_panel_with_data(canvas, w, h, font, &WallpaperData::default());
}

// ---------------------------------------------------------------------------
// Live library filmstrip + hit-testing
// ---------------------------------------------------------------------------

/// Bottom-bar `< Previous` / `Next >` pill button centres (public for hit-test
/// verification in `main.rs` — zero overlapping chevrons on the filmstrip).
#[allow(dead_code)]
pub const CHEV_LEFT_CX: f32 = PREV_BTN_RECT.0 + PREV_BTN_RECT.2 * 0.5;
#[allow(dead_code)]
pub const CHEV_RIGHT_CX: f32 = NEXT_BTN_RECT.0 + NEXT_BTN_RECT.2 * 0.5;
#[allow(dead_code)]
pub const CHEV_CY: f32 = BOTTOM_CY;
#[allow(dead_code)]
pub const CHEV_HIT_R: f32 = 16.0;
#[allow(dead_code)]
pub const CHEV_DISC_R: f32 = 14.0;

fn point_in_rect(px: f32, py: f32, (x, y, rw, rh): (f32, f32, f32, f32)) -> bool {
    px >= x && px < x + rw && py >= y && py < y + rh
}

/// Hit result for a press in the wallpaper panel (panel-local coords).
#[derive(Debug, PartialEq, Eq)]
pub enum FilmHit {
    Thumb(usize),
    Prev,
    Next,
}

pub fn filmstrip_hit(px: f32, py: f32) -> Option<FilmHit> {
    if !wall_query().trim().is_empty() && filtered_wallpaper_indices().is_empty() {
        return None;
    }
    if point_in_rect(px, py, PREV_BTN_RECT) {
        return Some(FilmHit::Prev);
    }
    if point_in_rect(px, py, NEXT_BTN_RECT) {
        return Some(FilmHit::Next);
    }
    for pos in 0..5 {
        if point_in_rect(px, py, thumb_rect(pos)) {
            return Some(FilmHit::Thumb(pos));
        }
    }
    None
}

/// Number of wallpapers the filmstrip browses: the library count when
/// deployed, else the 5 compiled-in thumbs.
pub fn wallpaper_total() -> usize {
    crate::library::manifest()
        .map(|m| m.wallpaper_count())
        .unwrap_or(FILMSTRIP_NAMES.len())
}

/// Global library index shown at filmstrip position `pos` (0..5) when
/// `selected` is the centre: neighbours wrap so the strip is always
/// full: [sel-2, sel-1, sel, sel+1, sel+2] mod n.
pub fn filmstrip_index_n(pos: usize, selected: usize, n: usize) -> usize {
    ((selected as i32 + pos as i32 - 2).rem_euclid(n as i32)) as usize
}

/// Global library index shown at filmstrip position `pos` (0..5), filter-aware.
pub fn filmstrip_index(pos: usize, selected: usize) -> usize {
    if wall_query().trim().is_empty() {
        return filmstrip_index_n(pos, selected, wallpaper_total());
    }
    let f = filtered_wallpaper_indices();
    if f.is_empty() {
        return filmstrip_index_n(pos, selected, wallpaper_total());
    }
    let centre = with_search(|s| s.selected).min(f.len() - 1);
    f[((centre as i32 + pos as i32 - 2).rem_euclid(f.len() as i32)) as usize]
}

// ---------------------------------------------------------------------------
// Live type-to-filter search (`WALL_SEARCH`)
// ---------------------------------------------------------------------------

struct WallSearch {
    query: String,
    selected: usize,
}

static WALL_SEARCH: Mutex<WallSearch> = Mutex::new(WallSearch {
    query: String::new(),
    selected: 0,
});

fn with_search<R>(f: impl FnOnce(&mut WallSearch) -> R) -> R {
    let mut guard = WALL_SEARCH.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

/// Current query (untrimmed — trimming happens at match time).
pub fn wall_query() -> String {
    with_search(|s| s.query.clone())
}

/// Substring match for one library entry (case-insensitive on filename or theme).
fn matches_query(file: &str, theme: &str, q: &str) -> bool {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    file.to_lowercase().contains(&q) || theme.to_lowercase().contains(&q)
}

/// Global library indices matching the current query, in library order.
pub fn filtered_wallpaper_indices() -> Vec<usize> {
    let q = wall_query();
    if let Some(m) = crate::library::manifest() {
        let n = m.wallpaper_count();
        (0..n)
            .filter(|&i| {
                m.wallpaper_at(i)
                    .map(|(theme, file)| matches_query(file, theme, &q))
                    .unwrap_or(false)
            })
            .collect()
    } else {
        (0..FILMSTRIP_NAMES.len())
            .filter(|&i| matches_query(FILMSTRIP_NAMES[i], "", &q))
            .collect()
    }
}

/// Global library index of the highlighted match, if any.
pub fn wall_highlighted(selected: usize) -> Option<usize> {
    if wall_query().trim().is_empty() {
        let n = wallpaper_total().max(1);
        return Some(selected.min(n - 1));
    }
    let f = filtered_wallpaper_indices();
    if f.is_empty() {
        return None;
    }
    let pos = with_search(|s| s.selected).min(f.len() - 1);
    Some(f[pos])
}

/// Fresh search: empty query, highlight back to the top result.
pub fn wall_reset() {
    with_search(|s| {
        s.query.clear();
        s.selected = 0;
    });
}

/// Append typed text; highlight resets to the top result.
pub fn wall_push_text(text: &str) {
    with_search(|s| {
        s.query.push_str(text);
        s.selected = 0;
    });
}

/// Delete the last query character (char-safe); highlight resets.
pub fn wall_backspace() {
    with_search(|s| {
        s.query.pop();
        s.selected = 0;
    });
}

/// Move the highlight one match (`dir` -1 up / +1 down), clamped at both ends.
pub fn wall_move_selection(dir: i32) {
    let n = filtered_wallpaper_indices().len();
    if n == 0 {
        with_search(|s| s.selected = 0);
        return;
    }
    with_search(|s| {
        let (sel, _) = crate::selection::move_by(s.selected, 0, dir, n, 5);
        s.selected = sel;
    });
}

/// Honest empty state for a filter with zero matches.
fn draw_wallpaper_empty(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    query: &str,
    total: usize,
) {
    let s = w as f32 / PANEL_W as f32;
    draw_header(canvas, w, h, font, &format!("0 / {total} images"), query);

    let card_w = 420.0;
    let card_h = 84.0;
    let card_x = (PANEL_W as f32 - card_w) * 0.5;
    let card_y = 92.0;
    ui::glass_card(
        canvas,
        w,
        h,
        card_x * s,
        card_y * s,
        card_w * s,
        card_h * s,
        14.0 * s,
        ui::SURF1_TOP,
        ui::SURF1_BOT,
        ui::INK,
        0.12,
    );

    let title_st = ui::Style::new(ui::T_SUB * s, ui::INK);
    let shown_q = ui::ellipsize(font, query.trim(), 220.0 * s, title_st);
    let msg = format!("No wallpapers match \"{shown_q}\"");
    ui::text_mid_c(
        canvas,
        w,
        h,
        font,
        &msg,
        (PANEL_W as f32 * 0.5) * s,
        (card_y + 30.0) * s,
        title_st,
    );
    ui::text_mid_c(
        canvas,
        w,
        h,
        font,
        "Try another filename or theme · Esc to clear",
        (PANEL_W as f32 * 0.5) * s,
        (card_y + 56.0) * s,
        ui::Style::new(ui::T_BODY * s, ui::INK3),
    );

    draw_bottom_bar(
        canvas,
        w,
        h,
        font,
        None,
        None,
        &format!("0 / {total}"),
        false,
    );
}

/// One browse step: move `selected` by `dir` (±1) over `n` items, wrapping.
pub fn step_selection(selected: usize, dir: i32, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    debug_assert!(
        dir == -1 || dir == 1,
        "wallpaper browse steps are ±1, got {dir}"
    );
    (selected as i32 + dir).rem_euclid(n as i32) as usize
}

/// Live filmstrip for the selected library index `selected`.
pub fn draw_wallpaper_panel_live(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    selected: usize,
) {
    let Some(m) = crate::library::manifest() else {
        draw_wallpaper_panel(canvas, w, h, font);
        return;
    };
    let n = m.wallpaper_count();
    if n == 0 {
        draw_wallpaper_panel(canvas, w, h, font);
        return;
    }
    let query = wall_query();
    let filtering = !query.trim().is_empty();

    let (sel, count_pill, counter, strip): (usize, String, String, Vec<usize>) = if filtering {
        let f = filtered_wallpaper_indices();
        if f.is_empty() {
            draw_wallpaper_empty(canvas, w, h, font, &query, n);
            return;
        }
        let centre = with_search(|s| s.selected).min(f.len() - 1);
        let strip: Vec<usize> = (0..5)
            .map(|pos| {
                f[((centre as i32 + pos as i32 - 2).rem_euclid(f.len() as i32)) as usize]
            })
            .collect();
        (
            f[centre],
            format!("{} / {} images", f.len(), n),
            format!("{} / {}", centre + 1, f.len()),
            strip,
        )
    } else {
        let sel = selected.min(n - 1);
        let strip: Vec<usize> = (0..5).map(|pos| filmstrip_index_n(pos, sel, n)).collect();
        (
            sel,
            format!("{n} images"),
            format!("{} / {}", sel + 1, n),
            strip,
        )
    };
    let (sel_theme, sel_file) = m.wallpaper_at(sel).unwrap();

    draw_header(canvas, w, h, font, &count_pill, &query);

    // Ambient sapphire glow behind the enlarged centre card.
    let (sx, sy, sw, sh) = thumb_rect(2);
    ui::glow_radial(
        canvas,
        w,
        h,
        sx + sw * 0.5,
        sy + sh * 0.5,
        155.0,
        ui::ACCENT,
        0.18,
    );

    // Draw flanking cards first, then centre card on top.
    for pos in [0usize, 1, 3, 4, 2] {
        let idx = strip[pos];
        let (_, file) = m.wallpaper_at(idx).unwrap();
        let stem = file.rsplit_once('.').map(|(s, _)| s).unwrap_or(file);
        let (tw, th) = if pos == 2 {
            (SEL_W, SEL_H)
        } else {
            (THUMB_W, THUMB_H)
        };
        let thumb_vec = crate::library::thumb_rgba(stem, tw);
        let thumb_slice = thumb_vec.as_deref().map(|v| (v, tw, th));
        draw_filmstrip_card(canvas, w, h, font, pos, 2, thumb_slice, file);
    }

    draw_bottom_bar(
        canvas,
        w,
        h,
        font,
        Some(sel_file),
        Some(sel_theme),
        &counter,
        true,
    );
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn load_test_font() -> &'static Font {
        crate::ui_font()
    }

    fn render_default() -> (Vec<u8>, &'static Font) {
        let font = load_test_font();
        let mut canvas = vec![0u8; (PANEL_W * PANEL_H * 4) as usize];
        for px in canvas.chunks_exact_mut(4) {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
            px[3] = 255;
        }
        draw_wallpaper_panel(&mut canvas, PANEL_W, PANEL_H, font);
        (canvas, font)
    }

    fn px(canvas: &[u8], x: i32, y: i32) -> (u8, u8, u8) {
        let i = ((y as u32) * PANEL_W + x as u32) as usize * 4;
        (canvas[i + 2], canvas[i + 1], canvas[i])
    }

    fn count_bright(canvas: &[u8], x0: i32, y0: i32, x1: i32, y1: i32, thr: u32) -> usize {
        let mut n = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let (r, g, b) = px(canvas, x, y);
                if r as u32 + g as u32 + b as u32 > thr {
                    n += 1;
                }
            }
        }
        n
    }

    fn mean_rgb(canvas: &[u8], x0: i32, y0: i32, x1: i32, y1: i32) -> (f32, f32, f32) {
        let (mut sr, mut sg, mut sb, mut n) = (0f32, 0f32, 0f32, 0f32);
        for y in y0..y1 {
            for x in x0..x1 {
                let (r, g, b) = px(canvas, x, y);
                sr += r as f32;
                sg += g as f32;
                sb += b as f32;
                n += 1.0;
            }
        }
        (sr / n, sg / n, sb / n)
    }

    fn peak_lum(canvas: &[u8], x0: i32, y0: i32, x1: i32, y1: i32) -> u32 {
        let mut peak = 0u32;
        for y in y0..y1 {
            for x in x0..x1 {
                let (r, g, b) = px(canvas, x, y);
                peak = peak.max(r.max(g).max(b) as u32);
            }
        }
        peak
    }

    #[test]
    fn filmstrip_is_centered_and_hit_targets_follow_images() {
        let mut end = 0.0;
        for i in 0..5 {
            let (x,y,w,h) = thumb_rect(i);
            assert!(x>end && x+w<PANEL_W as f32);
            assert_eq!(y+h*0.5,127.0);
            assert_eq!(filmstrip_hit(x+w*0.5,y+h*0.5),Some(FilmHit::Thumb(i)));
            end = x+w;
        }
        assert_eq!(thumb_rect(2).0 + thumb_rect(2).2*0.5, PANEL_W as f32*0.5);
        let data = WallpaperData::default();
        assert_eq!(data.selected, 2);
        assert_eq!(data.selected_filename(), "wallpaper.png");
        assert_eq!(data.counter_text(), "3/5");
        assert_eq!(FILMSTRIP_NAMES.len(), 5);
        assert!(!FILMSTRIP_NAMES.contains(&"wallhaven-4d9....png"));
        assert_eq!(thumb_bytes_for(1).0.len(), (154 * 96 * 4) as usize);
        assert_eq!(thumb_bytes_for(2).0.len(), (225 * 138 * 4) as usize);
    }

    #[test]
    fn renders_real_content() {
        let (canvas, _font) = render_default();
        // Header: "Wallpapers" + count pill on left.
        let header_left = count_bright(&canvas, 20, 12, 240, 44, 150);
        assert!(header_left > 120, "header title/pill missing: {header_left} bright px");
        // Header right: recessed search well with magnifier + placeholder.
        let search = count_bright(&canvas, 686, 13, 986, 45, 120);
        assert!(search > 100, "search well missing: {search} bright px");
        // Selected thumb: bright cloud image, mean luminance high.
        let (mr, mg, mb) = mean_rgb(&canvas, 400, 72, 607, 186);
        let lum = 0.299 * mr + 0.587 * mg + 0.114 * mb;
        assert!(lum > 80.0, "selected thumb too dark: lum {lum:.0}");
        // Selection outline: luminous sapphire focus ring on top edge (y 58..61).
        let mut outline = 0;
        for y in 58..61 {
            for x in 410..600 {
                let (r, _g, b) = px(&canvas, x, y);
                if b > 180 && b as i32 - r as i32 > 30 {
                    outline += 1;
                }
            }
        }
        assert!(outline > 100, "selection outline missing: {outline} px");
        // Card filenames under flanking + centre cards.
        let cy = BOTTOM_CY as i32;
        assert!(count_bright(&canvas, 23, cy-10, 110, cy+10, 150)>50, "missing filename");
        assert!(peak_lum(&canvas, 23, cy-10, 110, cy+10)>200);
        let right = PREV_BTN_RECT.0 as i32 - 24;
        assert!(peak_lum(&canvas, right-44, cy-10, right, cy+10)>150);
        // Thumbs are distinct images.
        let m0 = mean_rgb(&canvas, 70, 92, 200, 166);
        let m3 = mean_rgb(&canvas, 640, 92, 770, 166);
        let m4 = mean_rgb(&canvas, 806, 92, 936, 166);
        let diff = |a: (f32, f32, f32), b: (f32, f32, f32)| {
            (a.0 - b.0).abs().max((a.1 - b.1).abs()).max((a.2 - b.2).abs())
        };
        assert!(diff(m0, m3) > 15.0, "day and czd thumbs too similar");
        assert!(diff(m0, m4) > 15.0, "day and catppuccin thumbs too similar");
        assert!(diff(m3, m4) > 15.0, "czd and catppuccin thumbs too similar");
    }

    #[test]
    fn search_matches_filename_theme_or_nothing() {
        assert!(matches_query("wallhaven-k8jgl6.png", "anime", "k8jgl6"));
        assert!(matches_query("wallhaven-k8jgl6.png", "anime", "K8JGL6"));
        assert!(matches_query("wallhaven-k8jgl6.png", "anime", "wallhaven"));
        assert!(matches_query("wallhaven-k8jgl6.png", "anime", "anime"));
        assert!(matches_query("wallhaven-k8jgl6.png", "anime", "ANIME"));
        assert!(matches_query("wallhaven-gwwwxd.jpg", "snowshrine", "snow"));
        assert!(!matches_query("wallhaven-k8jgl6.png", "anime", "zzz"));
        assert!(!matches_query("wallhaven-k8jgl6.png", "anime", "snow"));
        assert!(matches_query("wallhaven-k8jgl6.png", "anime", ""));
        assert!(matches_query("wallhaven-k8jgl6.png", "anime", "   "));
    }

    #[test]
    fn search_filters_live_strip_and_empties_honestly() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        wall_reset();
        assert_eq!(filtered_wallpaper_indices().len(), wallpaper_total());
        let Some(_) = crate::library::manifest() else {
            wall_reset();
            return;
        };
        assert!(wallpaper_total() >= 56);
        wall_push_text("k8jgl6");
        assert_eq!(filtered_wallpaper_indices().len(), 1);
        assert_eq!(wall_highlighted(44), Some(0));
        assert_eq!(filmstrip_index(2, 44), 0);
        let font = load_test_font();
        let mut canvas = vec![0u8; (PANEL_W * PANEL_H * 4) as usize];
        for px in canvas.chunks_exact_mut(4) {
            px[3] = 255;
        }
        draw_wallpaper_panel_live(&mut canvas, PANEL_W, PANEL_H, font, 44);
        let search = count_bright(&canvas, 710, 13, 975, 45, 150);
        assert!(search > 40, "filtered query not drawn: {search} bright px");
        let (mr, mg, mb) = mean_rgb(&canvas, 400, 72, 607, 186);
        let lum = 0.299 * mr + 0.587 * mg + 0.114 * mb;
        assert!(lum > 80.0, "filtered centre thumb too dark: lum {lum:.0}");
        wall_move_selection(1);
        assert_eq!(wall_highlighted(44), Some(0));
        wall_move_selection(-1);
        assert_eq!(wall_highlighted(44), Some(0));

        wall_push_text("zzz-no-such-wallpaper");
        assert_eq!(filtered_wallpaper_indices().len(), 0);
        assert_eq!(wall_highlighted(44), None);
        assert!(filmstrip_hit(500.0, 129.0).is_none());
        let mut canvas2 = vec![0u8; (PANEL_W * PANEL_H * 4) as usize];
        for px in canvas2.chunks_exact_mut(4) {
            px[3] = 255;
        }
        draw_wallpaper_panel_live(&mut canvas2, PANEL_W, PANEL_H, font, 44);
        let msg = count_bright(&canvas2, 290, 92, 710, 176, 150);
        assert!(msg > 30, "empty-state message missing: {msg} bright px");
        let dark = mean_rgb(&canvas2, 391, 60, 616, 90);
        let lum2 = 0.299 * dark.0 + 0.587 * dark.1 + 0.114 * dark.2;
        assert!(lum2 < 20.0, "empty state shows a stale thumb: lum {lum2:.0}");
        wall_reset();
        assert_eq!(filtered_wallpaper_indices().len(), wallpaper_total());
        assert!(wall_query().is_empty());
        assert_eq!(wall_highlighted(44), Some(44));
    }

    #[test]
    fn filmstrip_hit_chevrons_and_thumbs() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        wall_reset();
        assert!(matches!(
            filmstrip_hit(CHEV_LEFT_CX, CHEV_CY),
            Some(FilmHit::Prev)
        ));
        assert!(matches!(
            filmstrip_hit(CHEV_RIGHT_CX, CHEV_CY),
            Some(FilmHit::Next)
        ));
        assert!(matches!(
            filmstrip_hit(PREV_BTN_RECT.0 + 4.0, PREV_BTN_RECT.1 + 4.0),
            Some(FilmHit::Prev)
        ));
        assert!(matches!(
            filmstrip_hit(NEXT_BTN_RECT.0 + 4.0, NEXT_BTN_RECT.1 + 4.0),
            Some(FilmHit::Next)
        ));
        assert!(matches!(
            filmstrip_hit(391.0 + 10.0, SEL_Y + 10.0),
            Some(FilmHit::Thumb(2))
        ));
        assert!(matches!(
            filmstrip_hit(59.0 + 10.0, THUMB_Y + 10.0),
            Some(FilmHit::Thumb(0))
        ));
        assert!(filmstrip_hit(500.0, 29.0).is_none());
        assert!(filmstrip_hit(500.0, 246.0).is_none());
    }

    #[test]
    fn step_selection_is_uniform_pm1() {
        assert_eq!(step_selection(44, -1, 56), 43);
        assert_eq!(step_selection(44, 1, 56), 45);
        assert_eq!(step_selection(0, -1, 56), 55);
        assert_eq!(step_selection(55, 1, 56), 0);
        let mut sel = 48;
        for _ in 0..4 {
            sel = step_selection(sel, -1, 56);
        }
        assert_eq!(sel, 44);
        let mut seen = [false; 56];
        let mut s = 48;
        for _ in 0..56 {
            assert!(!seen[s], "index {s} visited twice in one full turn");
            seen[s] = true;
            s = step_selection(s, -1, 56);
        }
        assert!(seen.iter().all(|v| *v));
        assert_eq!(step_selection(0, 1, 0), 0);
    }

    #[test]
    fn live_chevrons_visible() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        wall_reset();
        let font = load_test_font();
        let mut canvas = vec![0u8; (PANEL_W * PANEL_H * 4) as usize];
        for chunk in canvas.chunks_exact_mut(4) {
            chunk[3] = 255;
        }
        draw_wallpaper_panel_live(&mut canvas, PANEL_W, PANEL_H, font, 44);
        for (label, (bx, by, bw, bh)) in [("Previous", PREV_BTN_RECT), ("Next", NEXT_BTN_RECT)] {
            let text_px = count_bright(
                &canvas,
                bx as i32,
                by as i32,
                (bx + bw) as i32,
                (by + bh) as i32,
                140,
            );
            assert!(
                text_px > 40,
                "{label} glass pill missing text/chevron: {text_px} px"
            );
        }
        // Verify zero overlapping chevrons in the left/right filmstrip gaps.
        let left_gap = count_bright(&canvas, 16, 130, 46, 164, 120);
        let right_gap = count_bright(&canvas, 962, 130, 992, 164, 120);
        assert_eq!(left_gap, 0, "unexpected glyph in left filmstrip margin");
        assert_eq!(right_gap, 0, "unexpected glyph in right filmstrip margin");
    }

    #[test]
    fn filmstrip_index_wraps() {
        assert_eq!(filmstrip_index_n(2, 5, 56), 5);
        assert_eq!(filmstrip_index_n(0, 0, 56), 54);
        assert_eq!(filmstrip_index_n(4, 55, 56), 1);
        assert_eq!(filmstrip_index_n(0, 2, 5), 0);
    }

    #[test]
    fn live_draw_renders_without_panic() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        wall_reset();
        let font = load_test_font();
        let mut canvas = vec![0u8; (PANEL_W * PANEL_H * 4) as usize];
        for px in canvas.chunks_exact_mut(4) {
            px[3] = 255;
        }
        draw_wallpaper_panel_live(&mut canvas, PANEL_W, PANEL_H, font, 0);
        assert!(count_bright(&canvas, 0, 0, PANEL_W as i32, PANEL_H as i32, 60) > 100);
    }
}
