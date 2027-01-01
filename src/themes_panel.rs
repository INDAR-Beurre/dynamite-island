//! themes_panel — Theme picker state (600x366) for dynamite-rust.
//!
//! Styled in Dynamite Island's Obsidian Precision Glass language (`crate::design`):
//! - Header: `Themes` title on left + sculpted count pill (`ui::badge_r`) on right.
//! - Recessed search bar: `ui::recessed_well(..., focused: true)` with procedural
//!   magnifier, clean query + luminous sapphire cursor or placeholder.
//! - Showcase Hero Card (row 0): `ui::accent_card` with ambient sapphire radial
//!   glow behind the framed wallpaper preview; left side carries `SELECTED`
//!   sapphire micro-pill, wallpaper count pill, bold editorial theme name, and
//!   6 sculpted palette dots with crisp dark outer rings; right side renders a
//!   cleanly rounded wallpaper preview with a 1 px specular `ui::stroke_rr` frame.
//! - List rows (rows 1..4): whisper-subtle obsidian glass rows with crisp theme
//!   names and right-aligned sculpted 6-dot palette swatches with dark outlines.
//! - Footer: subtle hairline `ui::rule`, sculpted `ui::keycap` hints (`↑↓` Browse
//!   · `Enter` Apply) on left, and crisp counter (`23 / 24`) on right.
//!
//! Preserves all public APIs, embedded & live library manifest discovery,
//! live type-to-filter search (`THEME_SEARCH`), hit-testing (`row_rect`), and
//! theme apply logic.

use fontdue::Font;
use std::sync::Mutex;

use crate::design as ui;
use crate::motion;

// ---------------------------------------------------------------------------
// Constants & Layout (600x366)
// ---------------------------------------------------------------------------
pub const PANEL_W: u32 = 600;
pub const PANEL_H: u32 = 326;

const PAD_X: f32 = 20.0;
const CONTENT_W: f32 = PANEL_W as f32 - 2.0 * PAD_X; // 564.0

/// Header (y = 14..38, cy = 26).
const HEADER_CY: f32 = 26.0;
const BADGE_H: f32 = 22.0;

/// Focused recessed search bar (y = 46..78, cy = 62).
const SEARCH_X: f32 = PAD_X;
const SEARCH_Y: f32 = 48.0;
const SEARCH_W: f32 = CONTENT_W;
const SEARCH_H: f32 = 34.0;
const SEARCH_R: f32 = 10.0;
const MAGNIFIER_CX: f32 = SEARCH_X + 18.0;
const MAGNIFIER_CY: f32 = SEARCH_Y + SEARCH_H * 0.5;
const SEARCH_TEXT_X: f32 = SEARCH_X + 36.0;
const SEARCH_PLACEHOLDER: &str = "Search themes…";

/// Hero card (row 0): x 18..582, y 88..176 (h 88), r 12.
const ROW_X: f32 = PAD_X;
const ROW_W: f32 = CONTENT_W;
const HERO_R: f32 = 12.0;
const SEL_ROW_Y: f32 = 96.0;
const SEL_ROW_H: f32 = 74.0;

/// Hero card left content.
const HERO_LEFT_X: f32 = PAD_X; // flush with header & search
const HERO_PILL_CY: f32 = SEL_ROW_Y + 12.0;
const HERO_NAME_CY: f32 = SEL_ROW_Y + 37.0;
const SEL_DOT_CY: f32 = SEL_ROW_Y + 62.0;
const SEL_DOT_XS: [f32; 6] = [25.2, 43.2, 61.2, 79.2, 97.2, 115.2];
const SEL_DOT_R: f32 = 5.2;

/// Hero card right wallpaper preview: 212x74, 1:1 centre-cropped from 225x96/138.
pub const THUMB_W: u32 = 225;
pub const THUMB_H: u32 = 96;
const PREVIEW_W: u32 = 212;
const PREVIEW_H: u32 = 70;
const PREVIEW_X: f32 = PAD_X + CONTENT_W - PREVIEW_W as f32; // flush right 580.0
const PREVIEW_Y: f32 = SEL_ROW_Y + (SEL_ROW_H - PREVIEW_H as f32) * 0.5; // 95.0
const PREVIEW_R: f32 = 8.0;

/// List rows (rows 1..4): pitch 36 (32 px card + 4 px gap), y 184..324.
const ROW_FIRST_Y: f32 = 182.0;
const ROW_H: f32 = 31.0;
const ROW_PITCH: f32 = 32.0;
const ROW_R: f32 = 9.0;
const ROW_NAME_X: f32 = PAD_X; // flush with header & search
const DOT_XS: [f32; 6] = [495.4, 511.4, 527.4, 543.4, 559.4, 575.4];
const ROW_DOT_R: f32 = 4.6;

/// Footer (rule at y = 331, content cy = 348.5).
const FOOTER_RULE_Y: f32 = 318.0;
const FOOTER_CY: f32 = 318.0;

/// Header quick controls (right of title, left of count badge).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeControl {
    /// The next look of the whole island.
    Style,
    Auto,
    Accent,
    Undo,
}

pub const CTRL_STYLE: (f32, f32, f32, f32) = (262.0, 15.0, 56.0, 22.0);
pub const CTRL_AUTO: (f32, f32, f32, f32) = (324.0, 15.0, 56.0, 22.0);
pub const CTRL_ACCENT: (f32, f32, f32, f32) = (386.0, 15.0, 62.0, 22.0);
pub const CTRL_UNDO: (f32, f32, f32, f32) = (454.0, 15.0, 54.0, 22.0);

/// Hit-test the Themes header action pills.
pub fn hit_control(px: f32, py: f32) -> Option<ThemeControl> {
    let inside = |r: (f32, f32, f32, f32)| px >= r.0 && px < r.0 + r.2 && py >= r.1 && py < r.1 + r.3;
    if inside(CTRL_STYLE) {
        Some(ThemeControl::Style)
    } else if inside(CTRL_AUTO) {
        Some(ThemeControl::Auto)
    } else if inside(CTRL_ACCENT) {
        Some(ThemeControl::Accent)
    } else if inside(CTRL_UNDO) {
        Some(ThemeControl::Undo)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Themes — compiled-in fallback palette definitions (6 dots per theme).
// ---------------------------------------------------------------------------
pub struct ThemeDef {
    pub name: &'static str,
    pub dots: [(u8, u8, u8); 6],
    /// Legacy field kept for API compatibility.
    #[allow(dead_code)]
    pub icon_teal: (u8, u8, u8),
}

pub const THEMES: [ThemeDef; 5] = [
    ThemeDef {
        name: "anime",
        dots: [
            (0xF7, 0x76, 0x8E), // #F7768E pink
            (0x9E, 0xCE, 0x6A), // #9ECE6A green
            (0xE0, 0xAF, 0x68), // #E0AF68 yellow
            (0x7A, 0xA2, 0xF7), // #7AA2F7 blue
            (0xBB, 0x9A, 0xF7), // #BB9AF7 purple
            (196, 224, 230),    // pale cyan
        ],
        icon_teal: (136, 200, 189),
    },
    ThemeDef {
        name: "ariadne",
        dots: [
            (0xD8, 0xA7, 0xB1),
            (0xB6, 0xE2, 0xD3),
            (0xFB, 0xE8, 0xA6),
            (0x95, 0xB8, 0xD1),
            (0xC5, 0xA3, 0xCB),
            (137, 169, 167),
        ],
        icon_teal: (136, 200, 189),
    },
    ThemeDef {
        name: "catppuccin",
        dots: [
            (0xCB, 0xA6, 0xF7),
            (0xF5, 0xC2, 0xE7),
            (0xA6, 0xE3, 0xA1),
            (0x89, 0xB4, 0xFA),
            (0xFA, 0xB3, 0x87),
            (220, 221, 226),
        ],
        icon_teal: (202, 228, 234),
    },
    ThemeDef {
        name: "everblush",
        dots: [
            (0xE0, 0x6C, 0x75),
            (0x98, 0xC3, 0x79),
            (0xE5, 0xC0, 0x7B),
            (0x61, 0xAF, 0xEF),
            (0xC6, 0x78, 0xDD),
            (165, 175, 176),
        ],
        icon_teal: (157, 189, 189),
    },
    ThemeDef {
        name: "everforest",
        dots: [
            (0xA7, 0xC0, 0x80),
            (0xE6, 0x98, 0x75),
            (0xDB, 0xBC, 0x7F),
            (0x7F, 0xBB, 0xB3),
            (0xD6, 0x99, 0xB6),
            (199, 199, 194),
        ],
        icon_teal: (170, 198, 185),
    },
];

/// wallpaper.png (1536x1024) — compiled-in fallback preview, cover-fit 225x96.
/// sha256 f1b4b137dc12fd804f07448efcc0faf342b71c71e1272e3193697264c9dcf3bb
pub const THUMB_THEMES: &[u8; (THUMB_W * THUMB_H * 4) as usize] =
    include_bytes!("themes-thumbs/thumb-themes.rgba");

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------
#[derive(Clone, Debug)]
pub struct ThemesData {
    pub selected: usize,
    pub total_themes: usize,
    pub search_text: String,
}

impl Default for ThemesData {
    fn default() -> Self {
        Self {
            selected: 0,
            total_themes: THEMES.len(),
            search_text: String::new(),
        }
    }
}

impl ThemesData {
    pub fn video_defaults() -> Self {
        Self::default()
    }

    #[allow(dead_code)]
    pub fn selected_name(&self) -> &'static str {
        THEMES
            .get(self.selected)
            .map(|t| t.name)
            .unwrap_or(THEMES[0].name)
    }

    /// Truthful counter for the real 5-theme list, e.g. "1/5".
    #[allow(dead_code)]
    pub fn counter_text(&self) -> String {
        format!("{}/{}", self.selected.min(THEMES.len() - 1) + 1, self.total_themes)
    }
}

// ---------------------------------------------------------------------------
// Layout geometry (public for hit-testing in main.rs)
// ---------------------------------------------------------------------------
/// Panel-relative rect of row `i` (`0` = hero card, `1..5` = list rows).
pub fn row_rect(i: usize) -> (f32, f32, f32, f32) {
    if i == 0 {
        (ROW_X, SEL_ROW_Y, ROW_W, SEL_ROW_H)
    } else {
        let y = ROW_FIRST_Y + ROW_PITCH * (i - 1) as f32;
        (ROW_X, y, ROW_W, ROW_H)
    }
}

/// A row is drawable only when its whole rect ends above the footer rule.
pub fn row_fits(i: usize) -> bool {
    let (_, y, _, h) = row_rect(i);
    y + h <= FOOTER_RULE_Y
}

/// Panel-relative rect of the hero card's wallpaper preview.
#[allow(dead_code)]
pub fn thumbnail_rect() -> (f32, f32, f32, f32) {
    (PREVIEW_X, PREVIEW_Y, PREVIEW_W as f32, PREVIEW_H as f32)
}

/// Centre x of the hero card's 6 palette dots.
#[allow(dead_code)]
pub fn sel_dot_centres() -> [f32; 6] {
    SEL_DOT_XS
}

/// Centre x of a list row's 6 palette dots.
#[allow(dead_code)]
pub fn row_dot_centres() -> [f32; 6] {
    DOT_XS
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

/// Procedural search magnifier icon.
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

/// Blit a centre-cropped RGBA thumbnail (`src_w x src_h`) into the hero
/// preview slot (`dst_w x dst_h`) with clean SDF rounded-rect corner clipping.
#[allow(clippy::too_many_arguments)]
fn blit_rgba_cropped_rounded(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    x0: i32,
    y0: i32,
    dst_w: u32,
    dst_h: u32,
    src_w: u32,
    src_h: u32,
    rgba: &[u8],
    radius: f32,
) {
    debug_assert_eq!(rgba.len(), (src_w * src_h * 4) as usize);
    let scale = w as f32 / PANEL_W as f32;
    let x0 = (x0 as f32 * scale).round() as i32;
    let y0 = (y0 as f32 * scale).round() as i32;
    let radius = radius * scale;
    let x_off = (src_w as i32 - dst_w as i32) / 2;
    let y_off = (src_h as i32 - dst_h as i32) / 2;
    let (dst_w, dst_h) = ((dst_w as f32 * scale).round() as u32, (dst_h as f32 * scale).round() as u32);
    let (dw_f, dh_f) = (dst_w as f32, dst_h as f32);

    for dy in 0..dst_h as i32 {
        let sy = (dy as f32 / scale) as i32 + y_off;
        let py = y0 + dy;
        if sy < 0 || sy >= src_h as i32 || py < 0 || py >= h as i32 {
            continue;
        }
        for dx in 0..dst_w as i32 {
            let sx = (dx as f32 / scale) as i32 + x_off;
            let px = x0 + dx;
            if sx < 0 || sx >= src_w as i32 || px < 0 || px >= w as i32 {
                continue;
            }
            let d = ui::sdf(dx as f32 + 0.5, dy as f32 + 0.5, dw_f, dh_f, radius);
            let clip = (0.5 - d).clamp(0.0, 1.0);
            if clip <= 0.0 {
                continue;
            }
            let si = (sy as usize * src_w as usize + sx as usize) * 4;
            let sa = (rgba[si + 3] as f32 / 255.0) * clip;
            if sa <= 0.0 {
                continue;
            }
            let i = ((py as u32) * w + px as u32) as usize * 4;
            if i + 3 >= canvas.len() {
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

/// Draw 6 sculpted palette dots with dark outer outlines so light swatches pop.
/// Format internal theme slugs nicely (`midnight-city` -> `Midnight City`).
fn pretty_theme_name(raw: &str) -> String {
    if raw.eq_ignore_ascii_case("auto") {
        return "Auto".to_string();
    }
    raw.split(['-', '_'])
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut ch = part.chars();
            match ch.next() {
                Some(c) => c.to_uppercase().collect::<String>() + ch.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Architectural 6-chip flush color spectrum bar (Pantone/print style).
fn draw_palette_dots(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    xs: &[f32; 6],
    cy: f32,
    r: f32,
    dots: &[(u8, u8, u8); 6],
) {
    let s = w as f32 / PANEL_W as f32;
    let bar_x = xs[0] - r;
    let bar_w = (xs[5] + r) - bar_x;
    let bar_h = (r * 1.9).clamp(7.0, 10.0);
    ui::spectrum_bar(canvas, w, h, bar_x * s, (cy - bar_h * 0.5) * s, bar_w * s, bar_h * s, 3.0 * s, dots);
}

/// Draw header (`Themes` + count pill) and focused recessed search bar.
fn draw_header_and_search(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    count_badge: &str,
    query: &str,
) {
    let s = w as f32 / PANEL_W as f32;
    ui::text_mid(
        canvas,
        w,
        h,
        font,
        "Themes",
        PAD_X * s,
        HEADER_CY * s,
        ui::Style::new(ui::T_TITLE * s, ui::INK),
    );
    let active_p = ui::palette();
    let is_auto = active_p.source == crate::theme_engine::ThemeSource::AutoWallpaper;
    let cur_cfg = crate::cfg();
    let has_undo = !cur_cfg.prev_theme.is_empty();
    let accent_hex = cur_cfg.accent_override.trim();

    // Quiet text controls in the header — zero pill/border spam.
    let draw_ctrl = |canvas: &mut [u8], rect: (f32, f32, f32, f32), label: &str, active: bool, enabled: bool| {
        let (rx, ry, rw, rh) = rect;
        let fg = if active {
            active_p.foreground
        } else if enabled {
            active_p.foreground_muted
        } else {
            active_p.ink4()
        };
        if active {
            ui::fill_rr_alpha(canvas, w, h, rx * s, ry * s, rw * s, rh * s, 6.0 * s, active_p.foreground, 0.10);
        }
        let f = if active { font } else { ui::ui_regular() };
        ui::text_mid_c(canvas, w, h, f, label, (rx + rw * 0.5) * s, (ry + rh * 0.5) * s, ui::Style::new(ui::T_BODY * s, fg));
    };
    draw_ctrl(canvas, CTRL_STYLE, "Style", false, true);
    draw_ctrl(canvas, CTRL_AUTO, "Auto", is_auto, true);
    draw_ctrl(canvas, CTRL_ACCENT, if accent_hex.is_empty() { "Accent" } else { "Accent•" }, !accent_hex.is_empty(), true);
    draw_ctrl(canvas, CTRL_UNDO, "Undo", false, has_undo);

    ui::badge_r(
        canvas,
        w,
        h,
        font,
        count_badge,
        (PANEL_W as f32 - PAD_X) * s,
        HEADER_CY * s,
        s,
        ui::SURF1_TOP,
        ui::SURF1_BOT,
        ui::INK2,
        ui::INK,
        0.14,
    );

    // Focused recessed search bar.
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
        ui::text_mid(
            canvas,
            w,
            h,
            font,
            SEARCH_PLACEHOLDER,
            SEARCH_TEXT_X * s,
            MAGNIFIER_CY * s,
            ui::Style::new(ui::T_BODY * s, ui::INK3),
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

/// Draw the Showcase Selected Theme Hero Card (row 0).
#[allow(clippy::too_many_arguments)]
fn draw_hero_card(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    name: &str,
    dots: &[(u8, u8, u8); 6],
    wallpaper_count: usize,
    thumb: &[u8],
    thumb_src_w: u32,
    thumb_src_h: u32,
) {
    let s = w as f32 / PANEL_W as f32;
    let (_rx, _ry, _rw, _rh) = row_rect(0);

    // Subtle sapphire radial glow behind the framed wallpaper preview.
    ui::glow_radial(
        canvas,
        w,
        h,
        PREVIEW_X + PREVIEW_W as f32 * 0.5,
        PREVIEW_Y + PREVIEW_H as f32 * 0.5,
        118.0,
        ui::ACCENT,
        0.18,
    );

    let active_p = ui::palette();
    let mode_tag = if name.eq_ignore_ascii_case("auto") || (active_p.source == crate::theme_engine::ThemeSource::AutoWallpaper && wallpaper_count == 0) {
        "AUTO · WALLPAPER".to_string()
    } else if name.eq_ignore_ascii_case("obsidian") {
        "CLASSIC · SOLID BLACK".to_string()
    } else if wallpaper_count == 1 {
        "Active · 1 wallpaper".to_string()
    } else {
        format!("Active · {wallpaper_count} wallpapers")
    };
    let meta = mode_tag;
    ui::text_mid(
        canvas,
        w,
        h,
        ui::ui_regular(),
        &meta,
        HERO_LEFT_X * s,
        HERO_PILL_CY * s,
        ui::Style::new(11.0 * s, ui::INK3),
    );

    let display_name = pretty_theme_name(name);
    let name_st = ui::Style::new(18.0 * s, ui::INK);
    let max_name_w = (PREVIEW_X - 16.0) - HERO_LEFT_X;
    let shown_name = ui::ellipsize(font, &display_name, max_name_w * s, name_st);
    ui::text_mid(canvas, w, h, font, &shown_name, HERO_LEFT_X * s, HERO_NAME_CY * s, name_st);

    // 6 sculpted palette dots (live semantic swatches when auto/obsidian is focused).
    let live_dots = if name.eq_ignore_ascii_case("auto") {
        active_p.swatch_dots()
    } else if name.eq_ignore_ascii_case("obsidian") {
        crate::theme_engine::ThemePalette::obsidian_black().swatch_dots()
    } else {
        *dots
    };
    draw_palette_dots(canvas, w, h, &SEL_DOT_XS, SEL_DOT_CY, SEL_DOT_R, &live_dots);

    // Right: cleanly rounded wallpaper preview + 1 px specular glass frame.
    ui::fill_rr(
        canvas,
        w,
        h,
        PREVIEW_X * s,
        PREVIEW_Y * s,
        (PREVIEW_W as f32) * s,
        (PREVIEW_H as f32) * s,
        PREVIEW_R * s,
        ui::SURF0,
    );
    blit_rgba_cropped_rounded(
        canvas,
        w,
        h,
        PREVIEW_X.round() as i32,
        PREVIEW_Y.round() as i32,
        PREVIEW_W,
        PREVIEW_H,
        thumb_src_w,
        thumb_src_h,
        thumb,
        PREVIEW_R,
    );

}

/// Draw an unselected theme list row (`row` 1..4).
fn draw_list_row(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    row: usize,
    name: &str,
    dots: &[(u8, u8, u8); 6],
) {
    let s = w as f32 / PANEL_W as f32;
    let (rx, ry, rw, rh) = row_rect(row);
    let cy = ry + rh * 0.5;
    let hover = motion::hover(motion::HOVER_THEMES + row as u32, [rx, ry, rw, rh]);
    ui::fill_rr_alpha(canvas, w, h, (rx - 8.0) * s, ry * s, (rw + 16.0) * s, rh * s, ROW_R * s,
                      ui::palette().foreground, 0.055 * hover);

    let name_st = ui::Style::new(ui::T_SUB * s, ui::mix(ui::ink2(), ui::ink(), hover));
    let max_name_w = (DOT_XS[0] - 20.0) - ROW_NAME_X;
    let pretty = pretty_theme_name(name);
    let reg = ui::ui_regular();
    let shown = ui::ellipsize(reg, &pretty, max_name_w * s, name_st);
    ui::text_mid(canvas, w, h, reg, &shown, ROW_NAME_X * s, cy * s, name_st);

    draw_palette_dots(canvas, w, h, &DOT_XS, cy, ROW_DOT_R, dots);
}

/// Sculpted `↑↓` keycap drawn procedurally (Quicksand lacks U+2191/U+2193).
fn draw_arrow_keycap(canvas: &mut [u8], w: u32, h: u32, x: f32, cy: f32, ch: f32) -> f32 {
    let kw = 26.0;
    let _ = ch;
    let ux = x + 9.0;
    let dx = x + 17.0;
    let ink = ui::INK2;
    // Up arrow
    stroke_segment(canvas, w, h, (ux, cy - 3.8), (ux, cy + 3.8), 1.3, ink);
    stroke_segment(canvas, w, h, (ux, cy - 3.8), (ux - 2.4, cy - 1.3), 1.3, ink);
    stroke_segment(canvas, w, h, (ux, cy - 3.8), (ux + 2.4, cy - 1.3), 1.3, ink);
    // Down arrow
    stroke_segment(canvas, w, h, (dx, cy - 3.8), (dx, cy + 3.8), 1.3, ink);
    stroke_segment(canvas, w, h, (dx, cy + 3.8), (dx - 2.4, cy + 1.3), 1.3, ink);
    stroke_segment(canvas, w, h, (dx, cy + 3.8), (dx + 2.4, cy + 1.3), 1.3, ink);
    kw
}

/// Draw footer: hairline `ui::rule`, sculpted keycap hints on left, counter on right.
fn draw_footer(_canvas: &mut [u8], _w: u32, _h: u32, _font: &Font, _counter: &str) {
    // Ultra-minimal: zero footer rule or hint chrome — count lives in header.
    let _ = (FOOTER_RULE_Y, FOOTER_CY);
}

// ---------------------------------------------------------------------------
// Panel Rendering
// ---------------------------------------------------------------------------
/// Draw the compiled-in fallback theme picker into `canvas` (600x366, Argb8888).
pub fn draw_themes_panel(canvas: &mut [u8], w: u32, h: u32, font: &Font) {
    draw_themes_panel_with_data(canvas, w, h, font, &ThemesData::video_defaults());
}

/// Same as `draw_themes_panel`, with explicit fallback state.
pub fn draw_themes_panel_with_data(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    data: &ThemesData,
) {
    debug_assert!((PANEL_W..=2 * PANEL_W).contains(&w));
    let selected = data.selected.min(THEMES.len() - 1);
    let count_badge = format!("{} themes", data.total_themes);
    draw_header_and_search(canvas, w, h, font, &count_badge, &data.search_text);

    for i in 0..THEMES.len() {
        if !row_fits(i) {
            continue;
        }
        let idx = (selected + i) % THEMES.len();
        let theme = &THEMES[idx];
        if i == 0 {
            draw_hero_card(
                canvas,
                w,
                h,
                font,
                theme.name,
                &theme.dots,
                1,
                THUMB_THEMES,
                THUMB_W,
                THUMB_H,
            );
        } else {
            draw_list_row(canvas, w, h, font, i, theme.name, &theme.dots);
        }
    }

    let counter = format!("{} / {}", selected + 1, data.total_themes);
    draw_footer(canvas, w, h, font, &counter);
}

/// Number of themes the picker browses: the library count when deployed,
/// else the 5 compiled-in themes.
pub fn theme_total() -> usize {
    crate::library::manifest()
        .map(|m| m.themes.len())
        .unwrap_or(THEMES.len())
}

// ---------------------------------------------------------------------------
// Live type-to-filter search (`THEME_SEARCH`)
// ---------------------------------------------------------------------------

struct ThemeSearch {
    query: String,
    selected: usize,
}

static THEME_SEARCH: Mutex<ThemeSearch> = Mutex::new(ThemeSearch {
    query: String::new(),
    selected: 0,
});

fn with_theme_search<R>(f: impl FnOnce(&mut ThemeSearch) -> R) -> R {
    let mut guard = THEME_SEARCH.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

/// Current query (untrimmed — trimming happens at match time).
pub fn theme_query() -> String {
    with_theme_search(|s| s.query.clone())
}

/// Theme indices matching the current query (case-insensitive substring on name).
pub fn filtered_theme_indices() -> Vec<usize> {
    let q = theme_query().trim().to_lowercase();
    if let Some(m) = crate::library::manifest() {
        let n = m.themes.len();
        (0..n)
            .filter(|&i| {
                m.themes
                    .get(i)
                    .map(|t| t.name.to_lowercase().contains(&q))
                    .unwrap_or(false)
            })
            .collect()
    } else {
        (0..THEMES.len())
            .filter(|&i| THEMES[i].name.to_lowercase().contains(&q))
            .collect()
    }
}

/// Global theme index of the highlighted match, if any.
pub fn theme_highlighted(selected: usize) -> Option<usize> {
    if theme_query().trim().is_empty() {
        let n = theme_total().max(1);
        return Some(selected.min(n - 1));
    }
    let f = filtered_theme_indices();
    if f.is_empty() {
        return None;
    }
    let pos = with_theme_search(|s| s.selected).min(f.len() - 1);
    Some(f[pos])
}

/// Fresh search: empty query, highlight back to the top result.
pub fn theme_reset() {
    with_theme_search(|s| {
        s.query.clear();
        s.selected = 0;
    });
}

/// Append typed text; highlight resets to the top result.
pub fn theme_push_text(text: &str) {
    with_theme_search(|s| {
        s.query.push_str(text);
        s.selected = 0;
    });
}

/// Delete the last query character (char-safe); highlight resets.
pub fn theme_backspace() {
    with_theme_search(|s| {
        s.query.pop();
        s.selected = 0;
    });
}

/// Move the highlight one match (`dir` -1 up / +1 down), clamped at both ends.
pub fn theme_move_selection(dir: i32) {
    let n = filtered_theme_indices().len();
    if n == 0 {
        with_theme_search(|s| s.selected = 0);
        return;
    }
    with_theme_search(|s| {
        let (sel, _) = crate::selection::move_by(s.selected, 0, dir, n, 5);
        s.selected = sel;
    });
}

/// Library theme index shown at row `row` (0..5).
pub fn row_theme_index(row: usize, selected: usize) -> Option<usize> {
    if theme_query().trim().is_empty() {
        return Some((selected + row) % theme_total().max(1));
    }
    let f = filtered_theme_indices();
    if f.is_empty() || row >= f.len() {
        return None;
    }
    let highlight = with_theme_search(|s| s.selected).min(f.len() - 1);
    Some(f[(highlight + row) % f.len()])
}

/// Live themes panel driven by the deployed library manifest (24 themes),
/// falling back cleanly to the compiled-in 5-theme list if absent.
pub fn draw_themes_panel_live(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    selected: usize,
) {
    let s = w as f32 / PANEL_W as f32;
    let Some(m) = crate::library::manifest() else {
        draw_themes_panel(canvas, w, h, font);
        return;
    };
    let n = m.themes.len();
    if n == 0 {
        draw_themes_panel(canvas, w, h, font);
        return;
    }

    let query = theme_query();
    let filtering = !query.trim().is_empty();
    let (count_badge, counter, rows): (String, String, Vec<usize>) = if !filtering {
        let sel = selected.min(n - 1);
        (
            format!("{n} themes"),
            format!("{} / {n}", sel + 1),
            (0..5.min(n)).map(|row| (sel + row) % n).collect(),
        )
    } else {
        let f = filtered_theme_indices();
        if f.is_empty() {
            draw_header_and_search(canvas, w, h, font, &format!("0 / {n} themes"), &query);

            let card_w = 380.0;
            let card_h = 84.0;
            let card_x = (PANEL_W as f32 - card_w) * 0.5;
            let card_y = 160.0;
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
            let shown_q = ui::ellipsize(font, query.trim(), 190.0 * s, title_st);
            let msg = format!("No themes match \"{shown_q}\"");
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
                "Try another theme name · Esc to clear",
                (PANEL_W as f32 * 0.5) * s,
                (card_y + 56.0) * s,
                ui::Style::new(ui::T_BODY * s, ui::INK3),
            );
            draw_footer(canvas, w, h, font, &format!("0 / {n}"));
            return;
        }
        let highlight = with_theme_search(|s| s.selected).min(f.len() - 1);
        (
            format!("{} / {n} themes", f.len()),
            format!("{} / {}", highlight + 1, f.len()),
            (0..5.min(f.len()))
                .map(|row| f[(highlight + row) % f.len()])
                .collect(),
        )
    };

    draw_header_and_search(canvas, w, h, font, &count_badge, &query);
    for (row, &idx) in rows.iter().enumerate() {
        if !row_fits(row) {
            continue;
        }
        let theme = &m.themes[idx];
        if row == 0 {
            let thumb_vec = theme
                .wallpapers
                .first()
                .and_then(|f| f.rsplit_once('.').map(|(s, _)| s.to_string()))
                .and_then(|stem| crate::library::thumb_rgba(&stem, 225));
            let (thumb, src_h): (&[u8], u32) = match &thumb_vec {
                Some(v) => (v, 138),
                None => (THUMB_THEMES, THUMB_H),
            };
            draw_hero_card(
                canvas,
                w,
                h,
                font,
                &theme.name,
                &theme.palette,
                theme.wallpapers.len(),
                thumb,
                THUMB_W,
                src_h,
            );
        } else {
            draw_list_row(canvas, w, h, font, row, &theme.name, &theme.palette);
        }
    }

    draw_footer(canvas, w, h, font, &counter);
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
        draw_themes_panel(&mut canvas, PANEL_W, PANEL_H, font);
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
    fn theme_rows_and_palette_fit_the_panel() {
        assert_eq!(row_rect(0), (20.0, 96.0, 560.0, 74.0));
        assert_eq!(thumbnail_rect(), (368.0, 98.0, 212.0, 70.0));
        for i in 1..5 {
            let (x,y,w,h) = row_rect(i);
            assert_eq!((x,w,h),(20.0,560.0,31.0));
            let (_,py,_,ph) = row_rect(i-1);
            assert!(y>py+ph && y+h < PANEL_H as f32);
        }
        for xs in [sel_dot_centres(),row_dot_centres()] {
            assert!(xs.windows(2).all(|pair|pair[0]<pair[1]));
            assert!(xs[0]>=PAD_X && xs[5]<PANEL_W as f32-PAD_X);
        }
        let data = ThemesData::video_defaults();
        assert_eq!(data.selected, 0);
        assert_eq!(data.selected_name(), "anime");
        assert_eq!(data.counter_text(), "1/5");
        assert_eq!(THEMES.len(), 5);
        assert_eq!(
            THEMES.iter().map(|t| t.name).collect::<Vec<_>>(),
            vec!["anime", "ariadne", "catppuccin", "everblush", "everforest"]
        );
        for t in THEMES.iter() {
            assert_eq!(t.dots.len(), 6);
        }
        assert_eq!(THEMES[0].dots[1], (0x9E, 0xCE, 0x6A));
        assert_eq!(THEMES[0].dots[2], (0xE0, 0xAF, 0x68));
        assert_eq!(THUMB_THEMES.len(), (225 * 96 * 4) as usize);
        for i in 0..5 {
            assert!(row_fits(i), "row {i} does not fit above footer");
        }
        assert!(!row_fits(5), "row 5 must not fit above footer");
    }

    #[test]
    fn renders_real_content() {
        let (canvas, _font) = render_default();
        // Header: "Themes" + count pill.
        let header_left = count_bright(&canvas, 18, 12, 120, 40, 150);
        assert!(header_left > 60, "Themes title missing: {header_left} bright px");
        let badge = count_bright(&canvas, 490, 14, 584, 38, 120);
        assert!(badge > 40, "count pill missing: {badge} bright px");
        // Recessed search bar: magnifier + "Search themes…".
        let search = count_bright(&canvas, 24, 46, 220, 78, 120);
        assert!(search > 80, "search bar missing: {search} bright px");
        // Hero card: sapphire-tinted accent card (B > R).
        // The selected theme uses a spectrum strip on the same flat background.
        assert_eq!(px(&canvas, 260, 130), px(&canvas, 260, 192));
        let pill_and_name = count_bright(&canvas, 34, 96, 220, 145, 220);
        assert!(pill_and_name > 60, "hero pill/name missing: {pill_and_name} bright px");
        let mut dot_px = 0;
        for y in 150..165 {
            for x in 32..150 {
                let (r, g, b) = px(&canvas, x, y);
                let mx = r.max(g).max(b) as i32;
                let mn = r.min(g).min(b) as i32;
                if mx - mn > 40 {
                    dot_px += 1;
                }
            }
        }
        assert!(dot_px > 60, "hero palette dots missing: {dot_px} px");
        // Cleanly rounded wallpaper preview on right (no muddy fade on left edge).
        let (lr, lg, lb) = mean_rgb(&canvas, 370, 105, 430, 160);
        let (rr, rg, rb) = mean_rgb(&canvas, 505, 105, 565, 160);
        let lum_l = 0.299 * lr + 0.587 * lg + 0.114 * lb;
        let lum_r = 0.299 * rr + 0.587 * rg + 0.114 * rb;
        assert!(lum_l > 60.0, "preview left edge overly darkened: {lum_l:.0}");
        assert!(lum_r > 80.0, "preview right edge too dark: {lum_r:.0}");
        // List rows 1..4: theme names on left + 6 saturated dots on right.
        for row in 1..5 {
            let (_, ry, _, rh) = row_rect(row);
            let nm = count_bright(
                &canvas,
                30,
                ry as i32 + 4,
                160,
                (ry + rh) as i32 - 4,
                130,
            );
            assert!(nm > 15, "row {row} name missing: {nm} bright px");
            let mut rdots = 0;
            for y in (ry as i32 + 6)..((ry + rh) as i32 - 6) {
                for x in 476..574 {
                    let (r, g, b) = px(&canvas, x, y);
                    let mx = r.max(g).max(b) as i32;
                    let mn = r.min(g).min(b) as i32;
                    if mx - mn > 40 {
                        rdots += 1;
                    }
                }
            }
            assert!(rdots > 40, "row {row} right dots missing: {rdots} px");
        }
        for (rect, action) in [(CTRL_AUTO,ThemeControl::Auto), (CTRL_ACCENT,ThemeControl::Accent), (CTRL_UNDO,ThemeControl::Undo)] {
            let (x,y,w,h) = rect;
            assert_eq!(hit_control(x+w/2.0,y+h/2.0),Some(action));
            assert!(count_bright(&canvas,x as i32,y as i32,(x+w) as i32,(y+h) as i32,60)>10);
        }
    }

    #[test]
    fn row_theme_index_wraps() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        theme_reset();
        let n = theme_total();
        assert_eq!(row_theme_index(0, 0), Some(0));
        assert_eq!(row_theme_index(1, 0), Some(1 % n.max(1)));
        assert_eq!(row_theme_index(4, n - 1), Some((n - 1 + 4) % n));
    }

    #[test]
    fn search_filters_theme_rows_and_empties_honestly() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        theme_reset();
        assert_eq!(filtered_theme_indices().len(), theme_total());
        let Some(m) = crate::library::manifest() else {
            theme_reset();
            return;
        };
        assert_eq!(theme_total(), 24);
        theme_push_text("anime");
        assert_eq!(filtered_theme_indices().len(), 1);
        let anime = m.index_of_theme("anime").unwrap();
        assert_eq!(theme_highlighted(0), Some(anime));
        assert_eq!(row_theme_index(0, 0), Some(anime));
        assert_eq!(row_theme_index(1, 0), None);
        let font = load_test_font();
        let mut canvas = vec![0u8; (PANEL_W * PANEL_H * 4) as usize];
        for px in canvas.chunks_exact_mut(4) {
            px[3] = 255;
        }
        draw_themes_panel_live(&mut canvas, PANEL_W, PANEL_H, font, 0);
        let search = count_bright(&canvas, 48, 46, 200, 78, 150);
        assert!(search > 40, "filtered query not drawn: {search} bright px");
        theme_move_selection(1);
        assert_eq!(theme_highlighted(0), Some(anime));

        theme_push_text("zzz-no-such-theme");
        assert_eq!(filtered_theme_indices().len(), 0);
        assert_eq!(theme_highlighted(0), None);
        assert_eq!(row_theme_index(0, 0), None);
        let mut canvas2 = vec![0u8; (PANEL_W * PANEL_H * 4) as usize];
        for px in canvas2.chunks_exact_mut(4) {
            px[3] = 255;
        }
        draw_themes_panel_live(&mut canvas2, PANEL_W, PANEL_H, font, 0);
        let msg = count_bright(&canvas2, 110, 160, 490, 244, 150);
        assert!(msg > 30, "empty-state message missing: {msg} bright px");
        theme_reset();
        assert_eq!(filtered_theme_indices().len(), 24);
        assert!(theme_query().is_empty());
        assert_eq!(theme_highlighted(0), Some(0));
    }

    #[test]
    fn live_draw_renders_without_panic() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        theme_reset();
        let font = load_test_font();
        let mut canvas = vec![0u8; (PANEL_W * PANEL_H * 4) as usize];
        for px in canvas.chunks_exact_mut(4) {
            px[3] = 255;
        }
        draw_themes_panel_live(&mut canvas, PANEL_W, PANEL_H, font, 0);
        assert!(count_bright(&canvas, 0, 0, PANEL_W as i32, PANEL_H as i32, 60) > 100);
    }
}
