//! launcher_panel — Obsidian Precision Glass Launcher (504x366).
//!
//! Layout:
//!   - Deep obsidian-slate capsule (`ui::obsidian_capsule`) with top ambient
//!     sapphire bloom (`ui::glow_radial`).
//!   - Recessed focused search well (`ui::recessed_well(..., focused: true)`)
//!     with crisp magnifier, query or `Search applications…` placeholder, and
//!     luminous sapphire cursor.
//!   - Section header: `Applications` (`ui::INK3`) on left + sculpted count pill
//!     (`ui::badge_r`, e.g. `1–6 of 42`) on right.
//!   - 6 rows (`74..322`): selected row uses `ui::accent_card` + 3 px vertical
//!     sapphire accent pill + 28x28 glass icon tile / 24x24 icon + `ui::INK`
//!     title + sculpted `↵` keycap; unselected rows clean with `ui::INK2` title;
//!     subtle scrollbar pill in right gutter when scrolling is possible.
//!   - Footer: subtle `ui::rule`, ellipsized description of the selected app on
//!     left (`ui::INK3`), sculpted `ui::keycap` hints (`Enter` Open · `Esc` Close)
//!     on right.

use fontdue::Font;

use crate::design as ui;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------
pub const PANEL_W: u32 = 504;
pub const PANEL_H: u32 = 366;
pub const PANEL_RADIUS: f32 = 20.0;
pub const PAD: f32 = 18.0;
pub const ROW_COUNT: usize = 6;

#[allow(dead_code)] // palette contract kept; design pass uses ui::obsidian_capsule
pub const C_PANEL: (u8, u8, u8) = (0, 0, 0);
#[allow(dead_code)] // palette contract kept; design pass uses ui::INK
pub const C_PRIMARY: (u8, u8, u8) = (255, 255, 255);
#[allow(dead_code)] // palette contract kept; design pass uses ui::INK3
pub const C_SECONDARY: (u8, u8, u8) = (154, 160, 166);
#[allow(dead_code)] // palette contract kept; design pass uses ui::accent_card
pub const C_HIGHLIGHT: (u8, u8, u8) = (25, 26, 31);
#[allow(dead_code)] // palette contract kept; design pass uses ui::INK3
pub const C_SCROLLBAR: (u8, u8, u8) = (64, 66, 70);
#[allow(dead_code)] // palette contract kept; design pass uses ui::ACCENT
pub const C_ACCENT: (u8, u8, u8) = (121, 161, 245);
#[allow(dead_code)] // palette contract kept; design pass uses ui::rule
pub const C_DIVIDER: (u8, u8, u8) = (31, 33, 39);
#[allow(dead_code)]
pub const C_FIELD_BG: (u8, u8, u8) = (26, 28, 31);

const SEARCH_Y: f32 = 18.0;
const SEARCH_H: f32 = 38.0;
const SEARCH_R: f32 = 10.0;
const SEARCH_TEXT_X: f32 = 54.0;
const MAGNIFIER_CX: f32 = 36.0;
const MAGNIFIER_CY: f32 = SEARCH_Y + SEARCH_H / 2.0; // 32.0
const CURSOR_W: f32 = 2.0;
const CURSOR_H: f32 = 16.0;

const SECTION_CY: f32 = 62.0; // centred in 50..74 gap
const BADGE_H: f32 = 17.0;

const ROW_X: f32 = PAD; // 14.0
const ROW_W: f32 = PANEL_W as f32 - 2.0 * PAD; // 476.0
const ROW_Y0: f32 = 70.0; // clears main.rs iter27 gap test at y=62.0
const ROW_H: f32 = 40.0;
const ROW_PITCH: f32 = 42.0; // 38 px row + 4 px gap -> 6 rows end at 322.0
const ROW_R: f32 = 10.0;
const SEL_BAR_W: f32 = 3.0;
const SEL_BAR_H: f32 = 20.0;

const ICON_X: f32 = 32.0; // centre 37.0 -> 28x28 tile spans 23..51
const ICON_SIZE: f32 = 20.0;
const TEXT_X: f32 = 64.0;
const TEXT_MAX_W: f32 = PANEL_W as f32 - PAD - TEXT_X; // 430.0
const NAME_TOP_OFF: f32 = 12.0;
const COMMENT_TOP_OFF: f32 = 12.0;
const TEXT_BLOCK_H: f32 = 14.0;

const ROW_BLOCK_BOTTOM: f32 = ROW_Y0 + (ROW_COUNT as f32 - 1.0) * ROW_PITCH + ROW_H; // 322.0
const ROW_BLOCK_H: f32 = ROW_BLOCK_BOTTOM - ROW_Y0; // 248.0

const FOOTER_RULE_Y: f32 = 330.0;
const FOOTER_CY: f32 = 342.0;
const KEYCAP_H: f32 = 17.0;

/// Simple axis-aligned rect, panel-relative logical px.
#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
}

/// Every element rect, computed from the constants above so layout and
/// hit-testing stay in lockstep.
#[derive(Clone, Copy, Debug)]
pub struct LauncherLayout {
    pub panel: Rect,
    pub search_line: Rect,
    pub magnifier_centre: (f32, f32),
    pub rows: [Rect; ROW_COUNT],
    pub icon_slots: [Rect; ROW_COUNT],
    pub name_top_off: f32,
    pub comment_top_off: f32,
}

/// Row layout for `visible` drawn rows (iter86 stretch rule).
///
/// * `visible >= ROW_COUNT` — 6 rows at `ROW_Y0 + i*ROW_PITCH`, `ROW_H` tall.
/// * `1 <= visible < ROW_COUNT` — visible rows tile `ROW_Y0..ROW_BLOCK_BOTTOM`
///   with no dead void above the footer.
/// * `visible == 0` — zero rects so click hit-testing never matches.
pub fn launcher_layout_for_count(visible: usize) -> LauncherLayout {
    let mut rows = [Rect::new(0.0, 0.0, 0.0, 0.0); ROW_COUNT];
    let mut slots = [Rect::new(0.0, 0.0, 0.0, 0.0); ROW_COUNT];
    let (mut name_off, mut comment_off) = (NAME_TOP_OFF, COMMENT_TOP_OFF);
    if visible >= ROW_COUNT {
        for (i, (r, s)) in rows.iter_mut().zip(slots.iter_mut()).enumerate() {
            let y = ROW_Y0 + i as f32 * ROW_PITCH;
            *r = Rect::new(ROW_X, y, ROW_W, ROW_H);
            *s = Rect::new(ICON_X, y + (ROW_H - ICON_SIZE) / 2.0, ICON_SIZE, ICON_SIZE);
        }
    } else if visible > 0 {
        let row_h = ROW_BLOCK_H / visible as f32;
        name_off = (row_h - TEXT_BLOCK_H) / 2.0;
        comment_off = name_off + (COMMENT_TOP_OFF - NAME_TOP_OFF);
        for i in 0..visible {
            let y = ROW_Y0 + i as f32 * row_h;
            rows[i] = Rect::new(ROW_X, y, ROW_W, row_h);
            slots[i] = Rect::new(ICON_X, y + (row_h - ICON_SIZE) / 2.0, ICON_SIZE, ICON_SIZE);
        }
    }
    LauncherLayout {
        panel: Rect::new(0.0, 0.0, PANEL_W as f32, PANEL_H as f32),
        search_line: Rect::new(PAD, SEARCH_Y, ROW_W, SEARCH_H),
        magnifier_centre: (MAGNIFIER_CX, MAGNIFIER_CY),
        rows,
        icon_slots: slots,
        name_top_off: name_off,
        comment_top_off: comment_off,
    }
}

/// Highlight rect for a selected row: stays `ROW_H` tall, centred inside
/// stretched rows so single-match queries stay crisp instead of washing
/// the entire row block.
pub fn selection_highlight_rect(rect: Rect) -> Rect {
    if rect.h <= ROW_H {
        return rect;
    }
    Rect::new(rect.x, rect.y + (rect.h - ROW_H) / 2.0, rect.w, ROW_H)
}

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppIcon {
    Gauge,
    Bluetooth,
    InitialB,
    Archive,
    Folder,
    Brush,
}

#[derive(Clone, Copy, Debug)]
pub struct AppRow {
    pub name: &'static str,
    pub comment: &'static str,
    pub icon: AppIcon,
}

#[derive(Clone, Debug)]
pub struct LauncherData {
    pub apps: Vec<AppRow>,
    pub query: String,
    pub selected: usize,
    pub offset: usize,
}

impl LauncherData {
    pub fn video_defaults() -> Self {
        Self {
            apps: vec![
                AppRow {
                    name: "auto-cpufreq",
                    comment: "Automatic CPU speed & power optimizer",
                    icon: AppIcon::Gauge,
                },
                AppRow {
                    name: "Bluetooth Manager",
                    comment: "Blueman — manage Bluetooth devices",
                    icon: AppIcon::Bluetooth,
                },
                AppRow {
                    name: "Brave",
                    comment: "Web Browser",
                    icon: AppIcon::InitialB,
                },
                AppRow {
                    name: "File Roller",
                    comment: "Archive Manager",
                    icon: AppIcon::Archive,
                },
                AppRow {
                    name: "Files",
                    comment: "Access and organize files",
                    icon: AppIcon::Folder,
                },
                AppRow {
                    name: "GNU Image Manipulation Program",
                    comment: "Image Editor",
                    icon: AppIcon::Brush,
                },
            ],
            query: String::new(),
            selected: 0,
            offset: 0,
        }
    }

    pub fn filtered_all(&self) -> Vec<&AppRow> {
        let q = self.query.trim().to_lowercase();
        let mut rows: Vec<&AppRow> = self
            .apps
            .iter()
            .filter(|a| q.is_empty() || a.name.to_lowercase().contains(&q))
            .collect();
        rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        rows
    }

    pub fn match_count(&self) -> usize {
        self.filtered_all().len()
    }

    pub fn max_offset(&self) -> usize {
        crate::selection::max_offset(self.match_count(), ROW_COUNT)
    }

    pub fn filtered(&self) -> Vec<&AppRow> {
        self.filtered_all()
            .into_iter()
            .skip(self.offset)
            .take(ROW_COUNT)
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Procedural icon primitives (fallback glyphs + magnifier + return mark)
// ---------------------------------------------------------------------------
fn stroke_circle(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    r: f32,
    t: f32,
    rgb: [u8; 3],
) {
    let x0 = (cx - r - t).floor().max(0.0) as i32;
    let y0 = (cy - r - t).floor().max(0.0) as i32;
    let x1 = (cx + r + t).ceil().min(w as f32) as i32;
    let y1 = (cy + r + t).ceil().min(h as f32) as i32;
    for y in y0..y1 {
        for x in x0..x1 {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let d = (dx * dx + dy * dy).sqrt();
            let a = (t * 0.5 + 0.5 - (d - r).abs()).clamp(0.0, 1.0);
            if a > 0.0 {
                ui::blend_px(canvas, w, h, x, y, rgb, a);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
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
            ui::blend_px(canvas, w, h, x, y, rgb, (0.5 - d).clamp(0.0, 1.0));
        }
    }
}

fn stroke_segment(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    (x1, y1): (f32, f32),
    (x2, y2): (f32, f32),
    t: f32,
    rgb: [u8; 3],
) {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len2 = dx * dx + dy * dy;
    let pad = t + 1.0;
    let x0 = (x1.min(x2) - pad).floor() as i32;
    let x1i = (x1.max(x2) + pad).ceil() as i32;
    let y0 = (y1.min(y2) - pad).floor() as i32;
    let y1i = (y1.max(y2) + pad).ceil() as i32;
    for y in y0..y1i {
        for x in x0..x1i {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let s = if len2 == 0.0 {
                0.0
            } else {
                ((px - x1) * dx + (py - y1) * dy) / len2
            }
            .clamp(0.0, 1.0);
            let qx = x1 + dx * s;
            let qy = y1 + dy * s;
            let d = ((px - qx) * (px - qx) + (py - qy) * (py - qy)).sqrt();
            let a = (t * 0.5 + 0.5 - d).clamp(0.0, 1.0);
            if a > 0.0 {
                ui::blend_px(canvas, w, h, x, y, rgb, a);
            }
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
    fn edge(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
        (px - ax) * (by - ay) - (py - ay) * (bx - ax)
    }
    let area = edge(p0.0, p0.1, p1.0, p1.1, p2.0, p2.1);
    if area.abs() < 1e-4 {
        return;
    }
    let sign = if area >= 0.0 { 1.0 } else { -1.0 };
    let l01 = (p1.0 - p0.0).hypot(p1.1 - p0.1).max(1e-3);
    let l12 = (p2.0 - p1.0).hypot(p2.1 - p1.1).max(1e-3);
    let l20 = (p0.0 - p2.0).hypot(p0.1 - p2.1).max(1e-3);
    let x0 = p0.0.min(p1.0).min(p2.0).floor() as i32 - 1;
    let x1 = p0.0.max(p1.0).max(p2.0).ceil() as i32 + 1;
    let y0 = p0.1.min(p1.1).min(p2.1).floor() as i32 - 1;
    let y1 = p0.1.max(p1.1).max(p2.1).ceil() as i32 + 1;
    for y in y0..y1 {
        for x in x0..x1 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let d0 = sign * edge(p0.0, p0.1, p1.0, p1.1, px, py) / l01;
            let d1 = sign * edge(p1.0, p1.1, p2.0, p2.1, px, py) / l12;
            let d2 = sign * edge(p2.0, p2.1, p0.0, p0.1, px, py) / l20;
            let cov = (d0.min(d1).min(d2) + 0.5).clamp(0.0, 1.0);
            if cov > 0.0 {
                ui::blend_px(canvas, w, h, x, y, rgb, cov);
            }
        }
    }
}

fn draw_magnifier(canvas: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, s: f32, rgb: [u8; 3]) {
    stroke_circle(
        canvas,
        w,
        h,
        cx - 1.2 * s,
        cy - 1.2 * s,
        5.5 * s,
        1.7 * s,
        rgb,
    );
    stroke_segment(
        canvas,
        w,
        h,
        (cx + 2.8 * s, cy + 2.8 * s),
        (cx + 7.2 * s, cy + 7.2 * s),
        1.8 * s,
        rgb,
    );
}

/// Sculpted `↵` return keycap (Quicksand lacks U+21B5, so the return glyph
/// is rendered procedurally inside a `ui::glass_card` keycap).
fn draw_enter_keycap(canvas: &mut [u8], w: u32, h: u32, right_x: f32, cy: f32, s: f32) {
    let kw = 22.0 * s;
    let kh = 18.0 * s;
    let left = right_x - kw;
    ui::glass_card(
        canvas,
        w,
        h,
        left,
        cy - kh * 0.5,
        kw,
        kh,
        5.0 * s,
        ui::SURF2_TOP,
        ui::SURF1_BOT,
        ui::INK,
        0.18,
    );
    let gx = left + kw * 0.5;
    let t = 1.35 * s;
    let ink = ui::INK;
    // Down-stroke on right, horizontal return left, left-pointing arrowhead.
    stroke_segment(
        canvas,
        w,
        h,
        (gx + 3.5 * s, cy - 3.2 * s),
        (gx + 3.5 * s, cy + 1.5 * s),
        t,
        ink,
    );
    stroke_segment(
        canvas,
        w,
        h,
        (gx + 3.5 * s, cy + 1.5 * s),
        (gx - 2.2 * s, cy + 1.5 * s),
        t,
        ink,
    );
    fill_triangle(
        canvas,
        w,
        h,
        (gx - 4.8 * s, cy + 1.5 * s),
        (gx - 1.4 * s, cy - 1.3 * s),
        (gx - 1.4 * s, cy + 4.3 * s),
        ink,
    );
}

fn draw_gauge(canvas: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, s: f32, rgb: [u8; 3]) {
    ring_segment(
        canvas,
        w,
        h,
        cx,
        cy,
        7.5 * s,
        1.8 * s,
        std::f32::consts::FRAC_PI_2,
        0.65,
        rgb,
    );
    let a = -0.9f32;
    stroke_segment(
        canvas,
        w,
        h,
        (cx, cy),
        (cx + 5.8 * s * a.cos(), cy + 5.8 * s * a.sin()),
        1.8 * s,
        rgb,
    );
    ui::disc(canvas, w, h, cx, cy, 1.6 * s, rgb);
}

fn draw_bluetooth_rune(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    s: f32,
    rgb: [u8; 3],
) {
    let t = 1.7 * s;
    stroke_segment(canvas, w, h, (cx - 4.5 * s, cy - 6.5 * s), (cx - 4.5 * s, cy + 6.5 * s), t, rgb);
    stroke_segment(canvas, w, h, (cx - 4.5 * s, cy - 6.5 * s), (cx + 4.5 * s, cy - 1.0 * s), t, rgb);
    stroke_segment(canvas, w, h, (cx + 4.5 * s, cy - 1.0 * s), (cx - 4.5 * s, cy + 2.0 * s), t, rgb);
    stroke_segment(canvas, w, h, (cx - 4.5 * s, cy + 2.0 * s), (cx + 4.5 * s, cy + 6.5 * s), t, rgb);
    stroke_segment(canvas, w, h, (cx + 4.5 * s, cy + 6.5 * s), (cx - 4.5 * s, cy + 6.5 * s), t, rgb);
}

fn draw_archive(canvas: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, s: f32, rgb: [u8; 3]) {
    ui::stroke_rr(
        canvas,
        w,
        h,
        cx - 7.0 * s,
        cy - 6.0 * s,
        14.0 * s,
        12.0 * s,
        2.0 * s,
        1.6 * s,
        rgb,
        1.0,
    );
    ui::fill_rr(canvas, w, h, cx - 7.0 * s, cy - 0.8 * s, 14.0 * s, 1.6 * s, 0.0, rgb);
    ui::fill_rr(canvas, w, h, cx + 1.0 * s, cy + 0.8 * s, 2.5 * s, 3.5 * s, 0.5 * s, rgb);
}

fn draw_folder(canvas: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, s: f32, rgb: [u8; 3]) {
    ui::fill_rr(canvas, w, h, cx - 7.0 * s, cy - 7.0 * s, 6.0 * s, 3.0 * s, 1.0 * s, rgb);
    ui::stroke_rr(
        canvas,
        w,
        h,
        cx - 7.0 * s,
        cy - 4.5 * s,
        14.0 * s,
        11.0 * s,
        2.0 * s,
        1.6 * s,
        rgb,
        1.0,
    );
}

fn draw_brush(canvas: &mut [u8], w: u32, h: u32, cx: f32, cy: f32, s: f32, rgb: [u8; 3]) {
    stroke_segment(canvas, w, h, (cx - 6.0 * s, cy + 6.5 * s), (cx, cy + 0.5 * s), 2.2 * s, rgb);
    stroke_segment(canvas, w, h, (cx, cy + 0.5 * s), (cx + 3.0 * s, cy - 2.5 * s), 3.4 * s, rgb);
    fill_triangle(
        canvas,
        w,
        h,
        (cx + 2.5 * s, cy - 4.0 * s),
        (cx + 7.5 * s, cy - 7.5 * s),
        (cx + 5.5 * s, cy - 1.2 * s),
        rgb,
    );
}

/// Draw one app icon inside a 28x28 sculpted glass tile well centred on (cx, cy).
#[allow(clippy::too_many_arguments)]
fn draw_app_icon(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    ui_font: &Font,
    icon_font: Option<&Font>,
    app: &AppRow,
    cx: f32,
    cy: f32,
    selected: bool,
    s: f32,
) {
    let _ = selected;
    if let Some(rgba) = crate::launcher_icons::icon_bytes_for(app.name) {
        crate::launcher_icons::blit_icon(
            canvas,
            w,
            h,
            (cx * s - crate::launcher_icons::ICON_W as f32 / 2.0).round() as i32,
            (cy * s - crate::launcher_icons::ICON_H as f32 / 2.0).round() as i32,
            rgba,
        );
        return;
    }
    let rgb = if selected { ui::INK } else { ui::INK2 };
    match app.icon {
        AppIcon::Gauge => draw_gauge(canvas, w, h, cx * s, cy * s, s, rgb),
        AppIcon::Bluetooth => match icon_font {
            Some(f) => ui::icon(canvas, w, h, f, '\u{E1A7}', cx * s, cy * s, 18.0 * s, rgb),
            None => draw_bluetooth_rune(canvas, w, h, cx * s, cy * s, s, rgb),
        },
        AppIcon::InitialB => {
            ui::text_mid_c(
                canvas,
                w,
                h,
                ui_font,
                "B",
                cx * s,
                cy * s,
                ui::Style::new(14.5 * s, rgb),
            );
        }
        AppIcon::Archive => draw_archive(canvas, w, h, cx * s, cy * s, s, rgb),
        AppIcon::Folder => draw_folder(canvas, w, h, cx * s, cy * s, s, rgb),
        AppIcon::Brush => draw_brush(canvas, w, h, cx * s, cy * s, s, rgb),
    }
}

// ---------------------------------------------------------------------------
// Panel sections
// ---------------------------------------------------------------------------
fn draw_search_bar(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    sf: Rect,
    query: &str,
    s: f32,
) {
    ui::recessed_well(
        canvas,
        w,
        h,
        sf.x * s,
        sf.y * s,
        sf.w * s,
        sf.h * s,
        SEARCH_R * s,
        true,
    );
    let q_trimmed = query.trim();
    let mag_color = if q_trimmed.is_empty() {
        ui::INK2
    } else {
        ui::ACCENT
    };
    draw_magnifier(
        canvas,
        w,
        h,
        MAGNIFIER_CX * s,
        MAGNIFIER_CY * s,
        s,
        mag_color,
    );
    if q_trimmed.is_empty() {
        ui::text_mid(
            canvas,
            w,
            h,
            font,
            "Search applications…",
            SEARCH_TEXT_X * s,
            MAGNIFIER_CY * s,
            ui::Style::new(13.0 * s, ui::INK3),
        );
    } else {
        let st = ui::Style::new(13.0 * s, ui::INK);
        let q = ui::ellipsize(font, query, (TEXT_MAX_W - 14.0) * s, st);
        let tw = ui::text_mid(
            canvas,
            w,
            h,
            font,
            &q,
            SEARCH_TEXT_X * s,
            MAGNIFIER_CY * s,
            st,
        );
        ui::fill_rr(
            canvas,
            w,
            h,
            SEARCH_TEXT_X * s + tw + 2.5 * s,
            (MAGNIFIER_CY - CURSOR_H * 0.5) * s,
            CURSOR_W * s,
            CURSOR_H * s,
            1.0 * s,
            ui::ACCENT,
        );
    }
}

fn draw_section_header(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    visible_len: usize,
    offset: usize,
    total: usize,
    s: f32,
) {
    ui::text_mid(
        canvas,
        w,
        h,
        font,
        "Applications",
        (ROW_X + 4.0) * s,
        SECTION_CY * s,
        ui::Style::new(11.0 * s, ui::INK3),
    );
    let badge = if total == 0 || visible_len == 0 {
        "0 results".to_string()
    } else {
        let start_n = offset + 1;
        let end_n = (offset + visible_len).min(total);
        format!("{start_n}–{end_n} of {total}")
    };
    ui::badge_r(
        canvas,
        w,
        h,
        font,
        &badge,
        (ROW_X + ROW_W) * s,
        SECTION_CY * s,
        BADGE_H * s,
        ui::SURF1_TOP,
        ui::SURF1_BOT,
        ui::INK2,
        ui::INK,
        0.14,
    );
}

fn draw_empty_state(canvas: &mut [u8], w: u32, h: u32, font: &Font, s: f32) {
    let cw = 260.0 * s;
    let ch = 82.0 * s;
    let cx = (PANEL_W as f32 * 0.5) * s;
    let cy = ((ROW_Y0 + ROW_BLOCK_BOTTOM) * 0.5) * s;
    ui::glass_card(
        canvas,
        w,
        h,
        cx - cw * 0.5,
        cy - ch * 0.5,
        cw,
        ch,
        12.0 * s,
        ui::SURF1_TOP,
        ui::SURF1_BOT,
        ui::INK,
        0.10,
    );
    draw_magnifier(canvas, w, h, cx, cy - 17.0 * s, 0.95 * s, ui::INK3);
    ui::text_mid_c(
        canvas,
        w,
        h,
        font,
        "No matching applications",
        cx,
        cy + 5.0 * s,
        ui::Style::new(ui::T_SUB * s, ui::INK2),
    );
    ui::text_mid_c(
        canvas,
        w,
        h,
        font,
        "Try a different search query",
        cx,
        cy + 23.0 * s,
        ui::Style::new(ui::T_MICRO * s, ui::INK3),
    );
}

fn draw_scrollbar(canvas: &mut [u8], w: u32, h: u32, total: usize, offset: usize, max_off: usize, s: f32) {
    let track_x = (PANEL_W as f32 - 7.5) * s;
    let thumb_w = 3.5 * s;
    let r = 1.75 * s;
    ui::fill_rr_alpha(
        canvas,
        w,
        h,
        track_x,
        ROW_Y0 * s,
        thumb_w,
        ROW_BLOCK_H * s,
        r,
        ui::INK,
        0.06,
    );
    let thumb_h = (ROW_BLOCK_H * ROW_COUNT as f32 / total as f32).max(20.0);
    let thumb_y = ROW_Y0 + (ROW_BLOCK_H - thumb_h) * (offset as f32 / max_off.max(1) as f32);
    ui::fill_rr(
        canvas,
        w,
        h,
        track_x,
        thumb_y * s,
        thumb_w,
        thumb_h * s,
        r,
        ui::INK3,
    );
}

fn keycap_width(font: &Font, label: &str, ch: f32) -> f32 {
    let tw = ui::width(font, label, ui::Style::new(ui::T_MICRO, ui::INK2));
    (tw + 11.0).max(ch + 2.0)
}

fn draw_footer(canvas: &mut [u8], w: u32, h: u32, font: &Font, description: &str, s: f32, position: &str) {
    ui::rule(
        canvas,
        w,
        h,
        ROW_X * s,
        FOOTER_RULE_Y * s,
        ROW_W * s,
        0.08,
    );
    let cy = FOOTER_CY * s;
    let hint_st = ui::Style::new(ui::T_MICRO * s, ui::INK3);
    let right = (ROW_X + ROW_W - 12.0) * s;
    let rx = right - ui::text_mid_r(canvas, w, h, font, position, right, cy, hint_st);

    // Left-aligned ellipsized description of the selected app.
    let left_x = (ROW_X + 12.0) * s;
    let max_desc_w = (rx - 12.0 * s - left_x).max(40.0);
    let desc = ui::ellipsize(font, description, max_desc_w, hint_st);
    ui::text_mid(canvas, w, h, font, &desc, left_x, cy, hint_st);
}

// ---------------------------------------------------------------------------
// Panel entry points
// ---------------------------------------------------------------------------
/// Draw the full launcher panel into `canvas` (504x366, Argb8888).
pub fn draw_launcher_panel_with_data(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &Font,
    icon_font: Option<&Font>,
    data: &LauncherData,
    _bg_origin: (f32, f32),
) {
    debug_assert_eq!((w, h), (PANEL_W, PANEL_H));
    let s = w as f32 / PANEL_W as f32;
    let all = data.filtered_all();
    let total = all.len();
    let start = data.offset.min(total);
    let end = (start + ROW_COUNT).min(total);
    let rows = &all[start..end];
    let l = launcher_layout_for_count(rows.len());

    // 1. Obsidian Precision Glass capsule fill + subtle top sapphire bloom.
    ui::obsidian_capsule(canvas, w, h, PANEL_RADIUS * s);
    ui::glow_radial(
        canvas,
        w,
        h,
        (PANEL_W as f32 * 0.5) * s,
        32.0 * s,
        180.0 * s,
        ui::ACCENT,
        0.045,
    );

    // 2. Recessed focused search bar.
    draw_search_bar(canvas, w, h, font, l.search_line, &data.query, s);

    // 3. Pure minimal: no redundant section header — clean 14px gap below search.

    // 4. Rows (or clean empty state).
    let selected_idx = data.selected.min(total.saturating_sub(1));
    if rows.is_empty() {
        draw_empty_state(canvas, w, h, font, s);
    } else {
        for (i, app) in rows.iter().enumerate() {
            let rect = l.rows[i];
            let slot = l.icon_slots[i];
            let selected = start + i == selected_idx;
            let clip = selection_highlight_rect(rect);

            if selected {
                ui::accent_card(
                    canvas,
                    w,
                    h,
                    clip.x * s,
                    clip.y * s,
                    clip.w * s,
                    clip.h * s,
                    ROW_R * s,
                );
                draw_enter_keycap(canvas, w, h, (clip.x + clip.w - 10.0) * s, clip.cy() * s, s);
            }

            draw_app_icon(
                canvas,
                w,
                h,
                font,
                icon_font,
                app,
                slot.cx(),
                slot.cy(),
                selected,
                s,
            );

            let right_limit = if selected {
                clip.x + clip.w - 40.0
            } else {
                clip.x + clip.w - 12.0
            };
            let title_max_w = (right_limit - TEXT_X).max(40.0);
            let title_st = ui::Style::new(
                ui::T_SUB * s,
                if selected { ui::INK } else { ui::INK2 },
            );
            let title = ui::ellipsize(font, app.name, title_max_w * s, title_st);
            ui::text_mid(
                canvas,
                w,
                h,
                font,
                &title,
                TEXT_X * s,
                clip.cy() * s,
                title_st,
            );
        }

        // Zero scrollbar clutter.
    }

    // 5. Footer: subtle rule, selected app description, keycap hints.
    let footer_desc = if let Some(app) = all.get(selected_idx) {
        if app.comment.is_empty() {
            app.name
        } else {
            app.comment
        }
    } else {
        "Type to filter installed applications"
    };
    let position = if total > 0 { format!("{} of {total}", selected_idx + 1) } else { String::new() };
    draw_footer(canvas, w, h, font, footer_desc, s, &position);
}

/// Draw the launcher with the video defaults.
pub fn draw_launcher_panel(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &fontdue::Font,
    icon_font: Option<&fontdue::Font>,
    bg_origin: (f32, f32),
) {
    draw_launcher_panel_with_data(
        canvas,
        w,
        h,
        font,
        icon_font,
        &LauncherData::video_defaults(),
        bg_origin,
    );
}

// ---------------------------------------------------------------------------
// Live .desktop apps + interactive launcher state (iter20, pointer /
// keyboard spec). Everything above this section is unchanged: the
// video-default list stays for screenshot diffs. The FUNCTIONAL
// launcher draws `LIVE` instead — real apps scanned once from the
// XDG application directories (so a newly installed app, e.g. the
// Dynamite Settings app with its own .desktop file, appears with no
// extra wiring), filtered live by the typed query.
//
// main.rs drives LIVE from its keyboard/pointer handlers
// (live_push_text / live_backspace / live_reset / live_selected_exec
// / live_row_exec); draw() reads it via live_draw_data. All state is
// behind one Mutex; every caller is on the island's single event-loop
// thread, so the lock is never contended.
// ---------------------------------------------------------------------------

use std::path::PathBuf;

/// One real application from a .desktop file. `name` / `comment` are
/// leaked to 'static at scan time (a few KB, once) so they can fill
/// AppRow's &'static fields without changing the panel's data types;
/// `exec` stays owned and is looked up by name at launch time
/// (exec_for_name) — names are deduplicated case-insensitively at
/// scan time, so the lookup is unambiguous.
pub struct DesktopApp {
    pub name: &'static str,
    pub comment: &'static str,
    pub exec: String,
}

fn leak_str(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// Scan the XDG application directories (user dir first — its
/// entries win name collisions, per the desktop-entry spec). Parses
/// only the [Desktop Entry] group: Name / Comment / Exec, skipping
/// NoDisplay / Hidden entries and non-Application types. Localized
/// Name[xx] lines are ignored; the plain Name= is the display name.
fn scan_desktop_apps() -> Vec<DesktopApp> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut dirs = vec![home.join(".local/share/applications")];
    match std::env::var_os("XDG_DATA_DIRS") {
        Some(x) => {
            for d in std::env::split_paths(&x) {
                dirs.push(d.join("applications"));
            }
        }
        None => {
            dirs.push(PathBuf::from("/usr/local/share/applications"));
            dirs.push(PathBuf::from("/usr/share/applications"));
        }
    }
    let mut out: Vec<DesktopApp> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut seen_files: Vec<std::ffi::OsString> = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut paths: Vec<PathBuf> = rd
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().map(|x| x == "desktop").unwrap_or(false))
            .collect();
        paths.sort();
        for path in paths {
            if let Some(fname) = path.file_name() {
                if seen_files.iter().any(|f| f == fname) {
                    continue;
                }
                seen_files.push(fname.to_os_string());
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let mut in_entry = false;
            let mut name: Option<String> = None;
            let mut comment: Option<String> = None;
            let mut exec: Option<String> = None;
            let mut nodisplay = false;
            let mut hidden = false;
            let mut type_ok = true;
            for raw in text.lines() {
                let line = raw.trim();
                if line.starts_with('[') {
                    in_entry = line == "[Desktop Entry]";
                    continue;
                }
                if !in_entry {
                    continue;
                }
                let Some((k, v)) = line.split_once('=') else { continue };
                let (k, v) = (k.trim(), v.trim());
                match k {
                    "Name" => {
                        if name.is_none() {
                            name = Some(v.to_string());
                        }
                    }
                    "Comment" => {
                        if comment.is_none() {
                            comment = Some(v.to_string());
                        }
                    }
                    "Exec" => {
                        if exec.is_none() {
                            exec = Some(v.to_string());
                        }
                    }
                    "NoDisplay" => nodisplay = v.eq_ignore_ascii_case("true"),
                    "Hidden" => hidden = v.eq_ignore_ascii_case("true"),
                    "Type" => type_ok = v == "Application",
                    _ => {}
                }
            }
            if nodisplay || hidden || !type_ok {
                continue;
            }
            let (Some(name), Some(exec)) = (name, exec) else { continue };
            let key = name.to_lowercase();
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            out.push(DesktopApp {
                name: leak_str(name),
                comment: leak_str(comment.unwrap_or_default()),
                exec,
            });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// The scanned app list, built on first use.
pub fn desktop_apps() -> &'static [DesktopApp] {
    static APPS: std::sync::OnceLock<Vec<DesktopApp>> = std::sync::OnceLock::new();
    APPS.get_or_init(scan_desktop_apps)
}

/// Exec line for an app name (scan-order first match; names are
/// deduplicated, so this is the app's Exec).
pub fn exec_for_name(name: &str) -> Option<&'static str> {
    desktop_apps()
        .iter()
        .find(|a| a.name == name)
        .map(|a| a.exec.as_str())
}

/// Procedural-icon fallback for scanned apps (draw_app_icon tries
/// the real icon by name first; this only covers names with no
/// extracted icon in launcher_icons.rs).
fn app_icon_for(name: &str) -> AppIcon {
    let n = name.to_lowercase();
    if n.contains("bluetooth") {
        AppIcon::Bluetooth
    } else if n.contains("roller") || n.contains("archive") {
        AppIcon::Archive
    } else if n.contains("gimp") || n.contains("image") || n.contains("photo") {
        AppIcon::Brush
    } else if n.contains("cpufreq") || n.contains("cpu") {
        AppIcon::Gauge
    } else if n.contains("brave")
        || n.contains("browser")
        || n.contains("chrom")
        || n.contains("firefox")
    {
        AppIcon::InitialB
    } else {
        AppIcon::Folder
    }
}

/// The interactive launcher data: scanned apps + the live query.
/// Built on first access (that is also when the one-time directory
/// scan happens — a few ms, off the startup path).
static LIVE: std::sync::Mutex<Option<LauncherData>> = std::sync::Mutex::new(None);

fn with_live<R>(f: impl FnOnce(&mut LauncherData) -> R) -> R {
    let mut guard = LIVE.lock().unwrap();
    let data = guard.get_or_insert_with(|| LauncherData {
        apps: desktop_apps()
            .iter()
            .map(|a| AppRow {
                name: a.name,
                comment: a.comment,
                icon: app_icon_for(a.name),
            })
            .collect(),
        query: String::new(),
        selected: 0,
        offset: 0,
    });
    f(data)
}

/// Read the LIVE data (draw path — main.rs's draw() calls
/// draw_launcher_panel_with_data through this).
pub fn live_draw_data<R>(f: impl FnOnce(&LauncherData) -> R) -> R {
    with_live(|d| f(d))
}

/// Number of rows actually drawn right now (visible window size —
/// min(match_count, ROW_COUNT)). main.rs's click hit-test uses this
/// so clicks land on the STRETCHED rows iter86 draws (see
/// `launcher_layout_for_count`); 0 when nothing matches.
pub fn live_visible_count() -> usize {
    with_live(|d| d.match_count().min(ROW_COUNT))
}

/// Fresh search: empty query, selection back to the top result.
/// Called on launcher entry, after a launch, and on Esc.
pub fn live_reset() {
    with_live(|d| {
        d.query.clear();
        d.selected = 0;
        d.offset = 0;
    });
}

/// Append typed text to the query; selection resets to the top.
pub fn live_push_text(s: &str) {
    with_live(|d| {
        d.query.push_str(s);
        d.selected = 0;
        d.offset = 0;
    });
}

/// Delete the last query character (char-safe); selection resets.
pub fn live_backspace() {
    with_live(|d| {
        d.query.pop();
        d.selected = 0;
        d.offset = 0;
    });
}

/// Move the keyboard selection one row (dir -1 up / +1 down),
/// clamped at both ends (no wrap); the window follows so the
/// selected row stays visible. Iter39 a10; shared math in
/// `crate::selection` (same semantics as the Clipboard's
/// `clip_move_selection`). Returns true iff the selection (or its
/// window) actually moved — false at the clamped edge. Iter112:
/// on_wheel uses this to tell a real list scroll from a swallowed
/// notch at the edge, so the wheel can leave the Launcher by
/// cycling menus instead of no-opping (iter110 up2).
pub fn live_move_selection(dir: i32) -> bool {
    with_live(|d| {
        let count = d.match_count();
        let (sel, off) =
            crate::selection::move_by(d.selected, d.offset, dir, count, ROW_COUNT);
        let moved = (sel, off) != (d.selected, d.offset);
        d.selected = sel;
        d.offset = off;
        moved
    })
}

/// Exec line of the currently selected (top) filtered result.
pub fn live_selected_exec() -> Option<String> {
    // Defensive clamp: `selected` is maintained by move/reset, but a
    // list that shrank under it must not make Enter a silent no-op
    // for a valid top row — clamp to the last match instead.
    let name = with_live(|d| {
        let rows = d.filtered_all();
        let idx = d.selected.min(rows.len().saturating_sub(1));
        rows.get(idx).map(|r| r.name)
    })?;
    exec_for_name(name).map(|e| e.to_string())
}

/// Exec line of filtered row `idx` (index into the FULL filtered
/// list — NOT a visible slot; see `live_visible_row_exec`).
pub fn live_row_exec(idx: usize) -> Option<String> {
    let name = with_live(|d| d.filtered_all().get(idx).map(|r| r.name))?;
    exec_for_name(name).map(|e| e.to_string())
}

/// Exec line of VISIBLE row `i` (mouse click on a drawn row):
/// the drawn window starts at `offset`, so visible i is filtered
/// index `offset + i`. The click site in main.rs must call this,
/// not `live_row_exec`, once scrolling exists (see §6.4 K9).
pub fn live_visible_row_exec(visible: usize) -> Option<String> {
    let idx = with_live(|d| d.offset + visible);
    live_row_exec(idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data_with_names(names: &[&'static str]) -> LauncherData {
        LauncherData {
            apps: names
                .iter()
                .map(|n| AppRow {
                    name: n,
                    comment: "",
                    icon: AppIcon::Folder,
                })
                .collect(),
            query: String::new(),
            selected: 0,
            offset: 0,
        }
    }

    #[test]
    fn filtered_windows_by_offset() {
        let mut d = data_with_names(&["a", "b", "c", "d", "e", "f", "g", "h"]);
        assert_eq!(d.match_count(), 8);
        assert_eq!(d.max_offset(), 2);
        assert_eq!(d.filtered().len(), 6);
        assert_eq!(d.filtered()[0].name, "a");
        d.offset = 2;
        assert_eq!(d.filtered().len(), 6);
        assert_eq!(d.filtered()[0].name, "c");
        assert_eq!(d.filtered()[5].name, "h");
    }

    #[test]
    fn filtered_all_is_unwindowed_and_sorted() {
        let d = data_with_names(&["Banana", "apple", "Cherry"]);
        let all = d.filtered_all();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].name, "apple");
        assert_eq!(all[1].name, "Banana");
        assert_eq!(all[2].name, "Cherry");
    }

    #[test]
    fn layout_for_count_six_is_legacy() {
        // 6+ visible rows: byte-identical to the pre-iter86 layout.
        let legacy = launcher_layout_for_count(ROW_COUNT);
        for n in [6, 7, 37] {
            let l = launcher_layout_for_count(n);
            for i in 0..ROW_COUNT {
                assert_eq!(l.rows[i].y, legacy.rows[i].y, "n={n} row {i} y");
                assert_eq!(l.rows[i].h, legacy.rows[i].h, "n={n} row {i} h");
                assert_eq!(l.icon_slots[i].y, legacy.icon_slots[i].y);
            }
            assert_eq!(l.name_top_off, NAME_TOP_OFF);
            assert_eq!(l.comment_top_off, COMMENT_TOP_OFF);
        }
    }

    #[test]
    fn layout_for_count_stretches_to_block_bottom() {
        // 1..5 rows tile the whole row block: first row at 74, last
        // row bottom at 353.5, no gaps, text/icon centred per row.
        for n in 1..ROW_COUNT {
            let l = launcher_layout_for_count(n);
            assert!((l.rows[0].y - ROW_Y0).abs() < 0.001, "n={n}");
            assert!(
                (l.rows[n - 1].y + l.rows[n - 1].h - ROW_BLOCK_BOTTOM).abs() < 0.01,
                "n={n}: last row bottom {} != {ROW_BLOCK_BOTTOM}",
                l.rows[n - 1].y + l.rows[n - 1].h
            );
            for i in 1..n {
                assert!(
                    (l.rows[i].y - (l.rows[i - 1].y + l.rows[i - 1].h)).abs() < 0.01,
                    "n={n}: gap before row {i}"
                );
                assert_eq!(l.rows[i].h, l.rows[0].h, "n={n}: uneven rows");
            }
            // Name+comment block (26 px) vertically centred in the row.
            assert!(
                (l.name_top_off + TEXT_BLOCK_H / 2.0 - l.rows[0].h / 2.0).abs() < 0.01,
                "n={n}: text not centred"
            );
            assert_eq!(l.comment_top_off - l.name_top_off, COMMENT_TOP_OFF - NAME_TOP_OFF);
            // Icon slot centred in its row.
            assert!((l.icon_slots[0].cy() - (l.rows[0].y + l.rows[0].h / 2.0)).abs() < 0.01);
            // Unused slots are zero rects (hit-test never matches).
            for i in n..ROW_COUNT {
                assert_eq!(l.rows[i].h, 0.0, "n={n}: slot {i} not zeroed");
            }
        }
    }

    #[test]
    fn layout_for_count_zero_is_empty() {
        let l = launcher_layout_for_count(0);
        assert!(l.rows.iter().all(|r| r.h == 0.0));
        assert!(l.icon_slots.iter().all(|s| s.h == 0.0));
    }

    #[test]
    fn highlight_band_hugs_content_when_rows_stretch() {
        // iter115 (8): the band is the 42 px row height, centred
        // in the stretched row — never the whole viewport.
        for n in 1..ROW_COUNT {
            let l = launcher_layout_for_count(n);
            let band = selection_highlight_rect(l.rows[0]);
            assert_eq!(band.h, ROW_H, "n={n}: band height");
            assert_eq!(band.x, l.rows[0].x, "n={n}: band x");
            assert_eq!(band.w, l.rows[0].w, "n={n}: band w");
            assert!(
                (band.cy() - (l.rows[0].y + l.rows[0].h / 2.0)).abs() < 0.01,
                "n={n}: band not centred in stretched row"
            );
            // Icon slot and name+comment block sit inside the band.
            assert!(l.icon_slots[0].y >= band.y - 0.01);
            assert!(l.icon_slots[0].y + l.icon_slots[0].h <= band.y + band.h + 0.01);
            assert!(l.rows[0].y + l.name_top_off >= band.y - 0.01);
            assert!(
                l.rows[0].y + l.name_top_off + TEXT_BLOCK_H <= band.y + band.h + 0.01,
                "n={n}: text block escapes the band"
            );
        }
        // 6 rows: band IS the row rect (no behaviour change).
        let l = launcher_layout_for_count(ROW_COUNT);
        for i in 0..ROW_COUNT {
            let band = selection_highlight_rect(l.rows[i]);
            assert_eq!(band.x, l.rows[i].x);
            assert_eq!(band.y, l.rows[i].y);
            assert_eq!(band.w, l.rows[i].w);
            assert_eq!(band.h, l.rows[i].h);
        }
    }

    #[test]
    fn live_list_filters_by_name_substring() {
        // No LIVE mutation: a LOCAL LauncherData built from the real
        // scanned list, so this never races the LIVE-touching test.
        // Surface-only assertions (gated on the 37-app list).
        let apps: Vec<AppRow> = desktop_apps()
            .iter()
            .map(|a| AppRow {
                name: a.name,
                comment: a.comment,
                icon: app_icon_for(a.name),
            })
            .collect();
        if apps.len() != 37 {
            return; // not the Surface list; nothing to assert here
        }
        let mut d = LauncherData {
            apps,
            query: String::new(),
            selected: 0,
            offset: 0,
        };
        assert_eq!(d.filtered_all()[6].name, "Dynamite Settings");
        assert_eq!(d.filtered_all()[36].name, "Zeron");
        d.query = "dynamite".to_string();
        assert_eq!(d.match_count(), 1);
        assert_eq!(d.filtered()[0].name, "Dynamite Settings");
        // One match -> one stretched row filling the whole block.
        let l = launcher_layout_for_count(d.filtered().len());
        assert!((l.rows[0].y + l.rows[0].h - ROW_BLOCK_BOTTOM).abs() < 0.01);
        d.query = "FOOT".to_string(); // case-insensitive
        assert_eq!(d.match_count(), 3); // Foot, Foot Client, Foot Server
        d.query = "xgps".to_string();
        assert_eq!(d.match_count(), 2);
        d.query = "zzz-no-such-app".to_string();
        assert_eq!(d.match_count(), 0);
        assert!(d.filtered().is_empty());
        d.query = String::new();
        assert_eq!(d.match_count(), 37);
    }

    #[test]
    fn query_filters_and_window_resets() {
        let mut d = data_with_names(&["Firefox", "Files", "Foot"]);
        d.query = "f".to_string();
        assert_eq!(d.match_count(), 3);
        d.query = "foot".to_string();
        assert_eq!(d.match_count(), 1);
        assert_eq!(d.filtered()[0].name, "Foot");
    }

    #[test]
    fn live_move_selection_scrolls_to_settings() {
        // Environment-proof: only asserts when the machine actually
        // has more than one app (the Surface has 37; a bare VM may
        // have none). live_reset first — the LIVE static is shared,
        // and this is the ONLY test in this module that touches it
        // (the other tests build LOCAL LauncherData instead).
        live_reset();
        let count = with_live(|d| d.match_count());
        if count < 7 {
            return; // nothing to scroll on this machine; not a failure
        }
        for _ in 0..6 {
            live_move_selection(1);
        }
        let (sel, off) = with_live(|d| (d.selected, d.offset));
        assert_eq!((sel, off), (6, 1));
        // Iter86 (Surface 37-app list only): the LAST app is
        // reachable — 30 more downs land on index 36 with the
        // window at max offset 31, highlight still visible.
        if count == 37 {
            for _ in 0..30 {
                live_move_selection(1);
            }
            let (sel, off) = with_live(|d| (d.selected, d.offset));
            assert_eq!((sel, off), (36, 31));
            // Iter112: bottom edge — down moves nothing there, up moves.
            assert!(!live_move_selection(1));
            assert!(live_move_selection(-1));
            assert_eq!(with_live(|d| (d.selected, d.offset)), (35, 31));
            assert_eq!(with_live(|d| d.filtered_all()[36].name), "Zeron");
            assert_eq!(
                with_live(|d| d.filtered_all()[6].name),
                "Dynamite Settings"
            );
            // Search path: typing filters the full list and resets
            // the selection to the top result.
            live_push_text("dynamite");
            assert_eq!(with_live(|d| d.match_count()), 1);
            assert_eq!(
                with_live(|d| d.filtered()[0].name),
                "Dynamite Settings"
            );
            assert_eq!(live_visible_count(), 1);
            for _ in 0..8 {
                // "dynamite" is 8 chars: clear the query entirely.
                live_backspace();
            }
            assert_eq!(with_live(|d| d.match_count()), 37);
            // Iter112: top edge — after clearing the query the full
            // 37-app list is back with the selection on the top row.
            assert!(!live_move_selection(-1)); // top edge: up moves nothing
            assert!(live_move_selection(1)); // one row down moves
            assert!(live_move_selection(-1)); // ...and back up moves too
            assert!(!live_move_selection(-1)); // top again: up is an edge
        }
        live_reset();
    }

    #[test]
    fn renders_obsidian_glass_layout_and_empty_state() {
        let font = crate::ui_font();
        let mut canvas = vec![0u8; (PANEL_W * PANEL_H * 4) as usize];
        draw_launcher_panel(&mut canvas, PANEL_W, PANEL_H, font, None, (0.0, 0.0));

        // Top-left corner outside rounded capsule stays transparent.
        assert_eq!(canvas[3], 0);
        // Interior pixel near bottom footer is opaque obsidian slate (not #000000).
        let bot_i = ((PANEL_H as usize - 6) * PANEL_W as usize + 250) * 4;
        assert_eq!(canvas[bot_i + 3], 255);
        assert!(canvas[bot_i] > 0 || canvas[bot_i + 1] > 0 || canvas[bot_i + 2] > 0);
        // 3 px sapphire bar on selected row 0 has blue > red.
        let bar_i = ((ROW_Y0 as usize + 19) * PANEL_W as usize + 19) * 4;
        assert!(canvas[bar_i] > canvas[bar_i + 2], "sapphire bar B <= R");

        // Query with no matches renders empty state cleanly.
        let mut empty_data = LauncherData::video_defaults();
        empty_data.query = "zzz-nomatch".to_string();
        draw_launcher_panel_with_data(&mut canvas, PANEL_W, PANEL_H, font, None, &empty_data, (0.0, 0.0));
    }
}
