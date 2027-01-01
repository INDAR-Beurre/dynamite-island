//! Looks for the menus, to choose between.
//!
//! `Classic` is the island's own design and lives in the panel modules. Every
//! other style is one file in here that draws all eight menus from scratch.
//! A style gets plain data (`View`) and a canvas (`Ui`), and says where things
//! can be pressed while it draws them, so what is drawn and what reacts can
//! not drift apart.
//!
//! Everything else, from the pill to notifications and dictation, is laid out
//! in `small` and put together from the parts a style supplies.

mod kit;
mod view;

mod manga;
mod orbit;
mod paper;
mod pixel;
mod pixel_art;
mod small;
mod solid;

pub use kit::*;
pub use small::{Tile, bare, frame_width, ink, tile, time_tile, two_lines, Small, Tone, BARS};
use small::{List, Parts, Say, Sign};
pub use view::*;

use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::theme_engine::ThemePalette;
use crate::IslandState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel { ControlCenter, Music, Calendar, Launcher, Clipboard, Wallpaper, Themes, Power }

impl Panel {
    pub const ALL: [Panel; 8] = [Panel::ControlCenter, Panel::Music, Panel::Calendar, Panel::Launcher,
                                 Panel::Clipboard, Panel::Wallpaper, Panel::Themes, Panel::Power];

    pub fn of(state: IslandState) -> Option<Self> {
        Some(match state {
            IslandState::ControlCenter => Self::ControlCenter,
            IslandState::Music => Self::Music,
            IslandState::Calendar => Self::Calendar,
            IslandState::Launcher => Self::Launcher,
            IslandState::Clipboard => Self::Clipboard,
            IslandState::Wallpaper => Self::Wallpaper,
            IslandState::Themes => Self::Themes,
            IslandState::Power => Self::Power,
            _ => return None,
        })
    }
}

/// What pressing an area does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    /// Control Center switch by its index in `Cc::toggles`. The third one,
    /// Bluetooth, opens its submenu.
    Toggle(usize),
    /// Set a level by pressing or dragging along a track.
    Slide(Slide),
    DisplaySettings,
    SoundOutputs,
    Notifications,
    /// Power profile 0..3.
    Profile(usize),
    /// Launcher / clipboard row, counted from the first one in the view.
    Launch(usize),
    Clip(usize),
    /// Previous (-1) or next (1) month.
    Month(i32),
    /// 0 previous, 1 play or pause, 2 next.
    Transport(u8),
    /// Apply a wallpaper by `Wall::index`.
    Wallpaper(usize),
    /// Move the selection without applying.
    BrowseWalls(i32),
    /// Apply a theme by `Theme::index`.
    Theme(usize),
    ThemeAuto,
    ThemeAccent,
    ThemeUndo,
    /// Switch to the next style.
    NextStyle,
    /// Session action by its index in `Power::actions`.
    Session(usize),
}

/// A level control: 0 = display, 1 = sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slide { pub which: u8, pub track: Track }

/// Panel-local logical px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Track {
    /// Empty at `x0`, full at `x1`.
    Across { x0: f32, x1: f32 },
    /// Empty at `y0` (the lower end), full at `y1`.
    Up { y0: f32, y1: f32 },
    /// Empty at angle `from`, full at `from + sweep`. Radians, 0 to the
    /// right, growing clockwise as on screen.
    Dial { cx: f32, cy: f32, from: f32, sweep: f32 },
}

impl Track {
    pub fn level(self, x: f32, y: f32) -> f32 {
        match self {
            Self::Across { x0, x1 } => ((x - x0) / (x1 - x0)).clamp(0.0, 1.0),
            Self::Up { y0, y1 } => ((y - y0) / (y1 - y0)).clamp(0.0, 1.0),
            Self::Dial { cx, cy, from, sweep } => {
                use std::f32::consts::TAU;
                let turn = ((y - cy).atan2(x - cx) - from) * sweep.signum();
                let a = turn.rem_euclid(TAU);
                let full = sweep.abs();
                // In the gap at the bottom the nearer end counts.
                if a <= full { a / full } else if a - full < TAU - a { 1.0 } else { 0.0 }
            }
        }
    }
}

/// The outline of a menu near its corners. Shared by the open menu, the shape
/// while it grows out of the pill, and its shadow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Corners {
    Round,
    /// Cut off at 45 degrees.
    Cut,
    /// A staircase with steps of this many logical px.
    Steps(f32),
}

impl Corners {
    /// How far the outline is set in, `y` below the top (or above the bottom)
    /// edge of a shape with corners of size `r`. All in the same unit; `step`
    /// is the unit's length of one logical px.
    pub fn inset(self, r: f32, y: f32, step: f32) -> f32 {
        if y >= r { return 0.0; }
        let round = |y: f32| r - (y * (2.0 * r - y)).max(0.0).sqrt();
        match self {
            Self::Round => round(y),
            Self::Cut => r - y,
            Self::Steps(n) => {
                let u = (n * step).max(1.0);
                (round(((y / u).floor() + 0.5) * u) / u).round() * u
            }
        }
    }
}

/// How the island moves in this style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moves {
    /// Added to the damping of the shape's spring: below 0 bouncier, above 0
    /// calmer. Useful range -0.2..=0.4.
    pub damping: f32,
    /// Everything that travels sits on a grid of this many logical px. 0 = off.
    pub grid: f32,
}

pub trait Style: Sync {
    /// Lower-case word used in the config file and on the socket.
    fn id(&self) -> &'static str;
    /// The name people see.
    fn name(&self) -> &'static str;

    /// Colours of this style for the current wallpaper. `lead` and `second`
    /// are the two colours the wallpaper is remembered by; `background` is
    /// what a menu is filled with. The result may be light.
    fn skin(&self, wall: &ThemePalette) -> ThemePalette;

    /// Menu size in logical px. `rows` is the number of visible results in
    /// the launcher and the clipboard (0 = empty state), else 0. At most
    /// 1000 x 600.
    fn size(&self, panel: Panel, rows: usize) -> (u32, u32);
    fn radius(&self, panel: Panel) -> f32;
    fn corners(&self) -> Corners { Corners::Round }
    /// A line along the outline: width in logical px, and its colour.
    fn frame(&self) -> Option<(f32, [u8; 3])> { None }
    fn moves(&self) -> Moves { Moves { damping: 0.0, grid: 0.0 } }

    /// Draw a whole menu. The canvas is already filled with the background;
    /// corners and frame are applied afterwards.
    fn draw(&self, ui: &mut Ui, view: &View);

    /// What its small surfaces and lists are made of.
    fn parts(&self) -> &dyn Parts;
}

/// Every style but Classic, in the order they are offered.
static STYLES: &[&dyn Style] = &[&solid::Solid, &pixel::Pixel, &paper::Paper, &manga::Manga, &orbit::Orbit];

/// 0 = Classic, else an index into `STYLES` plus one.
static CURRENT: AtomicUsize = AtomicUsize::new(0);

pub fn current() -> Option<&'static dyn Style> {
    STYLES.get(CURRENT.load(Ordering::Relaxed).wrapping_sub(1)).copied()
}

pub fn current_name() -> &'static str { current().map_or("Classic", |s| s.name()) }
pub fn current_id() -> &'static str { current().map_or("classic", |s| s.id()) }

pub fn find(id: &str) -> Option<usize> {
    let id = id.trim().to_ascii_lowercase();
    if id.is_empty() || id == "classic" { return Some(0); }
    STYLES.iter().position(|s| s.id() == id).map(|i| i + 1)
}

/// Change the look. Unknown names mean Classic. Returns true if it changed.
pub fn select(id: &str) -> bool {
    let to = find(id).unwrap_or(0);
    let changed = CURRENT.swap(to, Ordering::Relaxed) != to;
    if changed {
        HITS.with_borrow_mut(|h| h.areas.clear());
    }
    changed
}

pub fn next_id(dir: i32) -> &'static str {
    let n = STYLES.len() as i32 + 1;
    let i = (CURRENT.load(Ordering::Relaxed) as i32 + dir).rem_euclid(n) as usize;
    if i == 0 { "classic" } else { STYLES[i - 1].id() }
}

/// The style that draws `state`, unless that is Classic's job.
pub fn active(state: IslandState) -> Option<(&'static dyn Style, Panel)> {
    let style = current()?;
    let panel = Panel::of(state)?;
    if panel == Panel::ControlCenter
        && (crate::controlcenter_panel::cc_bt_submenu_open() || crate::controlcenter_panel::cc_sound_submenu_open())
    {
        return None;
    }
    Some((style, panel))
}

pub fn size(state: IslandState) -> Option<(u32, u32)> {
    let (style, panel) = active(state)?;
    let rows = match panel {
        Panel::Launcher => crate::launcher_panel::live_visible_count(),
        Panel::Clipboard => crate::clipboard_panel::visible_row_count(),
        _ => 0,
    };
    Some(style.size(panel, rows))
}

/// The current style, if it has a say in how `state` looks.
pub fn dressed(state: IslandState) -> Option<&'static dyn Style> {
    current().filter(|_| state != IslandState::Lockscreen)
}

pub fn radius(state: IslandState) -> Option<f32> {
    if let Some((s, p)) = active(state) { return Some(s.radius(p)); }
    let s = dressed(state)?;
    Some(if List::of(state).is_some() { s.radius(Panel::Launcher).min(28.0) } else {
        let h = state.size().1 as f32;
        s.parts().bend(h).min(h * 0.5)
    })
}

pub fn corners(state: IslandState) -> Corners { dressed(state).map_or(Corners::Round, |s| s.corners()) }

pub fn moves() -> Moves { current().map_or(Moves { damping: 0.0, grid: 0.0 }, |s| s.moves()) }

/// Ink for the time when it is written over the pill, None in Classic.
pub fn ink_on_pill() -> Option<[u8; 3]> { current().map(|s| s.skin(&crate::design::palette()).foreground) }

/// Fill of an open menu.
pub fn background(state: IslandState) -> [u8; 3] {
    let wall = crate::design::palette();
    dressed(state).map_or(wall.background, |s| s.skin(&wall).background)
}

/// Fill, rim and chevron of the round buttons beside an open menu.
pub fn discs(state: IslandState) -> [[u8; 3]; 3] {
    let Some(style) = dressed(state) else { return crate::CLASSIC_DISCS };
    let p = style.skin(&crate::design::palette());
    [p.background, style.frame().map_or(p.border, |f| f.1), p.foreground]
}

struct Hits { panel: Panel, areas: Vec<(Rect, Hit)> }

thread_local! {
    static HITS: RefCell<Hits> = const { RefCell::new(Hits { panel: Panel::Music, areas: Vec::new() }) };
}

/// Draw `state` in the current style. False if Classic has to do it.
pub fn draw(canvas: &mut [u8], w: u32, h: u32, state: IslandState, font: &fontdue::Font, icons: Option<&fontdue::Font>,
            month: i32, wall: usize, theme: usize) -> bool {
    let pill = match state {
        IslandState::Collapsed => Some(Small::Pill { time: &crate::hhmm(), battery: None }),
        IslandState::Lock => Some(Small::Lock),
        _ => None,
    };
    if let Some(v) = pill {
        let (lw, lh) = state.size();
        let s = w as f32 / lw as f32;
        let Some(t) = tile(&v, lw as f32, lh as f32, s, font, 1.0) else { return false };
        // Both are measured out of the same logical size.
        let n = canvas.len().min(t.px.len());
        canvas[..n].copy_from_slice(&t.px[..n]);
        return true;
    }
    if let Some(style) = dressed(state) {
        if let Some(list) = List::of(state) {
            small::draw_list(canvas, w, h, style, list, font, icons, state.radius(), None);
            return true;
        }
    }
    let Some((style, panel)) = active(state) else { return false };
    let view = View::live(panel, month, wall, theme);
    let areas = draw_view(canvas, w, h, style, panel, &view, font, icons);
    HITS.with_borrow_mut(|k| { k.panel = panel; k.areas = areas; });
    true
}

#[allow(clippy::too_many_arguments)]
pub fn ids() -> impl Iterator<Item = &'static str> { STYLES.iter().map(|s| s.id()) }

/// The Control Center of the current style with `d` in it, at `s` times its
/// size. None for Classic.
pub fn control_center(d: &crate::controlcenter_panel::ControlCenterData, s: u32, font: &fontdue::Font, icons: Option<&fontdue::Font>) -> Option<(u32, u32, Vec<u8>)> {
    let style = current()?;
    let (w, h) = style.size(Panel::ControlCenter, 0);
    let (w, h) = (w * s, h * s);
    let mut px = vec![0u8; (w * h * 4) as usize];
    draw_view(&mut px, w, h, style, Panel::ControlCenter, &View::ControlCenter(Cc::from(d, 1)), font, icons);
    Some((w, h, px))
}

fn draw_view(canvas: &mut [u8], w: u32, h: u32, style: &dyn Style, panel: Panel, view: &View,
             font: &fontdue::Font, icons: Option<&fontdue::Font>) -> Vec<(Rect, Hit)> {
    crate::design::verbatim(|| {
        let rows = match view {
            View::Launcher(v) => v.rows.len(),
            View::Clipboard(v) => v.rows.len(),
            _ => 0,
        };
        let size = style.size(panel, rows);
        let s = w as f32 / size.0 as f32;
        let skin = style.skin(&crate::design::palette());
        let mut ui = Ui::new(canvas, w, h, s, skin, font, icons);
        let bg = ui.pal.background;
        for px in ui.canvas.chunks_exact_mut(4) { px.copy_from_slice(&[bg[2], bg[1], bg[0], 255]); }
        style.draw(&mut ui, view);
        let areas = std::mem::take(&mut ui.areas);
        shape(canvas, w as i32, h as i32, style.corners(), style.radius(panel) * s, s, style.frame());
        areas
    })
}

/// Cut a full rectangle to its outline and draw the frame along it.
fn shape(canvas: &mut [u8], w: i32, h: i32, corners: Corners, r: f32, s: f32, frame: Option<(f32, [u8; 3])>) {
    for y in 0..h {
        let line = &mut canvas[(y * w * 4) as usize..][..(w * 4) as usize];
        let edge = y.min(h - 1 - y) as f32 + 0.5;
        if let Some((width, rgb)) = frame { frame_row(line, 0, w, edge, corners, r, s, width, rgb); }
        let inset = corners.inset(r, edge, s);
        let clear = inset.floor() as i32;
        for x in 0..clear.min(w / 2) {
            line[(x * 4) as usize..][..4].fill(0);
            line[((w - 1 - x) * 4) as usize..][..4].fill(0);
        }
        let part = 1.0 - (inset - clear as f32);
        if part < 1.0 && clear < w / 2 {
            for x in [clear, w - 1 - clear] {
                for c in &mut line[(x * 4) as usize..][..4] { *c = (*c as f32 * part).round() as u8; }
            }
        }
    }
}

/// One row of the frame: `edge` px from the nearer horizontal edge, for a
/// shape from `x0` to `x1` in `line`.
#[allow(clippy::too_many_arguments)]
pub fn frame_row(line: &mut [u8], x0: i32, x1: i32, edge: f32, corners: Corners, r: f32, s: f32, width: f32, rgb: [u8; 3]) {
    let t = width * s;
    let half = (x1 - x0) as f32 * 0.5;
    let outer = corners.inset(r, edge, s);
    let inner = if edge <= t { half + 1.0 } else {
        let k = if corners == Corners::Cut { 0.586 } else { 1.0 };
        t + corners.inset((r - t * k).max(0.0), edge - t, s)
    };
    let w = line.len() as i32 / 4;
    for i in outer.floor() as i32..(inner.ceil() as i32).min(half.ceil() as i32) {
        let a = (inner - i as f32).clamp(0.0, 1.0);
        for x in [x0 + i, x1 - 1 - i] {
            if x < 0 || x >= w { continue; }
            let p = &mut line[(x * 4) as usize..][..4];
            for c in 0..3 { p[c] = (rgb[2 - c] as f32 * a + p[c] as f32 * (1.0 - a)).round() as u8; }
        }
    }
}

/// The control at a panel-local position, as last drawn. The one drawn last
/// is on top.
pub fn hit(state: IslandState, x: f32, y: f32) -> Option<Hit> {
    HITS.with_borrow(|k| {
        if Panel::of(state) != Some(k.panel) { return None; }
        k.areas.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, h)| *h)
    })
}

/// Middle of the first control in the menu last drawn that `want` accepts.
#[cfg(test)]
pub fn middle(want: impl Fn(&Hit) -> bool) -> Option<(f32, f32)> {
    HITS.with_borrow(|k| k.areas.iter().find(|(_, h)| want(h)).map(|(r, _)| (r.cx(), r.cy())))
}

/// The track of level `which` in the menu last drawn, for dragging.
pub fn track(which: u8) -> Option<Track> {
    HITS.with_borrow(|k| k.areas.iter().find_map(|(_, h)| match h {
        Hit::Slide(s) if s.which == which => Some(s.track),
        _ => None,
    }))
}

#[cfg(test)]
mod tests;
/// Tests that choose a style or a palette take turns.
#[cfg(test)]
pub fn test_lock() -> std::sync::MutexGuard<'static, ()> { tests::PALETTE.lock().unwrap_or_else(|e| e.into_inner()) }
