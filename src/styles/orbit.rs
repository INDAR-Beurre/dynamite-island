use super::manga::{battery, controls, entry, label, photo, picture, query, transport, unread};
use super::*;
use std::f32::consts::{PI, TAU};
pub struct Orbit;
const W: Rgb = [255; 3];
const K: Rgb = [5; 3];
fn sq(x: f32, y: f32, r: f32) -> Rect {
    rect(x - r, y - r, 2. * r, 2. * r)
}
fn at(x: f32, y: f32, r: f32, t: f32) -> (f32, f32) {
    (x + r * t.cos(), y + r * t.sin())
}
fn circle(u: &mut Ui, x: f32, y: f32, r: f32, c: Rgb) {
    let s = u.s;
    for j in
        ((y - r) * s).floor().max(0.) as usize..(((y + r) * s).ceil() as usize).min(u.h as usize)
    {
        let d = ((r * s).powi(2) - (j as f32 + 0.5 - y * s).powi(2))
            .max(0.)
            .sqrt();
        let l = x * s - d;
        let b = x * s + d;
        let start = l.ceil().max(0.) as usize;
        let end = (b.floor() as usize).min(u.w as usize);
        if start >= end {
            continue;
        }
        let off = j * u.w as usize;
        for px in u.canvas[(off + start) * 4..(off + end) * 4].chunks_exact_mut(4) {
            px.copy_from_slice(&[c[2], c[1], c[0], 255]);
        }
        u.blend(start as i32 - 1, j as i32, c, start as f32 - l);
        u.blend(end as i32, j as i32, c, b - end as f32);
    }
}
fn ring(u: &mut Ui, x: f32, y: f32, r: f32, c: Rgb) {
    if r < 40. { return u.arc(x, y, r, 1., 0., 7., false, c, 1.); }
    // Thin rings visit just the circumference.
    let n = (r * 1.25).ceil() as usize;
    let mut p = (x + r, y);
    for i in 1..=n {
        let q = at(x, y, r, TAU * i as f32 / n as f32);
        u.line(p.0, p.1, q.0, q.1, 1., c, 1.);
        p = q;
    }
}
fn button(u: &mut Ui, x: f32, y: f32, r: f32, hit: Hit, on: bool) -> Rgb {
    let t = u.press(sq(x, y, r), hit);
    let c = if on { u.pal.lead } else { u.pal.surface };
    let r = r + 2. * t.hover - 3. * t.press;
    circle(u, x, y, r, mix(c, u.pal.second, 0.22 * t.hover));
    if on {
        K
    } else {
        W
    }
}
fn nav(u: &mut Ui, x: f32, y: f32, d: i32, h: Hit) {
    let c = button(u, x, y, 20., h, false);
    let dx = d as f32 * 3.;
    for dy in [-6., 6.] {
        u.line(x - dx, y + dy, x + dx, y, 2., c, 1.);
    }
}
fn dial(u: &mut Ui, x: f32, y: f32, which: u8, level: Option<f32>, c: Rgb) {
    let from = PI * 0.75;
    let sweep = PI * 1.5;
    let (k, t) = level
        .map(|v| {
            u.slide(
                sq(x, y, 74.),
                which,
                Track::Dial {
                    cx: x,
                    cy: y,
                    from,
                    sweep,
                },
                v,
            )
        })
        .unwrap_or_default();
    let k = k.clamp(0., 1.);
    for i in 0..=48 {
        let a = from + sweep * i as f32 / 48.;
        let (x0, y0) = at(x, y, 56., a);
        let (x1, y1) = at(x, y, if i % 6 == 0 { 70. } else { 66. }, a);
        u.line(
            x0,
            y0,
            x1,
            y1,
            3.,
            if i as f32 <= 48. * k && level.is_some() {
                c
            } else {
                u.pal.border
            },
            1.,
        );
    }
    circle(u, x, y, 48., u.pal.surface);
    label(
        u,
        x,
        y,
        84.,
        25.,
        W,
        &level.map_or("—".into(), |_| format!("{:.0}%", 100. * k)),
    );
    if level.is_some() {
        let (px, py) = at(x, y, 61., from + sweep * k);
        u.disc(px, py, 7. + 2. * t.hover, W, 1.);
    }
    let ink = button(
        u,
        x,
        y + 95.,
        20.,
        if which == 0 {
            Hit::DisplaySettings
        } else {
            Hit::SoundOutputs
        },
        false,
    );
    u.icon(
        if which == 0 { "sun" } else { "volume" },
        x,
        y + 95.,
        21.,
        ink,
    );
}
impl Style for Orbit {
    fn id(&self) -> &'static str {
        "orbit"
    }
    fn name(&self) -> &'static str {
        "Orbit"
    }
    fn radius(&self, p: Panel) -> f32 {
        match p {
            Panel::Music => 112.,
            Panel::Power => 96.,
            Panel::Calendar => 154.,
            Panel::Wallpaper => 126.,
            _ => 72.,
        }
    }
    fn moves(&self) -> Moves {
        Moves {
            damping: 0.11,
            grid: 0.,
        }
    }
    fn skin(&self, w: &ThemePalette) -> ThemePalette {
        let mut p = w.clone();
        p.background = mix(K, w.lead, 0.15);
        p.surface = mix(p.background, w.second, 0.20);
        p.border = mix(p.background, w.lead, 0.41);
        p.foreground = W;
        p.foreground_muted = mix(W, p.background, 0.28);
        p.lead = readable(w.lead, p.background, 7.);
        p.second = readable(w.second, p.background, 6.);
        p
    }
    fn size(&self, p: Panel, n: usize) -> (u32, u32) {
        match p {
            Panel::ControlCenter => (520, 430),
            Panel::Music => (564, 224),
            Panel::Calendar => (396, 396),
            Panel::Power => (520, 192),
            Panel::Launcher | Panel::Clipboard => (510, 116 + 54 * n.max(1) as u32),
            Panel::Wallpaper => (738, 252),
            Panel::Themes => (594, 358),
        }
    }
    fn parts(&self) -> &dyn Parts { self }

    fn draw(&self, u: &mut Ui, v: &View) {
        let (a, b, m, d) = (
            u.pal.lead,
            u.pal.second,
            u.pal.foreground_muted,
            u.pal.border,
        );
        match v {
            View::ControlCenter(v) => {
                label(u, 260., 40., 200., 33., W, &v.time);
                label(
                    u,
                    260.,
                    69.,
                    260.,
                    13.,
                    m,
                    &format!("{} · {}", v.weekday, v.date),
                );
                dial(u, 101., 115., 0, v.display, a);
                dial(u, 419., 115., 1, v.sound, b);
                let c = button(u, 260., 125., 32., Hit::Notifications, true);
                u.icon("bell", 260., 125., 28., c);
                label(u, 260., 174., 139., 14., W, &unread(v));
                label(u, 260., 197., 190., 12., m, &battery(v));
                for (i, t) in v.toggles.iter().enumerate() {
                    let x = 83. + 118. * i as f32;
                    let y = 277. - if i == 0 || i == 3 { 10. } else { 0. };
                    let z = u.press(rect(x - 54., y - 32., 108., 101.), Hit::Toggle(i));
                    let k = u
                        .spring(i as u32, t.on as u8 as f32, POP, 0.01)
                        .clamp(0., 1.);
                    let r = 29. + z.hover * 3. - z.press * 4.;
                    circle(u, x, y, r, mix(u.pal.surface, a, k));
                    u.icon(t.icon, x, y, 25., if k > 0.5 { K } else { W });
                    let (px, py) = at(x, y, r + 4., PI * (1.25 + 0.55 * k));
                    u.disc(px, py, 3., b, 1.);
                    label(u, x, y + 46., 110., 14., W, t.name);
                    label(u, x, y + 64., 108., 11., m, &t.state);
                }
                let sel = u.spring(12, v.profile as f32, GLIDE, 0.003);
                u.line(119., 373., 401., 373., 2., d, 1.);
                for (i, n) in PROFILES.iter().enumerate() {
                    let x = 119. + 141. * i as f32;
                    let t = u.press(rect(x - 64., 353., 128., 60.), Hit::Profile(i));
                    u.disc(x, 373., 5. + t.hover * 3., b, 1.);
                    label(u, x, 399., 121., 13., if i == v.profile { a } else { m }, n);
                }
                circle(u, 119. + 141. * sel, 373., 10., a);
            }
            View::Music(v) => {
                let phase = if v.playing { u.clock() * 1.7 } else { 0. };
                circle(u, 112., 112., 95., u.pal.surface);
                for r in [75., 81., 87., 94.] {
                    ring(u, 112., 112., r, d);
                }
                if let Some(img) = &v.cover {
                    photo(u, img, 160, 160, sq(112., 112., 66.), true);
                } else {
                    u.icon("volume", 112., 112., 53., a);
                }
                let k = u.spring(70, v.progress, GLIDE, 0.001);
                u.arc(112., 112., 96., 4., -PI / 2., k * TAU, true, a, 1.);
                let (x, y) = at(112., 112., 81., phase);
                u.disc(x, y, 5., b, 1.);
                let Some(name) = &v.title else {
                    label(u, 366., 88., 282., 37., a, &v.time);
                    return label(u, 366., 135., 282., 18., W, "Nothing playing");
                };
                label(u, 367., 54., 280., 22., W, name);
                label(
                    u,
                    367.,
                    83.,
                    280.,
                    15.,
                    b,
                    v.artist.as_deref().unwrap_or(""),
                );
                label(
                    u,
                    367.,
                    106.,
                    265.,
                    12.,
                    m,
                    &format!("{} / {}", v.elapsed, v.total),
                );
                for (i, n) in transport(v).iter().enumerate() {
                    let x = 286. + 81. * i as f32;
                    let c = button(
                        u,
                        x,
                        157.,
                        if i == 1 { 32. } else { 23. },
                        Hit::Transport(i as u8),
                        i == 1,
                    );
                    u.icon(n, x, 157., 22., c);
                }
            }
            View::Calendar(v) => {
                // Counted through the years, so December is next to January.
                let phase = u.spring(99, ((v.year - 2000) * 12) as f32 + v.number as f32, GLIDE, 0.003);
                ring(u, 198., 198., 184., d);
                for i in 0..12 {
                    let (x, y) = at(198., 198., 184., TAU * i as f32 / 12. - PI / 2.);
                    u.disc(x, y, 3., b, 1.);
                }
                let (x, y) = at(198., 198., 184., TAU * (phase - 1.) / 12. - PI / 2.);
                u.disc(x, y, 7., a, 1.);
                label(u, 198., 66., 194., 25., a, v.name);
                label(u, 198., 91., 120., 14., m, &v.year.to_string());
                nav(u, 100., 83., -1, Hit::Month(-1));
                nav(u, 296., 83., 1, Hit::Month(1));
                for (i, n) in WEEKDAYS.iter().enumerate() {
                    let x = 198. + (i as f32 - 3.) * 40.;
                    label(u, x, 125., 35., 12., b, &n[..2]);
                    for (j, row) in v.days.iter().enumerate() {
                        let y = 154. + j as f32 * 31.;
                        let today = v.today == Some((j, i));
                        if today {
                            circle(u, x, y, 15., a);
                        }
                        label(
                            u,
                            x,
                            y,
                            34.,
                            15.,
                            if today {
                                K
                            } else if row[i].1 {
                                W
                            } else {
                                mix(m, u.pal.background, 0.44)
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
                v.offset,
                v.total,
                v.rows.iter().map(|r| (r.name, "", r.icon)),
                false,
            ),
            View::Clipboard(v) => list(
                u,
                "Clipboard",
                &v.query,
                v.selected,
                v.offset,
                v.total,
                v.rows
                    .iter()
                    .map(|r| (r.label.as_str(), r.about.as_str(), r.image.as_deref())),
                true,
            ),
            View::Power(v) => {
                label(u, 260., 28., 210., 14., m, &v.uptime);
                for (i, t) in v.actions.iter().enumerate() {
                    let x = 76. + 92. * i as f32;
                    let y = 85. + (i as f32 - 2.).abs() * 7.;
                    let r = if i == 2 { 40. } else { 29. };
                    let c = button(u, x, y, r, Hit::Session(i), i == 2);
                    ring(u, x, y, r + 6., if i == 2 { a } else { d });
                    u.icon(t.icon, x, y, if i == 2 { 36. } else { 25. }, c);
                    label(u, x, 151., 89., 13., W, t.name);
                }
            }
            View::Wallpaper(v) => {
                label(u, 369., 26., 385., 16., a, &query(&v.query, "Wallpapers"));
                if v.around.is_empty() {
                    return label(u, 369., 126., 440., 22., W, "No matches");
                }
                for i in [0, 1, 2, 4, 5, 6, 3] {
                    if v.matches == 1 && i != 3 {
                        continue;
                    }
                    let wall = &v.around[i];
                    let delta = i as f32 - 3.;
                    let big = i == 3;
                    let x = 369. + delta * 76. + if big { 0. } else { delta.signum() * 46. };
                    let y = 120. + delta.abs() * 6.;
                    let r = if big { 72. } else { 41. - delta.abs() * 4. };
                    let t = u.press(sq(x, y, r), Hit::Wallpaper(wall.index));
                    let r = r + t.hover * 3. - t.press * 4.;
                    ring(u, x, y, r + 4., if big { a } else { d });
                    circle(u, x, y, r, u.pal.surface);
                    picture(u, wall, sq(x, y, r), true, big);
                }
                nav(u, 166., 208., -1, Hit::BrowseWalls(-1));
                nav(u, 572., 208., 1, Hit::BrowseWalls(1));
                label(u, 369., 214., 315., 14., W, &v.around[3].name);
                label(
                    u,
                    369.,
                    235.,
                    166.,
                    11.,
                    b,
                    &format!("{} / {}", v.place, v.matches),
                );
            }
            View::Themes(v) => {
                label(u, 297., 32., 374., 19., W, &query(&v.query, "Themes"));
                if v.rows.is_empty() {
                    label(u, 297., 167., 380., 22., m, "No matches");
                }
                for (i, t) in v.rows.iter().enumerate() {
                    let big = i == 0;
                    let x = if big {
                        297.
                    } else {
                        [0., 64., 156., 438., 530.][i]
                    };
                    let y = if big {
                        148.
                    } else if i == 1 || i == 4 {
                        135.
                    } else {
                        186.
                    };
                    let r = if big { 71. } else { 33. };
                    let z = u.press(sq(x, y, r + 8.), Hit::Theme(t.index));
                    let r = r + z.hover * 3. - z.press * 3.;
                    if let Some(w) = &t.cover {
                        picture(u, w, sq(x, y, r - 5.), true, big);
                    } else {
                        label(
                            u,
                            x,
                            y,
                            r * 1.5,
                            if big { 27. } else { 16. },
                            b,
                            &t.wallpapers.to_string(),
                        );
                    }
                    // One pass through the annulus for all six swatches.
                    let half = if big { 5.5 } else { 3.5 };
                    let s = u.s;
                    for py in ((y - r - half - 1.) * s) as i32..((y + r + half + 1.) * s) as i32 {
                        let dy = (py as f32 + 0.5) / s - y;
                        let range = |rad: f32| (rad * rad - dy * dy).max(0.).sqrt();
                        let far = range(r + half + 1.);
                        let near = range(r - half - 1.);
                        for side in [-1., 1.] {
                            let mid = (x + side * (far + near) * 0.5) * s;
                            let span = (far - near) * 0.5 * s;
                            for px in (mid - span).floor() as i32..(mid + span).ceil() as i32 {
                                let dx = (px as f32 + 0.5) / s - x;
                                let ang = dy.atan2(dx).rem_euclid(TAU) * 6. / TAU;
                                if ang.fract() < 0.97 {
                                    u.blend(
                                        px,
                                        py,
                                        t.colours[(ang as usize) % 6],
                                        (half - ((dx * dx + dy * dy).sqrt() - r).abs()) * s + 0.5,
                                    );
                                }
                            }
                        }
                    }
                    label(
                        u,
                        x,
                        y + r + 24.,
                        if big { 195. } else { 97. },
                        if big { 18. } else { 12. },
                        if big { a } else { W },
                        &t.name,
                    );
                }
                for (i, (n, h)) in controls(v).into_iter().enumerate() {
                    let x = 105. + i as f32 * 128.;
                    let z = u.press(rect(x - 54., 280., 108., 55.), h);
                    let c = if i == 3 || i == 0 && v.auto { a } else { m };
                    u.disc(x, 291., 5. + z.hover * 3. - z.press * 2., c, 1.);
                    label(u, x, 317., 103., 14., c, &n);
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
    offset: usize,
    total: usize,
    rows: impl ExactSizeIterator<Item = (&'a str, &'a str, Option<&'a [u8]>)>,
    clip: bool,
) {
    let n = rows.len();
    let cy = u.height() / 2. + 21.;
    label(u, 255., 39., 390., 21., u.pal.lead, &query(q, name));
    if n == 0 {
        return label(
            u,
            255.,
            101.,
            350.,
            17.,
            W,
            if q.is_empty() {
                "Nothing here yet"
            } else {
                "No matches"
            },
        );
    }
    let x_at = |y: f32| 54. + (y - cy).powi(2) / 490.;
    let yy = |i: f32| 94. + 54. * i;
    let selected = yy(u.spring(50, sel as f32, GLIDE, 0.003));
    for j in 0..(n - 1) * 9 {
        let y = 94. + j as f32 * 6.;
        u.disc(x_at(y), y, 1.5, u.pal.border, 1.);
    }
    ring(u, x_at(selected), selected, 24., u.pal.lead);
    for (i, (txt, meta, img)) in rows.enumerate() {
        let y = yy(i as f32);
        let x = x_at(y);
        let hit = if clip { Hit::Clip(i) } else { Hit::Launch(i) };
        let z = u.press(rect(x - 25., y - 26., 491. - x, 52.), hit);
        let active = i == sel;
        let c = if active { u.pal.lead } else { W };
        circle(
            u,
            x,
            y,
            19. + z.hover * 2. - z.press * 3.,
            if active { c } else { u.pal.surface },
        );
        entry(
            u,
            x,
            y,
            26.,
            img,
            clip,
            txt,
            if active { K } else { W },
            true,
        );
        let t = Type {
            font: u.medium,
            px: if active { 17. } else { 14. },
            track: 0.,
            colour: c,
        };
        let tx = x + 37. + z.hover * 4.;
        let s = u.fit(t, txt, 463. - tx);
        u.text(t, At::Left, tx, y - if clip { 8. } else { 0. }, &s);
        if clip {
            let t = Type {
                px: 11.,
                colour: u.pal.foreground_muted,
                ..t
            };
            let s = u.fit(t, meta, 454. - tx);
            u.text(t, At::Left, tx, y + 11., &s);
        }
    }
    label(
        u,
        255.,
        u.height() - 20.,
        180.,
        11.,
        u.pal.foreground_muted,
        &format!("{} / {}", offset + sel + 1, total),
    );
}

fn word<'a>(u: &Ui<'a>, how: Say, colour: Rgb) -> Type<'a> {
    let (px, font) = match how {
        Say::Head => (18., u.medium),
        Say::Title => (13.2, u.medium),
        Say::Body => (11.6, u.regular),
        Say::Note => (10.4, u.regular),
    };
    Type { font, px, track: 0., colour }
}

impl Parts for Orbit {
    fn bend(&self, h: f32) -> f32 { (h * 0.5).min(34.) }

    fn say(&self, u: &mut Ui, how: Say, a: At, x: f32, cy: f32, max: f32, text: &str, c: Rgb) -> f32 {
        let t = word(u, how, c);
        let text = u.fit(t, text, max);
        u.text(t, a, x, cy, &text)
    }
    fn wide(&self, u: &Ui, how: Say, text: &str) -> f32 { u.text_width(word(u, how, W), text) }

    fn figures(&self, u: &mut Ui, text: &str, cx: f32, cy: f32) {
        // A moon goes round the pill once an hour.
        if let Some(m) = text.split_once(':').and_then(|t| t.1.get(..2)?.parse::<f32>().ok()) {
            let (rx, ry, r) = (u.width() * 0.5 - 4.5, u.height() * 0.5 - 4.5, u.height() * 0.5 - 4.5);
            // Equal steps along the outline, from the middle of the top.
            let (flat, bend) = (2. * (rx - r), PI * r);
            let mut d = m / 60. * 2. * (flat + bend);
            let (mx, my) = (u.width() * 0.5, cy);
            let side = flat * 0.5;
            let p = if d < side { (mx + d, my - ry) }
                else if { d -= side; d < bend } { at(mx + side, my, r, d / r - PI * 0.5) }
                else if { d -= bend; d < flat } { (mx + side - d, my + ry) }
                else if { d -= flat; d < bend } { at(mx - side, my, r, d / r + PI * 0.5) }
                else { (mx - side + d - bend, my - ry) };
            let c = u.pal.lead;
            if u.width() < 110. { u.disc(p.0, p.1, 2.1, c, 1.); }
        }
        u.text(Type { font: u.medium, px: 14., track: 0.01, colour: W }, At::Centre, cx, cy, text);
    }

    fn mark(&self, u: &mut Ui, sign: Sign, r: Rect, c: Rgb, plate: bool) {
        let Some(font) = sign.font else { return };
        if plate {
            let (x, y, k, line) = (r.cx(), r.cy(), r.w * 0.5, u.pal.border);
            ring(u, x, y, k, line);
            u.disc(x, y, k * 0.76, c, 1.);
            let (px, py) = at(x, y, k, -PI * 0.25);
            let moon = u.pal.second;
            u.disc(px, py, k * 0.13, moon, 1.);
            u.symbol(font, sign.ch, x, y, k * 0.95, K);
        } else {
            u.symbol(font, sign.ch, r.cx(), r.cy(), r.w * 0.84, c);
        }
    }

    fn art(&self, u: &mut Ui, rgba: &[u8], n: u32, r: Rect) {
        let k = r.w * 0.5;
        if r.w < 30. { return u.image(rgba, n, n, r, k, 1.); }
        let (line, moon) = (u.pal.border, u.pal.second);
        u.image(rgba, n, n, r.grow(-3.), k - 3., 1.);
        ring(u, r.cx(), r.cy(), k, line);
        let (px, py) = at(r.cx(), r.cy(), k, -PI * 0.25);
        u.disc(px, py, 2.6, moon, 1.);
    }

    fn meter(&self, u: &mut Ui, r: Rect, level: f32, c: Rgb) {
        let (y, dim, k) = (r.cy(), u.pal.border, level.clamp(0., 1.));
        let (x0, x1) = (r.x + 5., r.right() - 5.);
        let n = ((x1 - x0) / 6.).round().max(1.) as i32;
        for i in 0..=n {
            let q = i as f32 / n as f32;
            let h = if i % 5 == 0 { 5. } else { 3. };
            u.line(x0 + (x1 - x0) * q, y - h, x0 + (x1 - x0) * q, y + h, 1.6, if q <= k { c } else { dim }, 1.);
        }
        let x = x0 + (x1 - x0) * k;
        let bg = u.pal.background;
        u.disc(x, y, 7.5, bg, 1.);
        u.disc(x, y, 5.5, W, 1.);
    }

    fn beat(&self, u: &mut Ui, r: Rect, t: f32) {
        // Two bodies round a third.
        let (x, y, k, line) = (r.cx(), r.cy(), r.h * 0.5, u.pal.border);
        let (a, b) = (u.pal.lead, u.pal.second);
        ring(u, x, y, k, line);
        u.disc(x, y, k * 0.34 * (1. + 0.16 * (t * 9.).sin()), a, 1.);
        for (i, c) in [(0., b), (1., W)] {
            let (px, py) = at(x, y, k, t * (2.6 + i) + i * PI);
            u.disc(px, py, k * 0.23, c, 1.);
        }
    }

    fn wave(&self, u: &mut Ui, r: Rect, bars: &[f32; BARS]) {
        // Beads on a string, each as large as it is loud.
        let (a, b, line) = (u.pal.lead, u.pal.second, u.pal.border);
        let pitch = r.w / BARS as f32;
        u.line(r.x, r.cy(), r.right(), r.cy(), 1., line, 1.);
        for (i, k) in bars.iter().enumerate() {
            let x = r.x + (i as f32 + 0.5) * pitch;
            let off = r.h * 0.42 * k * if i % 2 == 0 { 1. } else { -1. };
            u.line(x, r.cy(), x, r.cy() + off, 1., line, 1.);
            u.disc(x, r.cy() + off, 1.1 + 1.9 * k, if i % 2 == 0 { a } else { b }, 1.);
        }
    }

    fn spin(&self, u: &mut Ui, cx: f32, cy: f32, r: f32, t: f32) {
        let (a, b, line) = (u.pal.lead, u.pal.second, u.pal.border);
        ring(u, cx, cy, r, line);
        u.disc(cx, cy, r * 0.3, b, 1.);
        // Faster when it is near, as it should be.
        let th = t * 6. + 0.5 * (t * 6.).sin();
        for i in 0..6 {
            let (x, y) = at(cx, cy, r, th - i as f32 * 0.24);
            u.disc(x, y, 2.5 - i as f32 * 0.3, a, 1. - i as f32 * 0.16);
        }
    }

    fn key(&self, u: &mut Ui, r: Rect, t: Touch, on: Option<Rgb>) -> (Rect, Rgb) {
        let r = r.grow(t.hover * 0.8 - t.press * 1.6);
        let c = mix(on.unwrap_or(u.pal.surface), u.pal.second, 0.22 * t.hover);
        u.round(r, r.h * 0.5, c, 1.);
        (r, if on.is_some() { K } else { W })
    }
}
