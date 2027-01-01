use super::*;
use std::sync::OnceLock;
pub struct Manga;
const K: Rgb = [9; 3];
const W: Rgb = [255; 3];
fn lettering() -> &'static fontdue::Font {
    static FONT: OnceLock<fontdue::Font> = OnceLock::new();
    FONT.get_or_init(|| {
        fontdue::Font::from_bytes(include_bytes!("../fonts/Bangers.ttf") as &[u8], Default::default()).unwrap()
    })
}
fn title(u: &mut Ui, x: f32, y: f32, max: f32, px: f32, c: Rgb, s: &str) {
    let f = lettering();
    let t = Type {
        font: f,
        px,
        track: 0.025,
        colour: c,
    };
    let s = u.fit(t, s, max);
    u.text(t, At::Centre, x, y, &s);
}
pub(super) fn label(u: &mut Ui, x: f32, y: f32, max: f32, px: f32, c: Rgb, s: &str) {
    let t = Type {
        font: u.medium,
        px,
        track: 0.,
        colour: c,
    };
    let s = u.fit(t, s, max);
    u.text(t, At::Centre, x, y, &s);
}
pub(super) fn picture(u: &mut Ui, w: &Wall, r: Rect, round: bool, big: bool) {
    if let Some((img, x, y)) = w.thumb(big) {
        photo(u, &img, x, y, r, round);
    } else {
        label(u, r.cx(), r.cy(), r.w - 8., 12., u.pal.foreground, &w.name);
    }
}
// Opaque cover photos: sample the centred crop directly, leaving only
// the two outside pixels of each circular scanline to antialias.
pub(super) fn photo(u: &mut Ui, img: &[u8], w: u32, h: u32, r: Rect, round: bool) {
    let scale = (w as f32 / r.w).min(h as f32 / r.h) / u.s;
    let cx = r.cx() * u.s;
    let cy = r.cy() * u.s;
    let radius = r.w * u.s * 0.5;
    for y in (r.y * u.s).round() as usize..((r.bottom() * u.s).round() as usize).min(u.h as usize) {
        let dy = y as f32 + 0.5 - cy;
        let dx = if round {
            (radius * radius - dy * dy).max(0.).sqrt()
        } else {
            radius
        };
        let sy = ((h as f32 * 0.5 + dy * scale) as u32).min(h - 1);
        let start = (cx - dx).floor() as usize;
        let end = ((cx + dx).ceil() as usize).min(u.w as usize);
        for x in start..end {
            let sx = ((w as f32 * 0.5 + (x as f32 + 0.5 - cx) * scale) as u32).min(w - 1);
            let i = ((sy * w + sx) * 4) as usize;
            let j = (y * u.w as usize + x) * 4;
            if round && (x == start || x + 1 == end) {
                u.blend(
                    x as i32,
                    y as i32,
                    [img[i], img[i + 1], img[i + 2]],
                    dx - (x as f32 + 0.5 - cx).abs() + 0.5,
                );
            } else {
                u.canvas[j..j + 4].copy_from_slice(&[img[i + 2], img[i + 1], img[i], 255]);
            }
        }
    }
}
pub(super) fn query(q: &str, what: &str) -> String {
    if q.is_empty() {
        what.into()
    } else {
        format!("{what} / {q}")
    }
}
pub(super) fn controls(v: &Themes) -> [(String, Hit); 4] {
    [
        (if v.auto { "Auto •" } else { "Auto" }.into(), Hit::ThemeAuto),
        ("Accent".into(), Hit::ThemeAccent),
        ("Undo".into(), Hit::ThemeUndo),
        (format!("Style: {}", v.style), Hit::NextStyle),
    ]
}
pub(super) fn transport(v: &Song) -> [&'static str; 3] {
    ["previous", if v.playing { "pause" } else { "play" }, "next"]
}
pub(super) fn battery(v: &Cc) -> String {
    [v.power_source.clone(), v.battery.map(|b| format!("{b}%"))]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}
pub(super) fn unread(v: &Cc) -> String {
    v.unread.map_or("Alerts".into(), |n| format!("{n} unread"))
}
pub(super) fn entry(
    u: &mut Ui,
    x: f32,
    y: f32,
    d: f32,
    img: Option<&[u8]>,
    clip: bool,
    txt: &str,
    c: Rgb,
    round: bool,
) {
    if let Some(img) = img {
        let n = if clip { 32 } else { 24 };
        u.image(
            img,
            n,
            n,
            rect(x - d / 2., y - d / 2., d, d),
            if round { d / 2. } else { 2. },
            1.,
        );
    } else {
        label(
            u,
            x,
            y,
            d,
            17.,
            c,
            &txt.chars().next().unwrap_or('?').to_uppercase().to_string(),
        );
    }
}
fn slash(u: &mut Ui, r: Rect, c: Rgb) {
    let s = u.s;
    let [r0, g, b] = c;
    for y in
        (r.y * s).round().max(0.) as usize..((r.bottom() * s).round() as usize).min(u.h as usize)
    {
        let dx = (0.5 - (y as f32 / s - r.y) / r.h) * 8.;
        let x = ((r.x + dx) * s).round().max(0.) as usize;
        let end = (((r.right() + dx) * s).round() as usize).min(u.w as usize);
        if x >= end {
            continue;
        }
        let i = y * u.w as usize;
        let row = &mut u.canvas[(i + x) * 4..(i + end) * 4];
        if c == W {
            row.fill(255);
            continue;
        }
        for p in row.chunks_exact_mut(4) {
            p.copy_from_slice(&[b, g, r0, 255]);
        }
    }
}
fn tile(u: &mut Ui, r: Rect, h: Hit, c: Rgb) -> Rect {
    let t = u.press(r, h);
    let r = r
        .grow(t.hover * 1.3 - t.press * 3.)
        .shift(2. * t.press, -1.5 * t.hover);
    slash(u, r, mix(c, u.pal.second, 0.28 * t.hover));
    r
}
fn boom(u: &mut Ui, x: f32, y: f32, rx: f32, ry: f32, c: Rgb) {
    let pts: Vec<_> = (0..36)
        .map(|i| {
            let a = i as f32 * std::f32::consts::TAU / 36.;
            let k = if i % 2 == 0 { 1. } else { 0.73 };
            (x + rx * k * a.cos(), y + ry * k * a.sin())
        })
        .collect();
    u.poly(&pts, c, 1.);
}
impl Style for Manga {
    fn id(&self) -> &'static str {
        "manga"
    }
    fn name(&self) -> &'static str {
        "Manga"
    }
    fn radius(&self, _: Panel) -> f32 {
        9.
    }
    fn corners(&self) -> Corners {
        Corners::Cut
    }
    fn frame(&self) -> Option<(f32, Rgb)> {
        Some((4., K))
    }
    fn moves(&self) -> Moves {
        Moves {
            damping: -0.13,
            grid: 1.,
        }
    }
    fn skin(&self, w: &ThemePalette) -> ThemePalette {
        let mut p = w.clone();
        p.background = mix(w.lead, W, 0.72);
        p.foreground = K;
        p.foreground_muted = [55; 3];
        p.lead = readable(w.lead, K, 6.);
        p.second = readable(w.second, K, 6.);
        p
    }
    fn size(&self, p: Panel, n: usize) -> (u32, u32) {
        match p {
            Panel::ControlCenter => (490, 382),
            Panel::Music => (540, 208),
            Panel::Calendar => (460, 292),
            Panel::Launcher | Panel::Clipboard => (500, 92 + 55 * n.max(1) as u32),
            Panel::Wallpaper => (742, 254),
            Panel::Themes => (534, 360),
            Panel::Power => (492, 168),
        }
    }
    fn parts(&self) -> &dyn Parts { self }

    fn draw(&self, u: &mut Ui, v: &View) {
        let (w, a, b) = (u.width(), u.pal.lead, u.pal.second);
        // The printed header: coarse staggered halftone and converging ink strokes.
        let tall = if matches!(v, View::ControlCenter(_)) {
            100.
        } else {
            65.
        };
        // A single, replaceable impression. Include the last stroke's bleed.
        let len = (((tall + 3.) * u.s).ceil() as usize * u.w as usize * 4).min(u.canvas.len());
        // Each menu opens with its own panel.
        let m = v.panel() as usize;
        let key = (u.w, len, a, u.pal.background, m);
        static HEADER: std::sync::Mutex<Option<((u32, usize, Rgb, Rgb, usize), Box<[u8]>)>> =
            std::sync::Mutex::new(None);
        let mut cache = HEADER.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, bytes)) = cache.as_ref().filter(|(k, _)| *k == key) {
            u.canvas[..len].copy_from_slice(bytes);
        } else {
            slash(u, rect(-5., 0., w + 10., tall), a);
            for j in 0..(tall / 5.) as i32 {
                for i in 0..(w / 5.) as i32 {
                    let x = i as f32 * 5. + (j % 2) as f32 * 2.5;
                    let toned = match m % 3 {
                        0 => x < w * 0.20 || x > w * 0.80,
                        1 => x < w * 0.34 - j as f32 * 7.,
                        _ => x > w * 0.70 + j as f32 * 7.,
                    };
                    if toned {
                        u.disc(x, j as f32 * 5., 1.25, K, 0.42);
                    }
                }
            }
            for i in 0..9 {
                let y = i as f32 * tall / 8.;
                for (x, d) in [(0., 1.), (w, -1.)] {
                    u.poly(
                        &[
                            (x, y - 2.5),
                            (
                                x + d * (30. + (i * 23 + m * 29) as f32 % 64. + if (d > 0.) == (m % 3 == 2) { 34. } else { 0. }),
                                y * 0.65 + tall * (0.175 + 0.12 * ((m % 4) as f32 - 1.5)),
                            ),
                            (x, y + 2.5),
                        ],
                        K,
                        1.,
                    );
                }
            }
            u.fill(rect(0., tall - 4., w, 4.), K, 1.);
            if len <= 850_000 {
                *cache = Some((key, u.canvas[..len].into()));
            }
        }
        drop(cache);
        match v {
            View::ControlCenter(v) => {
                boom(u, 132., 49., 105., 49., W);
                title(u, 132., 49., 140., 56., K, &v.time);
                label(
                    u,
                    315.,
                    30.,
                    164.,
                    14.,
                    K,
                    &format!("{} {}", v.weekday, v.date),
                );
                label(u, 315., 51., 150., 12., K, &battery(v));
                let r = tile(u, rect(249., 66., 132., 26.), Hit::Notifications, K);
                u.icon("bell", r.x + 20., r.cy(), 16., W);
                label(u, r.cx() + 10., r.cy(), 89., 12., W, &unread(v));
                for (i, t) in v.toggles.iter().enumerate() {
                    let x = 17. + (i % 2) as f32 * 232.;
                    let y = 110. + (i / 2) as f32 * 61.;
                    let k = u.spring(20 + i as u32, t.on as u8 as f32, POP, 0.01);
                    let r = tile(u, rect(x, y, 224., 55.), Hit::Toggle(i), K);
                    slash(u, r.grow(-3.), mix(W, a, k));
                    u.icon(t.icon, r.x + 31., r.cy(), 26., K);
                    title(u, r.cx() + 12., r.cy() - 8., 145., 21., K, t.name);
                    label(u, r.cx() + 12., r.cy() + 11., 150., 11., K, &t.state);
                    if i == 2 {
                        title(u, r.right() - 17., r.cy(), 17., 22., K, ">");
                    }
                }
                for (i, l) in [v.display, v.sound].into_iter().enumerate() {
                    let y = 235. + i as f32 * 42.;
                    let r = rect(18., y, 387., 35.);
                    slash(u, r, K);
                    if l.is_none() {
                        label(u, r.cx(), r.cy(), 240., 13., W, "Unavailable");
                    }
                    if let Some(l) = l {
                        let (k, t) = u.slide(r, i as u8, Track::Across { x0: 25., x1: 397. }, l);
                        let len = 370. * k.clamp(0., 1.);
                        if len > 0. {
                            slash(u, rect(26., y + 5., len, 25.), mix(a, W, t.hover * 0.3));
                        }
                        for j in 1..20 {
                            slash(u, rect(25. + j as f32 * 18.5, y, 3., 35.), K);
                        }
                    }
                    let r = tile(
                        u,
                        rect(414., y, 60., 35.),
                        if i == 0 {
                            Hit::DisplaySettings
                        } else {
                            Hit::SoundOutputs
                        },
                        W,
                    );
                    u.icon(["sun", "volume"][i], r.cx(), r.cy(), 23., K);
                }
                for (i, n) in PROFILES.iter().enumerate() {
                    let sel = v.profile == i;
                    let r = tile(
                        u,
                        rect(17. + i as f32 * 154., 324., 148., 43.),
                        Hit::Profile(i),
                        if sel { K } else { W },
                    );
                    title(u, r.cx(), r.cy(), 130., 21., if sel { a } else { K }, n);
                }
            }
            View::Music(v) => {
                title(u, w / 2., 32., 290., 37., K, &v.time);
                let Some(name) = &v.title else {
                    return title(u, w / 2., 137., 400., 34., K, "Nothing playing");
                };
                slash(u, rect(19., 76., 120., 120.), K);
                if let Some(img) = &v.cover {
                    photo(u, img, 160, 160, rect(26., 81., 106., 110.), false);
                } else {
                    boom(u, 79., 136., 50., 50., a);
                    u.icon("volume", 79., 136., 38., K);
                }
                label(u, 334., 91., 354., 20., K, name);
                label(
                    u,
                    334.,
                    114.,
                    354.,
                    13.,
                    K,
                    v.artist.as_deref().unwrap_or(""),
                );
                label(u, 182., 136., 65., 11., K, &v.elapsed);
                label(u, 484., 136., 65., 11., K, &v.total);
                let clock = if v.playing { u.clock() } else { 0. };
                for j in 0..38 {
                    let f = j as f32 / 38.;
                    let d = if v.playing {
                        5. + 5. * (j as f32 * 1.3 + clock * 5.).sin().abs()
                    } else {
                        4.
                    };
                    u.fill(
                        rect(220. + f * 228., 136. - d, 4., 2. * d),
                        K,
                        if f < v.progress { 1. } else { 0.22 },
                    );
                }
                for (i, icon) in transport(v).iter().enumerate() {
                    let r = tile(
                        u,
                        rect(218. + i as f32 * 80., 153., 72., 42.),
                        Hit::Transport(i as u8),
                        K,
                    );
                    u.icon(icon, r.cx(), r.cy(), 23., if i == 1 { b } else { W });
                }
            }
            View::Calendar(v) => {
                title(
                    u,
                    w / 2.,
                    32.,
                    302.,
                    34.,
                    K,
                    &format!("{} {}", v.name, v.year),
                );
                for d in [-1, 1] {
                    let r = tile(
                        u,
                        rect(208. + d as f32 * 181., 11., 44., 42.),
                        Hit::Month(d),
                        K,
                    );
                    title(
                        u,
                        r.cx(),
                        r.cy(),
                        32.,
                        27.,
                        W,
                        if d < 0 { "<" } else { ">" },
                    );
                }
                for (i, n) in WEEKDAYS.iter().enumerate() {
                    let x = 41. + 63. * i as f32;
                    title(u, x, 84., 52., 17., K, &n[..3]);
                    for (j, row) in v.days.iter().enumerate() {
                        let y = 112. + j as f32 * 31.;
                        let today = v.today == Some((j, i));
                        if today {
                            boom(u, x, y, 30., 17., K);
                        }
                        label(
                            u,
                            x,
                            y,
                            47.,
                            15.,
                            if today {
                                W
                            } else if row[i].1 {
                                K
                            } else {
                                [106; 3]
                            },
                            &row[i].0.to_string(),
                        );
                    }
                }
            }
            View::Launcher(v) => list(
                u,
                "Apps",
                &v.query,
                v.selected,
                v.rows.iter().map(|r| (r.name, "", r.icon)),
                false,
            ),
            View::Clipboard(v) => list(
                u,
                "Clipboard",
                &v.query,
                v.selected,
                v.rows
                    .iter()
                    .map(|r| (r.label.as_str(), r.about.as_str(), r.image.as_deref())),
                true,
            ),
            View::Power(v) => {
                title(u, w / 2., 31., 290., 31., K, &v.uptime);
                for (i, t) in v.actions.iter().enumerate() {
                    let r = tile(
                        u,
                        rect(16. + i as f32 * 94., 76., 86., 78.),
                        Hit::Session(i),
                        K,
                    );
                    if i == 2 {
                        boom(u, r.cx(), r.cy() - 11., 38., 26., a);
                    }
                    u.icon(
                        t.icon,
                        r.cx(),
                        r.cy() - 11.,
                        27.,
                        if i == 2 { K } else { W },
                    );
                    title(u, r.cx(), r.cy() + 22., 74., 16., W, t.name);
                }
            }
            View::Wallpaper(v) => {
                if v.query.is_empty() {
                    title(u, w / 2., 32., 400., 36., K, "Wallpapers");
                } else {
                    label(u, w / 2., 32., 376., 20., K, &query(&v.query, "Wallpapers"));
                }
                if v.around.is_empty() {
                    return title(u, w / 2., 150., 400., 28., K, "No matches");
                }
                for i in [0, 1, 2, 4, 5, 6, 3] {
                    if v.matches == 1 && i != 3 {
                        continue;
                    }
                    let wall = &v.around[i];
                    let d = i as f32 - 3.;
                    let big = i == 3;
                    let x = w / 2. + d * 82. + d.signum() * 54. * if big { 0. } else { 1. };
                    let width = if big { 188. } else { 76. };
                    let r = tile(
                        u,
                        rect(
                            x - width / 2.,
                            80. + d.abs() * 7.,
                            width,
                            118. - d.abs() * 14.,
                        ),
                        Hit::Wallpaper(wall.index),
                        K,
                    );
                    slash(u, r.grow(-3.), W);
                    picture(u, wall, r.grow(-6.), false, big);
                }
                label(u, w / 2., 224., 470., 15., K, &v.around[3].name);
                for d in [-1, 1] {
                    let r = tile(
                        u,
                        rect(341. + d as f32 * 303., 205., 60., 36.),
                        Hit::BrowseWalls(d),
                        K,
                    );
                    title(
                        u,
                        r.cx(),
                        r.cy(),
                        35.,
                        25.,
                        W,
                        if d < 0 { "<" } else { ">" },
                    );
                }
            }
            View::Themes(v) => {
                if v.query.is_empty() {
                    title(u, w / 2., 31., 310., 36., K, "Themes");
                } else {
                    label(u, w / 2., 31., 278., 20., K, &query(&v.query, "Themes"));
                }
                if v.rows.is_empty() {
                    title(u, w / 2., 173., 330., 30., K, "No matches");
                }
                for (i, t) in v.rows.iter().enumerate() {
                    let pitch = 225. / v.rows.len() as f32;
                    let r = tile(
                        u,
                        rect(18., 76. + i as f32 * pitch, 498., pitch - 5.),
                        Hit::Theme(t.index),
                        if i == 0 { K } else { W },
                    );
                    label(
                        u,
                        r.x + 124.,
                        r.cy(),
                        220.,
                        15.,
                        if i == 0 { W } else { K },
                        &t.name,
                    );
                    for (j, c) in t.colours.iter().enumerate() {
                        slash(
                            u,
                            rect(r.x + 247. + j as f32 * 39., r.cy() - 14., 38., 28.),
                            *c,
                        );
                    }
                }
                for (i, (n, h)) in controls(v).into_iter().enumerate() {
                    let r = tile(u, rect(17. + i as f32 * 127., 307., 120., 39.), h, K);
                    label(u, r.cx(), r.cy(), 99., 14., W, &n);
                }
            }
        }
    }
}
fn list<'a>(
    u: &mut Ui,
    name: &str,
    q: &str,
    sel: usize,
    rows: impl ExactSizeIterator<Item = (&'a str, &'a str, Option<&'a [u8]>)>,
    clip: bool,
) {
    if q.is_empty() {
        title(u, 250., 32., 300., 35., K, name);
    } else {
        label(u, 250., 32., 285., 18., K, &query(q, name));
    }
    if rows.len() == 0 {
        return title(
            u,
            250.,
            104.,
            400.,
            25.,
            K,
            if q.is_empty() {
                "Nothing here yet"
            } else {
                "No matches"
            },
        );
    }
    let cursor = u.spring(1, sel as f32, POP, 0.005);
    for (i, (txt, meta, img)) in rows.enumerate() {
        let c = if i == sel { W } else { K };
        let r = tile(
            u,
            rect(28., 78. + i as f32 * 55., 451., 49.),
            if clip { Hit::Clip(i) } else { Hit::Launch(i) },
            if i == sel { K } else { W },
        );
        entry(u, r.x + 30., r.cy(), 27., img, clip, txt, c, false);
        label(
            u,
            r.cx() + 20.,
            r.cy() - if clip { 7. } else { 0. },
            370.,
            15.,
            c,
            txt,
        );
        if clip {
            label(u, r.cx() + 20., r.cy() + 11., 370., 11., c, meta);
        }
    }
    let y = 102. + 55. * cursor;
    u.poly(&[(6., y - 13.), (24., y), (6., y + 13.)], K, 1.);
}

fn inked(u: &mut Ui, r: Rect, c: Rgb) {
    slash(u, r, K);
    slash(u, r.grow(-1.6), c);
}

fn hand<'a>(u: &Ui<'a>, how: Say, colour: Rgb) -> Type<'a> {
    let (font, px, track) = match how {
        Say::Head => (lettering(), 23.0, 0.03),
        Say::Title => (u.medium, 13.4, 0.0),
        Say::Body => (u.medium, 11.6, 0.0),
        Say::Note => (u.medium, 10.6, 0.0),
    };
    Type { font, px, track, colour }
}

impl Parts for Manga {
    fn bend(&self, h: f32) -> f32 { if h < 50.0 { 7.0 } else { 9.0 } }

    fn say(&self, u: &mut Ui, how: Say, at: At, x: f32, cy: f32, max: f32, text: &str, c: Rgb) -> f32 {
        let t = hand(u, how, c);
        let text = u.fit(t, text, max);
        u.text(t, at, x, cy, &text)
    }
    fn wide(&self, u: &Ui, how: Say, text: &str) -> f32 { u.text_width(hand(u, how, K), text) }

    fn figures(&self, u: &mut Ui, text: &str, cx: f32, cy: f32) {
        u.text(Type { font: lettering(), px: 19.5, track: 0.03, colour: K }, At::Centre, cx, cy, text);
    }

    fn mark(&self, u: &mut Ui, sign: Sign, r: Rect, c: Rgb, plate: bool) {
        let Some(font) = sign.font else { return };
        if plate {
            let k = r.w * 0.5;
            boom(u, r.cx(), r.cy(), k * 1.14, k * 1.14, K);
            boom(u, r.cx(), r.cy(), k * 0.98, k * 0.98, c);
            let px = r.w * 0.54;
            u.symbol(font, sign.ch, r.cx(), r.cy(), px, K);
        } else {
            u.symbol(font, sign.ch, r.cx(), r.cy(), r.w * 0.9, K);
        }
    }

    fn art(&self, u: &mut Ui, rgba: &[u8], n: u32, r: Rect) {
        u.fill(r, K, 1.0);
        let r = r.grow(-if r.w < 30.0 { 1.0 } else { 2.0 });
        u.fill(r, W, 1.0);
        u.image(rgba, n, n, r, 0.0, 1.0);
    }

    fn meter(&self, u: &mut Ui, r: Rect, level: f32, c: Rgb) {
        let r = rect(r.x + 4.0, r.y, r.w - 8.0, r.h);
        slash(u, r, K);
        let r = r.grow(-2.0);
        slash(u, r, W);
        // Screentone where there is nothing yet.
        let w = r.w * level.clamp(0.0, 1.0);
        for j in 0..(r.h / 4.0) as i32 {
            for i in 0..(r.w / 4.0) as i32 {
                let (x, y) = (r.x + 3.0 + i as f32 * 4.0 + (j % 2) as f32 * 2.0, r.y + 2.5 + j as f32 * 4.0);
                if x > r.x + w + 3.0 && x < r.right() - 3.0 { u.disc(x, y, 0.8, K, 0.5); }
            }
        }
        if w > 3.0 {
            slash(u, rect(r.x, r.y, w, r.h), K);
            slash(u, rect(r.x, r.y, w - 2.0, r.h), c);
        }
    }

    fn beat(&self, u: &mut Ui, r: Rect, t: f32) {
        // Shakes like a sound drawn into a panel.
        let pts: Vec<_> = (0..14).map(|i| {
            let a = i as f32 * std::f32::consts::TAU / 14.0;
            let k = if i % 2 == 0 { 0.78 + 0.22 * (t * 11.0 + i as f32 * 2.4).sin() } else { 0.46 };
            (r.cx() + r.w * 0.56 * k * a.cos(), r.cy() + r.h * 0.62 * k * a.sin())
        }).collect();
        u.poly(&pts, K, 1.0);
        let inner: Vec<_> = pts.iter().map(|p| (r.cx() + (p.0 - r.cx()) * 0.62, r.cy() + (p.1 - r.cy()) * 0.62)).collect();
        let c = u.pal.second;
        u.poly(&inner, c, 1.0);
    }

    fn wave(&self, u: &mut Ui, r: Rect, bars: &[f32; BARS]) {
        // A shout: spikes that swap sides, inked and filled.
        let pitch = r.w / (BARS - 1) as f32;
        let shape = |fat: f32| {
            let edge = |up: f32| (0..BARS).map(move |i| {
                let j = if (i % 2 == 0) == (up > 0.0) { 1.0 } else { 0.22 };
                (r.x + i as f32 * pitch, r.cy() - up * (r.h * 0.5 * bars[i] * j + fat))
            });
            let mut p: Vec<_> = edge(1.0).collect();
            p.extend(edge(-1.0).collect::<Vec<_>>().into_iter().rev());
            p
        };
        u.poly(&shape(2.0), K, 1.0);
        let c = u.pal.lead;
        u.poly(&shape(0.5), c, 1.0);
    }

    fn spin(&self, u: &mut Ui, cx: f32, cy: f32, r: f32, t: f32) {
        // The silence before the next panel: three dots.
        for i in 0..3 {
            let k = (t * 7.0 - i as f32 * 0.9).sin().max(0.0);
            let x = cx + (i as f32 - 1.0) * r * 1.25;
            u.disc(x, cy - 2.5 * k, 2.3 + 1.2 * k, K, 1.0);
        }
    }

    fn stroke(&self, u: &mut Ui, points: &[(f32, f32)], width: f32, c: Rgb, k: f32) {
        // Inked first, then coloured in.
        let thin = luma(c) < 40.0;
        for (width, c) in [(width + 3.0, K), (width, c)] {
            if thin && width > 4.0 { continue; }
            let len: f32 = points.windows(2).map(|p| dist(p[1].0 - p[0].0, p[1].1 - p[0].1)).sum();
            let mut left = len * k.clamp(0.0, 1.0);
            for p in points.windows(2) {
                let l = dist(p[1].0 - p[0].0, p[1].1 - p[0].1).max(1e-3);
                if left <= 0.0 { break; }
                let q = (left / l).min(1.0);
                u.line(p[0].0, p[0].1, p[0].0 + (p[1].0 - p[0].0) * q, p[0].1 + (p[1].1 - p[0].1) * q, width, c, 1.0);
                left -= l;
            }
        }
    }

    fn key(&self, u: &mut Ui, r: Rect, t: Touch, on: Option<Rgb>) -> (Rect, Rgb) {
        let r = r.grow(t.hover * 0.8 - t.press * 2.0).shift(0.0, -0.8 * t.hover);
        let c = mix(on.unwrap_or(W), u.pal.second, 0.3 * t.hover);
        if r.h > 36.0 { slash(u, r.shift(2.5, 2.5), K); }
        inked(u, r, c);
        (r, K)
    }
}
