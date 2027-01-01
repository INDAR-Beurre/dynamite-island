//! What every style has to live up to.

use super::*;
use std::time::{Duration, Instant};

// Palette changes must not land between two shots of the same still.
pub static PALETTE: std::sync::Mutex<()> = std::sync::Mutex::new(());
const S: f32 = 1.0;

/// Palettes at the edges of what a wallpaper gives: dark blue, black with a
/// red lead, no colour at all, a pale lead.
pub fn walls() -> Vec<ThemePalette> {
    let ocean = ThemePalette::ocean_glass_fallback();
    let with = |lead: [u8; 3], second: [u8; 3]| ThemePalette { lead, second, accent: lead, ..ocean.clone() };
    vec![
        ocean.clone(),
        with([255, 96, 80], [96, 200, 255]),
        ThemePalette::obsidian_black(),
        with([250, 232, 120], [232, 214, 250]),
        with([84, 120, 255], [255, 150, 60]),
    ]
}

fn text(s: &str) -> Option<String> { Some(s.to_string()) }

/// Menus to draw: the usual one, one with nothing in it, and one with
/// everything at its longest.
pub fn samples(panel: Panel) -> Vec<(&'static str, View)> {
    let month = |o| View::Calendar(Month::shifted(o));
    let long = "Supercalifragilisticexpialidocious and then some more words that never end";
    let gradient = |n: usize| -> Vec<u8> {
        (0..n * n).flat_map(|i| { let (x, y) = (i % n * 255 / n, i / n * 255 / n); [255 - y as u8, x as u8 / 2 + 60, y as u8, 255] }).collect()
    };
    match panel {
        Panel::ControlCenter => {
            let mut d = crate::controlcenter_panel::ControlCenterData::video_defaults();
            d.time_hhmm = "20:44".into();
            d.wifi_ssid = text("Home");
            d.bluetooth_on = false;
            d.power_source_text = text("On battery");
            d.notification_count = Some(2);
            let a = Cc::from(&d, 1);
            let mut n = d.clone();
            (n.ready, n.wifi_on, n.night_light_on, n.bluetooth_available) = (false, false, false, false);
            (n.battery_pct, n.power_source_text, n.display_level, n.sound_level, n.notification_count) = (None, None, None, None, None);
            n.time_hhmm = "1:11".into();
            let mut l = d.clone();
            l.time_hhmm = "20:08".into();
            l.wifi_ssid = text("FRITZ!Box 7590 AX Cable Guest Network");
            (l.bluetooth_on, l.battery_pct, l.notification_count) = (true, Some(100), Some(128));
            l.power_source_text = text("Plugged in · 100 W");
            (l.display_level, l.sound_level) = (Some(1.0), Some(0.0));
            vec![("", View::ControlCenter(a)), ("empty", View::ControlCenter(Cc::from(&n, 0))), ("long", View::ControlCenter(Cc::from(&l, 2)))]
        }
        Panel::Music => {
            let song = |title: Option<&str>, artist: &str, playing, at: u64, of: u64, cover| {
                let mut v = Song::from(crate::music_panel::MusicData::idle());
                v.title = title.map(Into::into);
                v.artist = title.map(|_| artist.to_string());
                (v.playing, v.progress) = (playing, at as f32 / of.max(1) as f32);
                (v.elapsed, v.total, v.cover, v.time) = (view::clock_of(at), view::clock_of(of), cover, "20:44".into());
                View::Music(v)
            };
            let cover: std::sync::Arc<[u8]> = gradient(COVER).into();
            vec![("", song(Some("One Summer's Day"), "Joe Hisaishi", true, 114, 248, Some(cover.clone()))),
                 ("empty", song(None, "", false, 0, 0, None)),
                 ("nocover", song(Some("Lullaby"), "", false, 3, 248, None)),
                 ("long", song(Some(long), long, true, 5999, 6000, Some(cover)))]
        }
        Panel::Calendar => vec![("", month(0)), ("next", month(1)), ("long", month(-3))],
        Panel::Launcher => {
            let v = |names: &[&'static str], query: &str, selected, offset, total| View::Launcher(Apps {
                query: query.into(), offset, total, selected,
                rows: names.iter().map(|n| App { name: n, icon: crate::launcher_icons::icon_bytes_for(n).map(|b| &b[..]) }).collect(),
            });
            let six = ["Bluetooth Manager", "Files", "GNU Image Manipulation Program", "Spotify", "Steam", "Waterfox"];
            vec![("", v(&six, "", 1, 0, 24)), ("empty", v(&[], "qwertzuiopasdfghjklyxcvbnm and more", 0, 0, 0)),
                 ("two", v(&["Steam", "Spotify"], "s", 0, 0, 2)), ("end", v(&six, "", 5, 18, 24))]
        }
        Panel::Clipboard => {
            let c = |label: &str, about: &str, image| Clip { label: label.into(), about: about.into(), image };
            let v = |rows: Vec<Clip>, query: &str, selected, offset, total| View::Clipboard(Clips { query: query.into(), rows, offset, total, selected });
            let pic = || Some(gradient(32));
            let some = || vec![
                c("https://wallhaven.cc/w/example", "Text · 30 chars · #41", None),
                c("[image 1920x1080]", "Image preview · #40", pic()),
                c("cargo build --release", "Text · 21 chars · #39", None),
                c("Milk, eggs, rice, soy sauce", "Text · 27 chars · #38", None),
                c(long, "Text · 90+ chars · #37", None),
                c("#ff6a3d", "Text · 7 chars · #36", None),
                c("[image 640x480]", "Image · #35", None),
                c("See you at eight", "Text · 16 chars · #34", None),
            ];
            vec![("", v(some(), "", 1, 0, 41)), ("empty", v(vec![], "", 0, 0, 0)), ("none", v(vec![], "zebra", 0, 0, 0)),
                 ("one", v(some().split_off(7), "eight", 0, 0, 1)), ("end", v(some(), "", 7, 33, 41))]
        }
        Panel::Wallpaper => {
            let w = |i: usize| Wall { index: i, name: ["night-train", "red-torii", "blue-hour-over-the-harbour-in-late-november", "rain", "field", "rooftop", "tide"][i % 7].into(), theme: "Tokyo Night".into() };
            let live = View::live(panel, 0, 0, 0);
            let first = if matches!(&live, View::Wallpaper(v) if v.around.len() == 7) { live } else {
                View::Wallpaper(Walls { query: "".into(), around: (0..7).map(w).collect(), place: 4, matches: 73, total: 73, applied: Some(3) })
            };
            vec![("", first),
                 ("empty", View::Wallpaper(Walls { query: "zebra".into(), around: vec![], place: 0, matches: 0, total: 73, applied: None })),
                 ("one", View::Wallpaper(Walls { query: "blue".into(), around: vec![w(2); 7], place: 1, matches: 1, total: 73, applied: Some(2) }))]
        }
        Panel::Themes => {
            let t = |i: usize, name: &str| Theme { index: i, name: name.into(), wallpapers: 4 + i, cover: None,
                colours: [[26, 27, 38], [65, 72, 104], [122, 162, 247], [187, 154, 247], [158, 206, 106], [247, 118, 142]] };
            let names = ["Tokyo Night", "Catppuccin Mocha", "Gruvbox", "Everforest Dark Hard Medium Contrast", "Nord"];
            let rows = |n: usize| (0..n).map(|i| t(i, names[i])).collect::<Vec<_>>();
            let live = View::live(panel, 0, 0, 0);
            let first = if matches!(&live, View::Themes(v) if v.rows.len() == 5) { live } else {
                View::Themes(Themes { query: "".into(), rows: rows(5), place: 1, matches: 12, total: 12, auto: true, style: "Classic" })
            };
            vec![("", first),
                 ("empty", View::Themes(Themes { query: "zebra".into(), rows: vec![], place: 0, matches: 0, total: 12, auto: false, style: "Classic" })),
                 ("two", View::Themes(Themes { query: "o".into(), rows: rows(2), place: 2, matches: 2, total: 12, auto: false, style: "Classic" }))]
        }
        Panel::Power => vec![("", View::Power(Power::live()))],
    }
}

pub struct Shot { pub px: Vec<u8>, pub w: u32, pub h: u32, pub areas: Vec<(Rect, Hit)> }

pub fn shoot(style: &dyn Style, panel: Panel, view: &View, s: f32) -> Shot {
    let rows = match view { View::Launcher(v) => v.rows.len(), View::Clipboard(v) => v.rows.len(), _ => 0 };
    let (lw, lh) = style.size(panel, rows);
    let (w, h) = ((lw as f32 * s).round() as u32, (lh as f32 * s).round() as u32);
    let mut px = vec![0; (w * h * 4) as usize];
    let icons = crate::load_icon_font();
    let areas = draw_view(&mut px, w, h, style, panel, view, crate::ui_font(), icons.as_ref());
    Shot { px, w, h, areas }
}

fn each(f: impl Fn(&'static dyn Style)) { for s in STYLES { f(*s); } }

#[test]
fn ids_are_distinct_and_can_be_chosen() {
    let mut seen = vec!["classic"];
    each(|s| assert!(s.id().chars().all(|c| c.is_ascii_lowercase())));
    for s in STYLES {
        assert!(!seen.contains(&s.id()));
        seen.push(s.id());
        assert_eq!(STYLES[find(s.id()).unwrap() - 1].id(), s.id());
    }
    assert_eq!(find(""), Some(0));
    assert_eq!(find("no such style"), None);
}

#[test]
fn sizes_fit_the_stage() {
    each(|s| for p in Panel::ALL {
        for rows in 0..=8 {
            let (w, h) = s.size(p, rows);
            assert!((200..=1000).contains(&w) && (80..=600).contains(&h), "{} {p:?}: {w}x{h}", s.id());
            assert!(s.radius(p) * 2.0 <= w.min(h) as f32);
        }
    });
}

/// Everything that can be done in Classic can be done here, and every area is
/// inside the menu, big enough to hit, and clear of the others.
#[test]
fn every_control_can_be_pressed() {
    each(|style| for panel in Panel::ALL {
        for (name, view) in samples(panel) {
            let shot = shoot(style, panel, &view, S);
            let at = format!("{} {panel:?} {name}", style.id());
            let has = |h: Hit| assert!(shot.areas.iter().any(|(_, a)| *a == h), "{at}: nothing does {h:?}");
            match &view {
                View::ControlCenter(v) => {
                    (0..4).for_each(|i| has(Hit::Toggle(i)));
                    (0..3).for_each(|i| has(Hit::Profile(i)));
                    has(Hit::DisplaySettings);
                    has(Hit::SoundOutputs);
                    has(Hit::Notifications);
                    for (k, there) in [v.display.is_some(), v.sound.is_some()].into_iter().enumerate() {
                        let found = shot.areas.iter().any(|(_, h)| matches!(h, Hit::Slide(s) if s.which as usize == k));
                        assert_eq!(found, there, "{at}: level {k}");
                    }
                }
                View::Music(v) => if v.title.is_some() { (0..3).for_each(|i| has(Hit::Transport(i))) },
                View::Calendar(_) => { has(Hit::Month(-1)); has(Hit::Month(1)); }
                View::Launcher(v) => (0..v.rows.len()).for_each(|i| has(Hit::Launch(i))),
                View::Clipboard(v) => (0..v.rows.len()).for_each(|i| has(Hit::Clip(i))),
                View::Wallpaper(v) => if !v.around.is_empty() {
                    has(Hit::Wallpaper(v.around[MIDDLE].index));
                    has(Hit::BrowseWalls(-1));
                    has(Hit::BrowseWalls(1));
                },
                View::Themes(v) => {
                    v.rows.iter().for_each(|t| has(Hit::Theme(t.index)));
                    [Hit::ThemeAuto, Hit::ThemeAccent, Hit::ThemeUndo, Hit::NextStyle].into_iter().for_each(has);
                }
                View::Power(_) => (0..5).for_each(|i| has(Hit::Session(i))),
            }
            let (w, h) = (shot.w as f32 / S, shot.h as f32 / S);
            for (i, (r, hit)) in shot.areas.iter().enumerate() {
                assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= w + 0.01 && r.bottom() <= h + 0.01, "{at}: {hit:?} at {r:?} leaves the menu");
                assert!(r.w >= 22.0 && r.h >= 20.0, "{at}: {hit:?} is only {}x{}", r.w, r.h);
                for (o, other) in &shot.areas[..i] {
                    let ov = (r.right().min(o.right()) - r.x.max(o.x)).min(r.bottom().min(o.bottom()) - r.y.max(o.y));
                    // Pictures may lie on top of each other; the middle of each control must be its own.
                    let own = matches!(hit, Hit::Wallpaper(_) | Hit::BrowseWalls(_));
                    assert!(ov <= 0.01 || own, "{at}: {hit:?} covers {other:?}");
                }
            }
        }
    });
}

#[test]
fn the_middle_of_the_strip_is_the_selected_wallpaper() {
    each(|style| for (_, view) in samples(Panel::Wallpaper) {
        let View::Wallpaper(v) = &view else { unreachable!() };
        if v.around.is_empty() { continue; }
        let shot = shoot(style, Panel::Wallpaper, &view, S);
        let (r, _) = shot.areas.iter().rev().find(|(_, h)| *h == Hit::Wallpaper(v.around[MIDDLE].index)).unwrap();
        let top = shot.areas.iter().rev().find(|(a, _)| a.contains(r.cx(), r.cy())).unwrap().1;
        assert_eq!(top, Hit::Wallpaper(v.around[MIDDLE].index), "{}", style.id());
    });
}

#[test]
fn levels_follow_the_finger_from_empty_to_full() {
    each(|style| {
        let (_, view) = samples(Panel::ControlCenter).remove(0);
        for (r, hit) in shoot(style, Panel::ControlCenter, &view, S).areas {
            let Hit::Slide(s) = hit else { continue };
            let mut seen = Vec::new();
            for i in 0..=200 {
                for k in 0..=200 {
                    seen.push(s.track.level(r.x + r.w * i as f32 / 200.0, r.y + r.h * k as f32 / 200.0));
                }
            }
            assert!(seen.iter().any(|l| *l <= 0.02) && seen.iter().any(|l| *l >= 0.98), "{}: level {} cannot be set fully", style.id(), s.which);
        }
    });
    let dial = Track::Dial { cx: 0.0, cy: 0.0, from: 0.75 * std::f32::consts::PI, sweep: 1.5 * std::f32::consts::PI };
    assert_eq!(dial.level(0.0, -9.0), 0.5);
    assert!(dial.level(-9.0, 9.0) < 0.01 && dial.level(9.0, 9.0) > 0.99);
    assert_eq!((dial.level(-1.0, 9.0), dial.level(1.0, 9.0)), (0.0, 1.0));
}

#[test]
fn skins_take_their_colours_from_the_wallpaper_and_can_be_read() {
    let _guard = PALETTE.lock().unwrap_or_else(|e| e.into_inner());
    each(|style| {
        let skins: Vec<_> = walls().iter().map(|w| style.skin(w)).collect();
        for p in &skins {
            assert!(contrast(p.foreground, p.background) >= 7.0, "{}: text {:.1}", style.id(), contrast(p.foreground, p.background));
            assert!(contrast(p.foreground_muted, p.background) >= 4.0, "{}: small text {:.1}", style.id(), contrast(p.foreground_muted, p.background));
        }
        // A red and a blue wallpaper must give visibly different menus.
        let (_, view) = samples(Panel::ControlCenter).remove(0);
        let shot = |w: &ThemePalette| { crate::design::set_palette(w.clone()); shoot(style, Panel::ControlCenter, &view, S).px };
        let (a, b) = (shot(&walls()[1]), shot(&walls()[4]));
        let far = a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(a, b)| (0..3).map(|c| a[c].abs_diff(b[c]) as u32).sum::<u32>() > 90).count();
        assert!(far * 40 > a.len() / 4, "{}: only {far} of {} pixels follow the wallpaper", style.id(), a.len() / 4);
        crate::design::set_palette(walls().remove(0));
    });
}

/// A still is the end of every movement: nothing depends on when it is drawn.
#[test]
fn a_menu_at_rest_stays_the_same_and_asks_for_no_frames() {
    let _guard = PALETTE.lock().unwrap_or_else(|e| e.into_inner());
    each(|style| for panel in Panel::ALL {
        for (name, view) in samples(panel) {
            // Playing music is the one thing that may keep moving.
            let playing = matches!(&view, View::Music(v) if v.playing);
            crate::motion::reset();
            let mut now = Instant::now();
            let still = shoot(style, panel, &view, S).px;
            let mut last = Vec::new();
            for _ in 0..240 {
                crate::motion::begin(now, 1.0);
                last = shoot(style, panel, &view, S).px;
                crate::motion::end();
                now += Duration::from_millis(16);
                if crate::motion::next_frame_ms().is_none() { break; }
                if playing { break; }
            }
            assert!(playing || crate::motion::next_frame_ms().is_none(), "{} {panel:?} {name} never rests", style.id());
            assert!(playing || last == still, "{} {panel:?} {name}: at rest it differs from a still", style.id());
            crate::motion::reset();
        }
    });
}

/// `DYN_STYLES=dir` writes every menu of every style as a PAM picture, for
/// looking at. `DYN_STYLE=id` limits it to one, `DYN_WALLS=N.rgba,..` takes
/// the colours from wallpaper thumbs (154 x 96 RGBA).
#[test]
fn pictures() {
    let _guard = PALETTE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(dir) = std::env::var_os("DYN_STYLES").map(std::path::PathBuf::from) else { return };
    let only = std::env::var("DYN_STYLE").ok();
    std::fs::create_dir_all(&dir).unwrap();
    let walls: Vec<ThemePalette> = match std::env::var("DYN_WALLS") {
        Ok(list) => list.split(',').map(|f| crate::theme_engine::extract_from_rgba_thumb(&std::fs::read(f).unwrap(), 154, 96, 0, "x")).collect(),
        Err(_) => walls(),
    };
    for style in STYLES.iter().filter(|s| only.as_ref().is_none_or(|o| o == s.id())) {
        for (n, wall) in walls.iter().enumerate() {
            crate::design::set_palette(wall.clone());
            for panel in Panel::ALL {
                for (name, view) in samples(panel) {
                    if n > 0 && !name.is_empty() { continue; }
                    let mut view = view;
                    if let View::Themes(t) = &mut view { t.style = style.name(); }
                    let mut shot = shoot(*style, panel, &view, 2.0);
                    for p in shot.px.chunks_exact_mut(4) { p.swap(0, 2); }
                    let mut out = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", shot.w, shot.h).into_bytes();
                    out.extend(shot.px);
                    let tail = if name.is_empty() { String::new() } else { format!("-{name}") };
                    std::fs::write(dir.join(format!("{}-{n}-{panel:?}{tail}.pam", style.id())), out).unwrap();
                }
            }
        }
    }
}

fn save(path: std::path::PathBuf, w: u32, h: u32, px: &[u8]) {
    let mut out = format!("P7\nWIDTH {w}\nHEIGHT {h}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes();
    out.extend(px.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]));
    std::fs::write(path, out).unwrap();
}

fn notice(app: &str, summary: &str, body: &str, urgent: bool, icon: bool) -> crate::notifications::NotifEntry {
    use crate::notifications::{NotifEntry, Urgency, ICON_PX};
    let px: Vec<u8> = (0..ICON_PX * ICON_PX).flat_map(|i| [(i % ICON_PX * 3) as u8, 110, (i / ICON_PX * 3) as u8, 255]).collect();
    NotifEntry {
        id: 7, app_name: app.into(), summary: summary.into(), body: body.into(),
        urgency: if urgent { Urgency::Critical } else { Urgency::Normal },
        sync_key: None, actions: vec![], timeout_ms: 5000, icon: icon.then(|| px.into()),
        created_unix: 0, created_at: Instant::now(), read: false, transient: false,
    }
}

/// Every small surface with its usual size, ordinary ones first.
fn each_small(mut f: impl FnMut(&str, &Small, f32, f32)) {
    use crate::dictation_canvas::Status::*;
    let cover: Vec<u8> = (0..36 * 36u32).flat_map(|i| [(i % 36 * 7) as u8, 90, (i / 36 * 7) as u8, 255]).collect();
    let bars = std::array::from_fn(|i| { let d = (i as f32 - 10.0) / 10.0; (0.25 + 0.75 * ((i * 7 % 11) as f32 / 10.0)) * (1.0 - 0.7 * d * d) });
    let level = |ch, level: f32, text: &str, tone| Small::Level { ch, level, text: text.into(), tone };
    let voice = |bars, status, since| Small::Voice { bars, status, before: status, since };
    let time = "20:44";
    f("pill", &Small::Pill { time, battery: None }, 76.0, 28.0);
    f("battery", &Small::Pill { time, battery: Some((81, 1.0)) }, 76.0, 28.0);
    f("lock", &Small::Lock, 54.0, 24.0);
    f("playing", &Small::Playing { time, cover: Some(&cover), t: 1.3 }, 142.0, 28.0);
    f("voice", &voice(bars, Recording, 1.0), 129.0, 33.0);
    f("quiet", &voice([0.09; BARS], Recording, 1.0), 129.0, 33.0);
    f("spin", &voice(bars, Loading, 1.0), 129.0, 33.0);
    f("done", &voice(bars, Done, 1.0), 129.0, 33.0);
    f("failed", &voice(bars, Failed, 1.0), 129.0, 33.0);
    f("light", &level('\u{E3AB}', 0.58, "58%", Tone::Light), 236.0, 38.0);
    f("sound", &level('\u{E050}', 1.0, "100%", Tone::Sound), 236.0, 38.0);
    f("over", &level('\u{E050}', 1.0, "130%", Tone::Over), 236.0, 38.0);
    f("mute", &level('\u{E04F}', 0.0, "Mute", Tone::Muted), 236.0, 38.0);
    f("off", &Small::ScreenOff, 236.0, 38.0);
    f("plugged", &Small::Power { plugged: true, pct: 64, title: "Charging", sub: "Plugged in, 45 W".into(), fill: 1.0 }, 248.0, 44.0);
    f("unplugged", &Small::Power { plugged: false, pct: 100, title: "On battery", sub: "Unplugged".into(), fill: 1.0 }, 248.0, 44.0);
    f("song", &Small::Song { title: "One Summer's Day", artist: "Joe Hisaishi", cover: Some(&cover), t: 1.3 }, 310.0, 60.0);
    f("bare song", &Small::Song { title: "A title that goes on for far longer than there is room", artist: "", cover: None, t: 0.4 }, 310.0, 60.0);
    for (name, e, h) in [
        ("notice", notice("Signal", "Mika", "Are we still on for tonight? I can bring the projector and some snacks", false, true), 78.0),
        ("urgent", notice("Battery", "Battery low", "5% left", true, false), 64.0),
        ("no body", notice("Files", "Copy finished", "", false, false), 64.0),
    ] { f(name, &Small::Notice { entry: &e, more: 2, left: 0.6, close: name == "urgent" }, 368.0, h); }
}

/// Small surfaces are drawn at every size on their way in and out, so none of
/// them may trip over one, and at full size each has to show something.
#[test]
fn small_surfaces_draw_at_any_size() {
    let _guard = PALETTE.lock().unwrap_or_else(|e| e.into_inner());
    for style in STYLES {
        select(style.id());
        for (n, wall) in walls().into_iter().enumerate() {
            crate::design::set_palette(wall);
            each_small(|name, v, w, h| {
                let t = tile(v, w, h, 2.0, crate::ui_font(), 1.0).unwrap();
                let bare = t.px.chunks_exact(4).filter(|p| p[3] > 250 && (0..3).any(|i| p[i].abs_diff(t.px[((t.h / 2 * t.w + 12) * 4) as usize + i]) > 60)).count();
                assert!(bare > 40, "{} {name}: nothing to see on wallpaper {n}", style.id());
                assert!(t.px.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]), "{} {name}: brighter than its alpha", style.id());
                if n > 0 { return; }
                for (kw, kh) in [(0.02, 0.05), (0.13, 0.4), (0.37, 0.71), (0.66, 0.5), (0.9, 1.13), (1.3, 0.2)] {
                    for s in [1.0, 1.5, 2.0] { tile(v, (w * kw).max(1.0), (h * kh).max(1.0), s, crate::ui_font(), 0.5); }
                }
            });
        }
    }
    select("classic");
}

/// `DYN_SMALL=dir` writes one sheet per style with everything that is not a
/// menu, and the four lists.
#[test]
fn small_pictures() {
    let _guard = PALETTE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(dir) = std::env::var_os("DYN_SMALL").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let walls: Vec<ThemePalette> = match std::env::var("DYN_WALLS") {
        Ok(list) => list.split(',').map(|f| crate::theme_engine::extract_from_rgba_thumb(&std::fs::read(f).unwrap(), 154, 96, 0, "x")).collect(),
        Err(_) => walls(),
    };
    let icons = crate::load_icon_font();
    crate::tray::set_menu_for_test("Syncthing", [("Open dashboard", true, false), ("Pause all folders", true, false), ("", true, true), ("Last sync 20:31", false, false), ("Quit", true, false)]
        .iter().enumerate().map(|(i, r)| crate::tray::MenuRow { id: i as i32, label: r.0.into(), enabled: r.1, separator: r.2, depth: 0 }).collect());
    crate::tray::set_menu_hover_row(Some(1));
    crate::notifications::push_synthetic_notification("Signal", "Mika", "Are we still on for tonight? I can bring the projector and some snacks");
    crate::notifications::push_synthetic_notification("Files", "Copy finished", "");
    crate::notifications::push_synthetic_critical("Battery", "Battery low", "5% left");
    let mut d = crate::controlcenter_panel::ControlCenterData::video_defaults();
    let dev = |name: &str, paired, connected| crate::controlcenter_panel::BtDevice { addr: String::new(), name: name.into(), paired, connected };
    d.bt_devices = vec![dev("WF-1000XM4", true, true), dev("Surface Pen", true, false), dev("LE-Nachbars Fernseher im Wohnzimmer", false, false)];
    let route = |name: &str, desc: &str| crate::controlcenter_panel::AudioRoute { name: name.into(), desc: desc.into() };
    d.audio_routes = vec![route("a", "Built-in Audio Analog Stereo"), route("bluez", "WF-1000XM4")];
    d.audio_default = "bluez".into();
    for style in STYLES {
        select(style.id());
        for (n, wall) in walls.iter().enumerate() {
            crate::design::set_palette(wall.clone());
            let (w, h) = (860u32, 1560u32);
            let mut px = [110u8, 94, 78, 255].repeat((w * h) as usize);
            let (mut x, mut y, mut tall) = (16.0f32, 16.0f32, 0.0f32);
            each_small(|_, v, vw, vh| {
                if (x + vw + 12.0) * 2.0 > w as f32 { (x, y, tall) = (16.0, y + tall + 14.0, 0.0); }
                let t = tile(v, vw, vh, 2.0, crate::ui_font(), 1.0).unwrap();
                t.place(&mut px, w, h, (x * 2.0) as i32, (y * 2.0) as i32, 2.0, 0, 1.0);
                x += vw + 16.0;
                tall = tall.max(vh);
            });
            save(dir.join(format!("{}-{n}-small.pam", style.id())), w, h, &px);
            if n > 1 { continue; }
            for (list, (lw, lh)) in [(List::Notices, IslandState::Notifications.size()), (List::Tray, crate::tray::tray_menu_size()),
                                     (List::Bluetooth, (438, 449)), (List::Outputs, (438, 449))] {
                let mut px = vec![0u8; (lw * lh * 16) as usize];
                small::draw_list(&mut px, lw * 2, lh * 2, *style, list, crate::ui_font(), icons.as_ref(), 22.0_f32.min(style.radius(Panel::Launcher)), Some(&d));
                save(dir.join(format!("{}-{n}-{list:?}.pam", style.id())), lw * 2, lh * 2, &px);
            }
        }
    }
    select("classic");
    crate::notifications::clear_all();
}

/// `DYN_BENCH=1` prints how long each menu takes to draw at twice the size.
#[test]
fn timings() {
    if std::env::var_os("DYN_BENCH").is_none() { return; }
    each(|style| for panel in Panel::ALL {
        let (_, view) = samples(panel).remove(0);
        // Into the same memory every time, as the island does.
        let Shot { mut px, w, h, .. } = shoot(style, panel, &view, 2.0);
        let icons = crate::load_icon_font();
        let mut ms: Vec<f32> = (0..25).map(|_| {
            let t = Instant::now();
            draw_view(&mut px, w, h, style, panel, &view, crate::ui_font(), icons.as_ref());
            t.elapsed().as_secs_f32() * 1000.0
        }).collect();
        ms.sort_by(f32::total_cmp);
        println!("BENCH {:8} {:14} median {:5.1} ms  worst {:5.1} ms", style.id(), format!("{panel:?}"), ms[12], ms[24]);
    });
    // What all of that leaves in memory: caches, fonts and pictures.
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    for l in status.lines().filter(|l| l.starts_with("VmRSS") || l.starts_with("VmHWM") || l.starts_with("RssAnon")) { println!("BENCH {l}"); }
}
