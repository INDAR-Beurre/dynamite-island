//! draw_power_panel — Obsidian Precision Glass Session / Power menu (316x118).
//!
//! Layout:
//!   - Header: "Session" (`ui::INK`) on left + glass uptime pill badge on right.
//!   - 5 sculpted Obsidian Glass action tiles (`Sleep`, `Log out`, `Lock`,
//!     `Restart`, `Power off`) with circular icon wells, top-lit specular
//!     hairlines, semantic icon accents, and crisp centered labels.
//!   - Supports both 1x (316x118) and 2x (632x236) device canvases via `scale_of(w)`.

use std::sync::OnceLock;

use fontdue::{Font, FontSettings};

use crate::design as ui;
use crate::motion;

pub const PANEL_W: u32 = 348;
pub const PANEL_H: u32 = 120;

const PAD_X: f32 = 20.0;
const HEADER_CY: f32 = 24.0;
const RULE_Y: f32 = 29.5;

const TILE_Y: f32 = 42.0;
const TILE_W: f32 = 54.0;
const TILE_H: f32 = 58.0;
const TILE_GAP: f32 = 9.5;
const TILE_R: f32 = 12.0;

const WELL_R: f32 = 14.0;
const ICON_CY: f32 = 62.0;
const LABEL_CY: f32 = 86.0;
const LABEL_PX: f32 = 9.5;
const ICON_PX: f32 = 14.5;
const CENTRE_ICON_PX: f32 = 16.5;

const LABELS: [&str; 5] = ["Sleep", "Log out", "Lock", "Restart", "Power off"];

// Material Symbols Rounded PUA codepoints.
const ICON_DARK_MODE: char = '\u{E51C}';
const ICON_LOGOUT: char = '\u{E9BA}';
const ICON_LOCK: char = '\u{E88D}';
const ICON_REFRESH: char = '\u{E5D5}';
const ICON_POWER: char = '\u{E8AC}';
const ICONS: [char; 5] = [
    ICON_DARK_MODE,
    ICON_LOGOUT,
    ICON_LOCK,
    ICON_REFRESH,
    ICON_POWER,
];

// ---------------------------------------------------------------------------
// Icon font: lazy load, once. None => geometric fallback icons.
// ---------------------------------------------------------------------------
static ICON_FONT: OnceLock<Option<Font>> = OnceLock::new();

fn icon_font() -> Option<&'static Font> {
    ICON_FONT
        .get_or_init(|| {
            if let Ok(f) = Font::from_bytes(
                include_bytes!("icons/MaterialSymbolsRounded-Island.ttf").to_vec(),
                FontSettings::default(),
            ) {
                return Some(f);
            }
            let home = std::env::var_os("HOME").map(std::path::PathBuf::from)?;
            let path = home.join(".local/share/fonts/MaterialSymbolsRounded.ttf");
            let bytes = std::fs::read(path).ok()?;
            Font::from_bytes(bytes, FontSettings::default()).ok()
        })
        .as_ref()
}

// ---------------------------------------------------------------------------
// Uptime: "Up 3h 19m". Empty input => read /proc/uptime.
// ---------------------------------------------------------------------------
pub fn uptime_string() -> String {
    let secs = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next().map(str::to_string))
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0) as u64;
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    if h > 0 {
        format!("Up {h}h {m:02}m")
    } else {
        format!("Up {m}m")
    }
}

// ---------------------------------------------------------------------------
// Pixel & fallback icon helpers (scale-aware for 1x and 2x canvases).
// ---------------------------------------------------------------------------
fn scale_of(w: u32) -> f32 {
    w as f32 / PANEL_W as f32
}

fn blend_px(canvas: &mut [u8], w: u32, h: u32, x: i32, y: i32, rgb: [u8; 3], cov: f32) {
    ui::blend_px(canvas, w, h, x, y, rgb, cov);
}

fn fill_circle(canvas: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, r: f32, rgb: [u8; 3]) {
    let s = scale_of(w);
    ui::disc(canvas, w, h, cx * s, cy * s, r * s, rgb);
}

fn fill_rect(canvas: &mut [u8], w: u32, h: u32, x0: f32, y0: f32, x1: f32, y1: f32, rgb: [u8; 3]) {
    let s = scale_of(w);
    let (x0, y0, x1, y1) = (x0 * s, y0 * s, x1 * s, y1 * s);
    for y in (y0.floor() as i32)..(y1.ceil() as i32) {
        for x in (x0.floor() as i32)..(x1.ceil() as i32) {
            let cov_x = (x1.min(x as f32 + 1.0) - x0.max(x as f32)).clamp(0.0, 1.0);
            let cov_y = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).clamp(0.0, 1.0);
            blend_px(canvas, w, h, x, y, rgb, cov_x * cov_y);
        }
    }
}

fn ring_segment(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    r: f32,
    thick: f32,
    gap_angle: f32,
    gap_half: f32,
    rgb: [u8; 3],
) {
    let s = scale_of(w);
    let (cx, cy, r, thick) = (cx * s, cy * s, r * s, thick * s);
    let x0 = (cx - r - thick).floor() as i32;
    let x1 = (cx + r + thick).ceil() as i32;
    let y0 = (cy - r - thick).floor() as i32;
    let y1 = (cy + r + thick).ceil() as i32;
    for y in y0..y1 {
        for x in x0..x1 {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let mut da = (dy.atan2(dx) - gap_angle).abs();
            if da > std::f32::consts::PI {
                da = 2.0 * std::f32::consts::PI - da;
            }
            if da < gap_half {
                continue;
            }
            let d = (dist - r).abs() - thick * 0.5;
            blend_px(canvas, w, h, x, y, rgb, (0.5 - d).clamp(0.0, 1.0));
        }
    }
}

fn fill_triangle(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    rgb: [u8; 3],
) {
    let s = scale_of(w);
    let (p0, p1, p2) = ((p0.0 * s, p0.1 * s), (p1.0 * s, p1.1 * s), (p2.0 * s, p2.1 * s));
    fn edge(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
        (px - ax) * (by - ay) - (py - ay) * (bx - ax)
    }
    let area = edge(p0.0, p0.1, p1.0, p1.1, p2.0, p2.1);
    let sign = if area >= 0.0 { 1.0 } else { -1.0 };
    let x0 = p0.0.min(p1.0).min(p2.0).floor() as i32 - 1;
    let x1 = p0.0.max(p1.0).max(p2.0).ceil() as i32 + 1;
    let y0 = p0.1.min(p1.1).min(p2.1).floor() as i32 - 1;
    let y1 = p0.1.max(p1.1).max(p2.1).ceil() as i32 + 1;
    let l01 = ((p1.0 - p0.0).hypot(p1.1 - p0.1)).max(1e-3);
    let l12 = ((p2.0 - p1.0).hypot(p2.1 - p1.1)).max(1e-3);
    let l20 = ((p0.0 - p2.0).hypot(p0.1 - p2.1)).max(1e-3);
    for y in y0..y1 {
        for x in x0..x1 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let d0 = sign * edge(p0.0, p0.1, p1.0, p1.1, px, py) / l01;
            let d1 = sign * edge(p1.0, p1.1, p2.0, p2.1, px, py) / l12;
            let d2 = sign * edge(p2.0, p2.1, p0.0, p0.1, px, py) / l20;
            let inside = d0.min(d1).min(d2);
            blend_px(canvas, w, h, x, y, rgb, (inside + 0.5).clamp(0.0, 1.0));
        }
    }
}

fn draw_icon_glyph(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    icon: &Font,
    ch: char,
    px: f32,
    cx: f32,
    cy: f32,
    rgb: [u8; 3],
) {
    let s = scale_of(w);
    let (m, cov) = crate::lock_timer::rasterize_cached(icon, ch, px * s);
    if m.width == 0 || m.height == 0 {
        return;
    }
    let gx0 = (cx * s - m.width as f32 / 2.0).round() as i32;
    let gy0 = (cy * s - m.height as f32 / 2.0).round() as i32;
    for gy in 0..m.height as i32 {
        for gx in 0..m.width as i32 {
            let c = cov[gy as usize * m.width + gx as usize] as f32 / 255.0;
            if c > 0.0 {
                blend_px(canvas, w, h, gx0 + gx, gy0 + gy, rgb, c);
            }
        }
    }
}

fn draw_fallback_icon(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    idx: usize,
    cx: f32,
    cy: f32,
    bg: [u8; 3],
    ink: [u8; 3],
) {
    match idx {
        // 0 dark_mode: crescent moon.
        0 => {
            fill_circle(canvas, w, h, cx - 0.8, cy, 6.2, ink);
            fill_circle(canvas, w, h, cx + 2.4, cy - 2.4, 5.4, bg);
        }
        // 1 logout: door frame + exit arrow.
        1 => {
            fill_rect(canvas, w, h, cx - 5.5, cy - 5.0, cx - 4.0, cy + 5.0, ink);
            fill_rect(canvas, w, h, cx - 5.5, cy - 5.0, cx + 0.5, cy - 3.5, ink);
            fill_rect(canvas, w, h, cx - 5.5, cy + 3.5, cx + 0.5, cy + 5.0, ink);
            fill_rect(canvas, w, h, cx - 3.5, cy - 0.8, cx + 3.0, cy + 0.8, ink);
            fill_triangle(
                canvas,
                w,
                h,
                (cx + 2.8, cy - 3.0),
                (cx + 2.8, cy + 3.0),
                (cx + 6.5, cy),
                ink,
            );
        }
        // 2 lock: shackle + body + keyhole.
        2 => {
            ring_segment(
                canvas,
                w,
                h,
                cx,
                cy - 2.2,
                4.2,
                1.8,
                std::f32::consts::FRAC_PI_2,
                std::f32::consts::FRAC_PI_2,
                ink,
            );
            fill_rect(canvas, w, h, cx - 5.0, cy - 1.5, cx + 5.0, cy + 5.8, ink);
            fill_circle(canvas, w, h, cx, cy + 1.8, 1.2, bg);
        }
        // 3 refresh: open ring + arrowhead.
        3 => {
            ring_segment(canvas, w, h, cx, cy, 6.0, 1.8, -0.8, 0.5, ink);
            fill_triangle(
                canvas,
                w,
                h,
                (cx + 5.5, cy - 5.5),
                (cx + 1.2, cy - 4.0),
                (cx + 5.5, cy - 1.2),
                ink,
            );
        }
        // 4 power_settings_new: open ring + vertical bar.
        _ => {
            ring_segment(
                canvas,
                w,
                h,
                cx,
                cy,
                6.0,
                1.8,
                -std::f32::consts::FRAC_PI_2,
                0.55,
                ink,
            );
            fill_rect(canvas, w, h, cx - 0.9, cy - 6.8, cx + 0.9, cy + 0.6, ink);
        }
    }
}

/// Semantic accent palette for the 5 circular icon wells.
struct TileStyle {
    well_top: [u8; 3],
    well_bot: [u8; 3],
    rim_rgb: [u8; 3],
    rim_alpha: f32,
    glyph_rgb: [u8; 3],
    glow_alpha: f32,
}

fn tile_style(idx: usize) -> TileStyle {
    let is_lock = idx == 2;
    TileStyle {
        well_top: [18, 18, 18],
        well_bot: [18, 18, 18],
        rim_rgb: ui::INK,
        rim_alpha: 0.0,
        glyph_rgb: if is_lock { ui::INK } else { ui::INK2 },
        glow_alpha: 0.0,
    }
}

// ---------------------------------------------------------------------------
// Public entry point.
// ---------------------------------------------------------------------------
/// Draw the Session / Power menu into `canvas` (316x118 logical, or 2x device).
/// `uptime_text` overrides `/proc/uptime` when non-empty.
pub fn draw_power_panel(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    shared_icon_font: Option<&Font>,
    uptime_text: &str,
) {
    debug_assert!(
        (h as f32 - scale_of(w) * PANEL_H as f32).abs() < 1.5,
        "power panel canvas {w}x{h} is not a scaled {PANEL_W}x{PANEL_H}"
    );
    let s = scale_of(w);

    // (a) Header: "Session" on left + sculpted glass uptime pill badge on right.
    ui::text_mid(
        canvas,
        w,
        h,
        font,
        "Session",
        PAD_X * s,
        HEADER_CY * s,
        ui::Style::new(12.5 * s, ui::INK),
    );
    let uptime = if uptime_text.is_empty() {
        uptime_string()
    } else {
        uptime_text.to_string()
    };
    let rx = (PANEL_W as f32 - PAD_X) * s;
    ui::text_mid_r(
        canvas,
        w,
        h,
        font,
        &uptime,
        rx,
        HEADER_CY * s,
        ui::Style::new(ui::T_CAPS * s, ui::INK3),
    );
    let _ = RULE_Y;

    // (b) 5 sculpted Obsidian Glass action tiles.
    let icon: Option<&Font> = match shared_icon_font {
        Some(f) => Some(f),
        None => icon_font(),
    };

    let hovers: [f32; 5] = std::array::from_fn(|i| {
        let (x, y, tw, th) = tile_rect(i);
        motion::hover(motion::HOVER_POWER + i as u32, [x - 2.0, y - 2.0, tw + 4.0, th + 4.0])
    });
    let any = hovers.iter().fold(0.0f32, |a, b| a.max(*b));
    for idx in 0..5 {
        let hover = hovers[idx];
        let tx = PAD_X + idx as f32 * (TILE_W + TILE_GAP);
        let cx = tx + TILE_W * 0.5;
        let is_lock = idx == 2;
        let st = tile_style(idx);

        // Lock is the resting default; the pointer takes the focus from it.
        let focus = if is_lock { hover.max(1.0 - any) } else { hover };
        if focus > 0.0 {
            ui::fill_rr_alpha(
                canvas,
                w,
                h,
                tx * s,
                TILE_Y * s,
                TILE_W * s,
                TILE_H * s,
                10.0 * s,
                ui::palette().foreground,
                0.08 * focus + 0.05 * hover,
            );
        }


        // Soft ambient glow inside the tile behind the circular icon well.
        ui::glow_radial(
            canvas,
            w,
            h,
            cx * s,
            ICON_CY * s,
            (WELL_R + 7.5) * s,
            st.rim_rgb,
            st.glow_alpha,
        );

        let _ = (WELL_R, st.well_top, st.well_bot, st.rim_rgb, st.rim_alpha, st.glow_alpha);

        // Half-pixel steps keep the glyph cache small while the icon grows.
        let icon_px = if is_lock { CENTRE_ICON_PX } else { ICON_PX };
        let icon_px = ((icon_px + 3.5 * hover) * 2.0).round() * 0.5;
        match icon {
            Some(f) => draw_icon_glyph(
                canvas,
                w,
                h,
                f,
                ICONS[idx],
                icon_px,
                cx,
                ICON_CY - 1.5 * hover,
                ui::mix(st.glyph_rgb, ui::ink(), hover),
            ),
            None => draw_fallback_icon(
                canvas,
                w,
                h,
                idx,
                cx,
                ICON_CY,
                st.well_bot,
                st.glyph_rgb,
            ),
        }

        let label_color = ui::mix(ui::ink2(), ui::ink(), focus);
        ui::text_mid_c(
            canvas,
            w,
            h,
            font,
            LABELS[idx],
            cx * s,
            LABEL_CY * s,
            ui::Style::new(LABEL_PX * s, label_color),
        );
    }
}

// ---------------------------------------------------------------------------
// Hit-testing & commands.
// ---------------------------------------------------------------------------
fn tile_rect(i: usize) -> (f32, f32, f32, f32) {
    let tx = PAD_X + i as f32 * (TILE_W + TILE_GAP);
    (tx, TILE_Y, TILE_W, TILE_H)
}

pub fn button_centres() -> [(f32, f32); 5] {
    std::array::from_fn(|i| {
        let (tx, ty, tw, th) = tile_rect(i);
        (tx + tw * 0.5, ty + th * 0.5)
    })
}

pub fn button_hit(px: f32, py: f32) -> Option<usize> {
    for i in 0..5 {
        let (tx, ty, tw, th) = tile_rect(i);
        if px >= tx - 2.0 && px <= tx + tw + 2.0 && py >= ty - 2.0 && py <= ty + th + 2.0 {
            return Some(i);
        }
    }
    None
}

/// (label, exact command) for action tile `i`.
pub fn action_command(i: usize) -> (&'static str, &'static str) {
    match i {
        0 => ("suspend", "loginctl suspend"),
        1 => ("logout", "loginctl terminate-session $XDG_SESSION_ID"),
        2 => ("lock", "dynamite-rust lockscreen"),
        3 => ("reboot", "loginctl reboot"),
        _ => ("poweroff", "loginctl poweroff"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load_test_font() -> &'static Font {
        crate::ui_font()
    }

    #[test]
    fn button_centres_and_hit_rects_match_tiles_and_legacy_discs() {
        let centres = button_centres();
        assert_eq!(centres[2].0, PANEL_W as f32 * 0.5);
        for (i, &(cx, cy)) in centres.iter().enumerate() {
            assert_eq!(button_hit(cx, cy), Some(i));
        }
        // Legacy disc centres must also stay inside each tile's hit rect.
        let legacy_x_fracs = [0.1924_f32, 0.3457, 0.5, 0.6533, 0.8058];
        let legacy_y = 0.5175 * PANEL_H as f32;
        for (i, &f) in legacy_x_fracs.iter().enumerate() {
            assert_eq!(button_hit(f * PANEL_W as f32, legacy_y), Some(i));
        }
        // Dead band probed by main.rs iter27 test must miss.
        assert_eq!(button_hit(23.0, 113.0), None);
    }

    #[test]
    fn action_commands_preserved() {
        assert_eq!(action_command(0), ("suspend", "loginctl suspend"));
        assert_eq!(
            action_command(1),
            ("logout", "loginctl terminate-session $XDG_SESSION_ID")
        );
        assert_eq!(action_command(2), ("lock", "dynamite-rust lockscreen"));
        assert_eq!(action_command(3), ("reboot", "loginctl reboot"));
        assert_eq!(action_command(4), ("poweroff", "loginctl poweroff"));
    }

    #[test]
    fn labels_fit_inside_tiles() {
        let font = load_test_font();
        let st = ui::Style::new(LABEL_PX, ui::INK);
        for label in LABELS {
            let w = ui::width(font, label, st);
            assert!(
                w <= TILE_W - 4.0,
                "label {label:?} width {w:.1} exceeds tile budget {:.1}",
                TILE_W - 4.0
            );
        }
    }

    #[test]
    fn renders_1x_and_2x_with_obsidian_glass_hierarchy() {
        let font = load_test_font();
        let mut buf1 = vec![0u8; (PANEL_W * PANEL_H * 4) as usize];
        ui::obsidian_capsule(&mut buf1, PANEL_W, PANEL_H, 20.0);
        draw_power_panel(&mut buf1, PANEL_W, PANEL_H, font, None, "Up 3h 19m");

        let mut buf2 = vec![0u8; (PANEL_W * 2 * PANEL_H * 2 * 4) as usize];
        ui::obsidian_capsule(&mut buf2, PANEL_W * 2, PANEL_H * 2, 40.0);
        draw_power_panel(&mut buf2, PANEL_W * 2, PANEL_H * 2, font, None, "Up 3h 19m");

        // Lock tile well centre should carry luminous sapphire fill (blue channel > red).
        let lock_cx = button_centres()[2].0 as usize;
        let i = (ICON_CY as usize * PANEL_W as usize + lock_cx) * 4;
        assert!(buf1[i] > buf1[i + 2], "Lock disc should be sapphire-tinted");
    }
}
