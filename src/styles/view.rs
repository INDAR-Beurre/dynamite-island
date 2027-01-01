//! What there is to show, without a word about how.

use std::sync::Arc;

use super::Panel;
use crate::controlcenter_panel as cc;

pub enum View {
    ControlCenter(Cc),
    Music(Song),
    Calendar(Month),
    Launcher(Apps),
    Clipboard(Clips),
    Wallpaper(Walls),
    Themes(Themes),
    Power(Power),
}

pub struct Toggle {
    pub name: &'static str,
    /// Icon name for `Ui::icon`.
    pub icon: &'static str,
    /// "Home", "Off", "No adapter".
    pub state: String,
    pub on: bool,
}

pub struct Cc {
    /// "20:44", or "8:44" on a 12-hour clock.
    pub time: String,
    /// "Thursday", "31 December".
    pub weekday: &'static str,
    pub date: String,
    /// Wi-Fi, caffeine8, Bluetooth, Night light.
    pub toggles: Vec<Toggle>,
    /// `None` when there is no such device.
    pub display: Option<f32>,
    pub sound: Option<f32>,
    pub battery: Option<u8>,
    /// "On battery", "Plugged in · 45 W".
    pub power_source: Option<String>,
    /// `None` when unknown.
    pub unread: Option<u32>,
    /// Index into `PROFILES`.
    pub profile: usize,
}
pub const PROFILES: [&str; 3] = ["Saver", "Balanced", "Performance"];

pub struct Song {
    /// `None` title: nothing is playing.
    pub title: Option<String>,
    pub artist: Option<String>,
    pub playing: bool,
    /// 0..1
    pub progress: f32,
    pub elapsed: String,
    pub total: String,
    /// Cover as `COVER` x `COVER` RGBA.
    pub cover: Option<Arc<[u8]>>,
    pub time: String,
    pub weekday: &'static str,
    pub date: String,
}
pub const COVER: usize = 160;

pub struct Month {
    /// "December", 12, 2026
    pub name: &'static str,
    pub number: u32,
    pub year: i32,
    /// Monday first. The flag: belongs to this month.
    pub days: [[(u32, bool); 7]; 6],
    /// Row and column of today, if this month is showing it.
    pub today: Option<(usize, usize)>,
    /// Always today, whatever month is showing.
    pub weekday: &'static str,
    pub day: u32,
}
pub const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

pub struct App {
    pub name: &'static str,
    /// 24 x 24 RGBA. Without one, draw the first letter.
    pub icon: Option<&'static [u8]>,
}

pub struct Apps {
    pub query: String,
    /// At most 6, starting at `offset` of `total` matches.
    pub rows: Vec<App>,
    pub offset: usize,
    pub total: usize,
    /// Row in `rows`.
    pub selected: usize,
}

pub struct Clip {
    /// First line of the text, or something like "[image 640x480]".
    pub label: String,
    /// "Text · 24 chars · #12"
    pub about: String,
    /// 32 x 32 RGBA for images.
    pub image: Option<Vec<u8>>,
}

pub struct Clips {
    pub query: String,
    /// At most 8, starting at `offset` of `total` matches.
    pub rows: Vec<Clip>,
    pub offset: usize,
    pub total: usize,
    pub selected: usize,
}

#[derive(Clone)]
pub struct Wall {
    pub index: usize,
    pub name: String,
    pub theme: String,
}

impl Wall {
    /// RGBA pixels, width, height. The large one is 225 x 138, the small one
    /// 154 x 96. Reads the file once and keeps it in a bounded cache.
    pub fn thumb(&self, large: bool) -> Option<(Arc<[u8]>, u32, u32)> {
        let (w, h) = if large { (225, 138) } else { (154, 96) };
        crate::library::thumb_rgba(&self.name, w).map(|px| (px, w, h))
    }
}

pub struct Walls {
    pub query: String,
    /// The selected wallpaper in the middle and three on either side, wrapping
    /// around. With few matches the same one can appear twice. Empty when
    /// nothing matches.
    pub around: Vec<Wall>,
    /// 1-based place of the selected one among `matches`.
    pub place: usize,
    pub matches: usize,
    pub total: usize,
    /// Index of the wallpaper on the desktop.
    pub applied: Option<usize>,
}
/// Position of the selected wallpaper in `Walls::around`.
pub const MIDDLE: usize = 3;

pub struct Theme {
    pub index: usize,
    /// "Tokyo Night"
    pub name: String,
    pub colours: [[u8; 3]; 6],
    pub wallpapers: usize,
    /// First wallpaper, for a picture.
    pub cover: Option<Wall>,
}

pub struct Themes {
    pub query: String,
    /// The selected one first, then the following, wrapping. At most 5.
    pub rows: Vec<Theme>,
    pub place: usize,
    pub matches: usize,
    pub total: usize,
    /// Colours follow the wallpaper.
    pub auto: bool,
    /// Name of the style in use.
    pub style: &'static str,
}

pub struct Action { pub name: &'static str, pub icon: &'static str }

pub struct Power {
    /// Sleep, Log out, Lock, Restart, Power off. Lock is the harmless default.
    pub actions: [Action; 5],
    /// "2 h 14 min"
    pub uptime: String,
}

pub(crate) fn clock_of(secs: u64) -> String { format!("{}:{:02}", secs / 60, secs % 60) }

pub(crate) fn pretty(name: &str) -> String {
    name.split(['-', '_', ' ']).filter(|w| !w.is_empty()).map(|w| {
        let mut c = w.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
    }).collect::<Vec<String>>().join(" ")
}

fn today() -> (&'static str, String) {
    let (y, m, d) = crate::calendar_panel::local_today();
    (WEEKDAYS[crate::calendar_panel::weekday(y, m, d)], format!("{d} {}", crate::calendar_panel::MONTH_NAMES[m as usize - 1]))
}

impl View {
    pub fn panel(&self) -> Panel {
        match self {
            Self::ControlCenter(_) => Panel::ControlCenter,
            Self::Music(_) => Panel::Music,
            Self::Calendar(_) => Panel::Calendar,
            Self::Launcher(_) => Panel::Launcher,
            Self::Clipboard(_) => Panel::Clipboard,
            Self::Wallpaper(_) => Panel::Wallpaper,
            Self::Themes(_) => Panel::Themes,
            Self::Power(_) => Panel::Power,
        }
    }

    pub fn live(panel: Panel, month: i32, wall: usize, theme: usize) -> Self {
        match panel {
            Panel::ControlCenter => Self::ControlCenter(Cc::from(&cc::ControlCenterData::live(), cc::live_power_level() as usize)),
            Panel::Music => Self::Music(Song::from(crate::music_panel::live_cached())),
            Panel::Calendar => Self::Calendar(Month::shifted(month)),
            Panel::Launcher => Self::Launcher(crate::launcher_panel::live_draw_data(Apps::from)),
            Panel::Clipboard => Self::Clipboard(crate::clipboard_panel::view()),
            Panel::Wallpaper => Self::Wallpaper(Walls::live(wall)),
            Panel::Themes => Self::Themes(Themes::live(theme)),
            Panel::Power => Self::Power(Power::live()),
        }
    }
}

impl Cc {
    pub fn from(d: &cc::ControlCenterData, profile: usize) -> Self {
        let (weekday, date) = today();
        let toggles = cc::TOGGLES.iter().enumerate().map(|(i, def)| Toggle {
            name: ["Wi-Fi", "Caffeine", "Bluetooth", "Night light"][i],
            icon: def.icon,
            state: d.subtext(def),
            on: d.toggle(def.key) && (i != 2 || d.bluetooth_available),
        }).collect();
        Self {
            time: d.time_hhmm.clone(), weekday, date, toggles,
            display: d.display_level, sound: d.sound_level,
            battery: d.battery_pct, power_source: d.power_source_text.clone(),
            unread: d.notification_count, profile: profile.min(2),
        }
    }
}

impl Song {
    pub fn from(d: crate::music_panel::MusicData) -> Self {
        let (weekday, date) = today();
        Self {
            title: d.title, artist: d.artist, playing: d.playing, progress: d.progress.clamp(0.0, 1.0),
            elapsed: clock_of(d.position_secs), total: clock_of(d.length_secs), cover: d.cover,
            time: crate::hhmm(), weekday, date,
        }
    }
}

impl Month {
    pub fn shifted(offset: i32) -> Self {
        use crate::calendar_panel as c;
        let (ty, tm, td) = c::local_today();
        let (year, number) = c::shift_month(ty, tm, offset);
        let (grid, (col, row)) = c::month_grid(year, number, td);
        Self {
            name: c::MONTH_NAMES[number as usize - 1], number, year,
            days: grid.map(|r| r.map(|d| (d.day, d.in_month))),
            today: (offset == 0).then_some((row, col)),
            weekday: WEEKDAYS[c::weekday(ty, tm, td)], day: td,
        }
    }
}

impl Apps {
    pub fn from(d: &crate::launcher_panel::LauncherData) -> Self {
        let rows: Vec<App> = d.filtered().iter().map(|a| App {
            name: a.name,
            icon: crate::launcher_icons::icon_bytes_for(a.name).map(|b| &b[..]),
        }).collect();
        Self {
            query: d.query.clone(), offset: d.offset, total: d.match_count(),
            selected: d.selected.saturating_sub(d.offset).min(rows.len().saturating_sub(1)), rows,
        }
    }
}

fn wall_at(m: &crate::library::Manifest, index: usize) -> Option<Wall> {
    let (theme, file) = m.wallpaper_at(index)?;
    let name = file.rsplit_once('.').map_or(file, |(s, _)| s).to_string();
    Some(Wall { index, name, theme: pretty(theme) })
}

impl Walls {
    pub fn live(selected: usize) -> Self {
        use crate::wallpaper_panel as p;
        let query = p::wall_query();
        let none = Self { query: query.clone(), around: Vec::new(), place: 0, matches: 0, total: 0, applied: None };
        let Some(m) = crate::library::manifest() else { return none };
        let total = m.wallpaper_count();
        let found = p::filtered_wallpaper_indices();
        let list: Vec<usize> = if query.trim().is_empty() { (0..total).collect() } else { found };
        if list.is_empty() { return Self { total, ..none }; }
        let at = p::wall_highlighted(selected).and_then(|i| list.iter().position(|x| *x == i)).unwrap_or(0);
        let around = (0..7).filter_map(|k| {
            let i = (at as i32 + k - MIDDLE as i32).rem_euclid(list.len() as i32) as usize;
            wall_at(m, list[i])
        }).collect();
        Self { query, around, place: at + 1, matches: list.len(), total, applied: m.index_of_wallpaper(&crate::cfg().wallpaper) }
    }
}

impl Themes {
    pub fn live(selected: usize) -> Self {
        use crate::themes_panel as p;
        let current = crate::cfg().theme;
        let auto = current.is_empty() || current == "auto";
        let query = p::theme_query();
        let mut v = Self { query, rows: Vec::new(), place: 0, matches: 0, total: 0, auto, style: super::current_name() };
        let Some(m) = crate::library::manifest() else { return v };
        v.total = m.themes.len();
        let found = p::filtered_theme_indices();
        let list: Vec<usize> = if v.query.trim().is_empty() { (0..v.total).collect() } else { found };
        v.matches = list.len();
        if list.is_empty() { return v; }
        let at = p::theme_highlighted(selected).and_then(|i| list.iter().position(|x| *x == i)).unwrap_or(0);
        v.place = at + 1;
        v.rows = (0..list.len().min(5)).map(|k| {
            let index = list[(at + k) % list.len()];
            let t = &m.themes[index];
            Theme {
                index, name: pretty(&t.name), colours: t.palette.map(|c| [c.0, c.1, c.2]), wallpapers: t.wallpapers.len(),
                cover: t.wallpapers.first().and_then(|f| m.index_of_wallpaper(f)).and_then(|i| wall_at(m, i)),
            }
        }).collect();
        v
    }
}

impl Power {
    pub fn live() -> Self {
        let a = |name, icon| Action { name, icon };
        Self {
            actions: [a("Sleep", "sleep"), a("Log out", "logout"), a("Lock", "lock"), a("Restart", "restart"), a("Power off", "power")],
            uptime: crate::power_panel::uptime_string(),
        }
    }
}
