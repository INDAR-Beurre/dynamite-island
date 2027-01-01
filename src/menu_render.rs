//! Render the visible menu at device resolution, and choreograph what is in it.
//!
//! One tightly sized image is kept across flicks instead of repainting both
//! endpoints on full stage canvases. When a menu arrives, that image is cut
//! into the elements it is made of (a tile, a row, a date) and each one
//! springs into place on its own clock: outward from the pill when the island
//! opens, along the direction of travel when it switches menus.
use super::*;
use std::time::Instant;

/// All times are at the default animation speed; `anim_ms` scales them.
/// The shell leads by this much when the pill opens.
const OPEN_LEAD_MS: f32 = 8.0;
/// First element to last element.
const SPREAD_MS: f32 = 105.0;
/// The same between two menus, where the shell is already there and must not
/// stand empty.
const SWITCH_SPREAD_MS: f32 = 60.0;
/// One element, start to rest.
const ELEMENT_MS: f32 = 270.0;
const FADE_IN_MS: f32 = 80.0;
/// Old content leaving on a menu switch. `reuse` holds it exactly this long.
const SWITCH_OUT_MS: f32 = 32.0;
const CLOSE_OUT_MS: f32 = 95.0;

/// How long content keeps moving after the shell has landed.
pub(super) fn content_tail(shell_ms: f32, time_scale: f32, opening: bool) -> Duration {
    let lead = if opening { OPEN_LEAD_MS } else { SWITCH_OUT_MS + 16.0 };
    let spread = if opening { SPREAD_MS } else { SWITCH_SPREAD_MS };
    let total = (lead + spread + ELEMENT_MS) * time_scale;
    Duration::from_millis((total - shell_ms).max(0.0).round() as u64)
}

pub(super) fn physical_bounds(r: (i32, i32, i32, i32), s: f32) -> (i32, i32, i32, i32) {
    (
        (r.0 as f32 * s).floor() as i32,
        (r.1 as f32 * s).floor() as i32,
        (r.2 as f32 * s).ceil() as i32,
        (r.3 as f32 * s).ceil() as i32,
    )
}

/// Opens out of the pill and back into it, drawn at device resolution. In a
/// style of its own the notification list does so too.
pub(super) fn is_panel(s: IslandState) -> bool {
    MENU_CYCLE.contains(&s) || (s == IslandState::Notifications && styles::current().is_some())
}

/// Which way the new menu lies in the cycle: 1 next, -1 previous. 0 when
/// either end is not a menu, i.e. the island opens or closes.
fn travel(from: IslandState, to: IslandState) -> i32 {
    let at = |s| MENU_CYCLE.iter().position(|m| *m == s);
    match (at(from), at(to)) {
        (Some(a), Some(b)) if a != b => {
            let n = MENU_CYCLE.len();
            if (b + n - a) % n <= n / 2 { 1 } else { -1 }
        }
        _ => 0,
    }
}

/// Where a menu shows the time itself: centre and size, panel-local. The
/// pill's clock flies there instead of fading out.
fn clock_anchor(state: IslandState, font: &fontdue::Font) -> Option<(f32, f32, f32)> {
    match state {
        IslandState::ControlCenter => {
            let (x, y) = controlcenter_panel::header_clock_center(font, &hhmm());
            Some((x, y, controlcenter_panel::HEADER_CLOCK_PX))
        }
        _ => None,
    }
}

/// One element of a panel, in image px.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cell {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Cell {
    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x0 as f32 && x < self.x1 as f32 && y >= self.y0 as f32 && y < self.y1 as f32
    }
}

/// Split a panel image into its elements along the empty space between them.
/// Works on pixels, so it follows any layout and never cuts through a glyph.
fn find_cells(px: &[u8], w: i32, h: i32, radius: f32, sf: f32, bg: [u8; 4]) -> Vec<Cell> {
    // The outline is not content: skip the rim, including round the corners.
    let rim = 3.0 * sf;
    let inked = |x: i32, y: i32| {
        let i = ((y * w + x) * 4) as usize;
        (0..3).any(|c| px[i + c].abs_diff(bg[c]) > 5)
    };
    let mut ink = vec![false; (w * h) as usize];
    for y in rim as i32..h - rim as i32 {
        for x in rim as i32..w - rim as i32 {
            let corner = (x as f32) < radius || (x as f32) >= w as f32 - radius;
            if corner
                && design::sdf(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, radius) > -rim
            {
                continue;
            }
            ink[(y * w + x) as usize] = inked(x, y);
        }
    }
    let mut cells = Vec::new();
    split(&ink, w, Cell { x0: 0, y0: 0, x1: w, y1: h }, true, false, sf, &mut cells);
    cells
}

/// Recursive cut, alternating rows and columns, until neither finds a gap.
fn split(ink: &[bool], w: i32, c: Cell, rows: bool, stuck: bool, sf: f32, out: &mut Vec<Cell>) {
    // Lines of one label sit closer together than separate elements do.
    let gap = (if rows { 5.0 } else { 8.0 } * sf) as i32;
    let (a0, a1) = if rows { (c.y0, c.y1) } else { (c.x0, c.x1) };
    let full = |a: i32| {
        if rows {
            ink[(a * w + c.x0) as usize..(a * w + c.x1) as usize].contains(&true)
        } else {
            (c.y0..c.y1).any(|y| ink[(y * w + a) as usize])
        }
    };
    let mut runs: Vec<(i32, i32)> = Vec::new();
    for a in (a0..a1).filter(|a| full(*a)) {
        match runs.last_mut() {
            Some(r) if a - r.1 < gap => r.1 = a + 1,
            _ => runs.push((a, a + 1)),
        }
    }
    let single = runs.len() == 1;
    for (r0, r1) in runs {
        let part = if rows { Cell { y0: r0, y1: r1, ..c } } else { Cell { x0: r0, x1: r1, ..c } };
        if single && stuck {
            out.push(part);
        } else {
            split(ink, w, part, !rows, single, sf, out);
        }
    }
}

/// Offset (device px) and opacity of an element.
#[derive(Clone, Copy)]
struct Pose {
    dx: f32,
    dy: f32,
    alpha: f32,
}

/// When an element starts, 0..1 of the spread. `cx`, `cy` are its centre as a
/// fraction of the panel.
fn order(dir: i32, cx: f32, cy: f32) -> f32 {
    match dir {
        0 => 0.68 * cy + 0.32 * (2.0 * cx - 1.0).abs(),
        1 => 0.7 * cx + 0.3 * cy,
        _ => 0.7 * (1.0 - cx) + 0.3 * cy,
    }
}

fn arriving(dir: i32, cx: f32, cy: f32, ms: f32, sf: f32) -> Pose {
    let t = ms - order(dir, cx, cy) * if dir == 0 { SPREAD_MS } else { SWITCH_SPREAD_MS };
    let left = 1.0 - morph::Easing::spring_at(0.66, 21.0, ELEMENT_MS / 1000.0, t / ELEMENT_MS);
    // Ease out: ink shows from the first frame, so the shell is never bare.
    let alpha = 1.0 - (1.0 - (t / FADE_IN_MS).clamp(0.0, 1.0)).powi(2);
    if dir == 0 {
        // Out of the pill: down, and away from the centre line.
        Pose { dx: (0.5 - cx) * 18.0 * left * sf, dy: -26.0 * left * sf, alpha }
    } else {
        // What lies further on comes from further away.
        let far = 26.0 + 20.0 * order(dir, cx, cy);
        Pose { dx: dir as f32 * far * left * sf, dy: 0.0, alpha }
    }
}

fn leaving(dir: i32, cx: f32, ms: f32, sf: f32) -> Pose {
    if dir == 0 {
        let e = morph::smoothstep(0.0, CLOSE_OUT_MS, ms);
        Pose { dx: (0.5 - cx) * 40.0 * e * sf, dy: -14.0 * e * sf, alpha: 1.0 - e }
    } else {
        let e = (ms / SWITCH_OUT_MS).clamp(0.0, 1.0);
        // Gathers speed on its way out.
        Pose { dx: -dir as f32 * 18.0 * e * e * sf, dy: 0.0, alpha: 1.0 - e }
    }
}

/// How far a nav disc has come out of the island: 0 inside it, 1 at rest.
/// It buds off when the island opens and is swallowed when it closes. On a
/// switch the side being travelled to gulps its disc and spits it out again.
fn budding(scene: &Scene, side: i32) -> f32 {
    const OPEN_AT: f32 = 90.0;
    const OUT_MS: f32 = 290.0;
    const GULP_MS: f32 = 85.0;
    let Some(f) = scene.moving() else { return 1.0 };
    let ms = f.elapsed_ms / scene.time_scale;
    let out = |t: f32| morph::Easing::spring_at(0.5, 19.0, OUT_MS / 1000.0, t / OUT_MS);
    if scene.closing() {
        1.0 - morph::smoothstep(0.0, 95.0, ms)
    } else if scene.opening() {
        out(ms - OPEN_AT)
    } else if travel(scene.from, scene.to) == side {
        if ms < GULP_MS { 1.0 - morph::smoothstep(0.0, GULP_MS, ms) } else { out(ms - GULP_MS) }
    } else {
        1.0
    }
}

/// The island is a drop on its way between two shapes: rounder in the middle
/// of a movement than at either end.
fn drop_radius(scene: &Scene, f: &morph::MorphFrame) -> f32 {
    let p = f.progress.clamp(0.0, 1.0);
    let round = if scene.opening() || scene.closing() { 90.0 } else { 26.0 };
    f.radius + round * 4.0 * p * (1.0 - p)
}

#[derive(Default)]
pub(super) struct MenuImage {
    state: Option<IslandState>,
    pixels: Vec<u8>,
    scale: f32,
    width: u32,
    height: u32,
    waiting_since: Option<Instant>,
    cells: Vec<Cell>,
    /// When the current content started arriving, and from which direction.
    entered: Option<(Instant, i32)>,
    /// Which rows (panel fraction) take part in the entrance. A page turn
    /// moves the page, not the header above it.
    rows: (f32, f32),
    /// The last frame showed this content leaving for the pill.
    was_closing: bool,
}

/// What one frame shows. `from == to` is a resize of the same menu.
pub(super) struct Scene<'a> {
    pub from: IslandState,
    pub to: IslandState,
    pub frame: Option<&'a morph::MorphFrame>,
    pub now: Instant,
    /// `anim_ms` relative to its default.
    pub time_scale: f32,
}

impl<'a> Scene<'a> {
    fn moving(&self) -> Option<&'a morph::MorphFrame> {
        self.frame.filter(|f| !f.done)
    }
    fn closing(&self) -> bool {
        !is_panel(self.to) && is_panel(self.from)
    }
    fn opening(&self) -> bool {
        is_panel(self.to) && !is_panel(self.from)
    }
    fn ms_since(&self, t: Instant) -> f32 {
        self.now.saturating_duration_since(t).as_secs_f32() * 1000.0 / self.time_scale
    }
}

impl MenuImage {
    /// The picture is out of date; draw the menu anew.
    pub fn forget(&mut self) {
        self.state = None;
    }

    pub fn is_populated(&self) -> bool {
        self.state.is_some()
    }

    /// Bring the content of the open menu in again after a page turn in
    /// direction `dir`. Only rows within `rows` move.
    pub fn turn_page(&mut self, now: Instant, dir: i32, rows: (f32, f32)) {
        self.entered = Some((now, dir));
        self.rows = rows;
    }

    /// Briefly hold the outgoing image during an ordinary switch. Repeated
    /// retargets can restart the spring on every frame, so bound that hold
    /// independently of the spring's progress.
    fn reuse(
        &mut self,
        state: IslandState,
        scale: f32,
        progress: Option<f32>,
        now: Instant,
    ) -> bool {
        if let Some(p) = progress.filter(|_| self.scale == scale && self.state.is_some()) {
            if self.state == Some(state) {
                self.waiting_since = None;
                return true;
            }
            let since = self.waiting_since.get_or_insert(now);
            if p < 0.42 && now.duration_since(*since) < Duration::from_millis(32) {
                return true;
            }
        }
        self.waiting_since = None;
        false
    }

    pub fn prepare(
        &mut self,
        scene: &Scene,
        scale: f32,
        font: &fontdue::Font,
        icons: Option<&fontdue::Font>,
        lock: &lockscreen::LockscreenData,
    ) {
        if scene.closing() {
            // The panel is on its way out; what is on screen is all we need.
            self.ensure_cells();
            self.was_closing = true;
            return;
        }
        // Reopened on the way out: what is left on screen arrives anew.
        let reopened = std::mem::take(&mut self.was_closing);
        let state = scene.to;
        if reopened && self.state != Some(state) {
            self.state = None;
        }
        // A search changes the content along with the height, so a resize
        // always repaints. Otherwise keep the last visible panel while the
        // new spring is just starting: if the user has already moved on by
        // the handoff, no raster work is spent on the skipped destination.
        let progress = scene.moving().filter(|_| scene.from != state).map(|f| f.progress);
        if self.reuse(state, scale, progress, scene.now) {
            if reopened {
                self.entered = Some((scene.now, 0));
                self.rows = (0.0, 1.0);
            }
            self.ensure_cells();
            return;
        }
        let fresh = self.state != Some(state);
        if fresh {
            motion::reset();
        }
        let (pw, ph) = state.size();
        self.scale = scale;
        self.width = (pw as f32 * scale).round() as u32;
        self.height = (ph as f32 * scale).round() as u32;
        self.state = Some(state);
        self.cells.clear();
        let len = (self.width * self.height * 4) as usize;
        if self.pixels.capacity() < len {
            self.pixels = vec![0; len];
        } else {
            self.pixels.resize(len, 0);
            // The notification renderer leaves transparent corners untouched.
            if state == IslandState::Notifications {
                self.pixels.fill(0);
            }
        }
        let (cal, wall, theme) = *SELECTION.read().unwrap();
        design::set_sweep(f32::NAN);
        let reskin = design::step_skin(scene.now, fresh || cfg().anim_ms == 0);
        motion::begin(
            scene.now,
            if cfg().anim_ms == 0 { 0.0 } else { (1.0 / scene.time_scale).clamp(0.3, 3.0) },
        );
        draw_panel_into(
            &mut self.pixels,
            self.width,
            self.height,
            state,
            font,
            icons,
            lock,
            None,
            (0.0, 0.0),
            cal,
            wall,
            theme,
            false,
        );
        if reskin {
            motion::keep_moving();
        }
        motion::end();
        if scene.moving().is_none() {
            self.entered = None;
        } else if fresh {
            let lead = if scene.opening() { OPEN_LEAD_MS * scene.time_scale } else { 0.0 };
            self.rows = (0.0, 1.0);
            self.entered = Some((
                scene.now + Duration::from_micros((lead * 1000.0) as u64),
                travel(scene.from, state),
            ));
        }
        if self.entered.is_some() {
            self.ensure_cells();
        }
    }

    fn ensure_cells(&mut self) {
        let Some(state) = self.state.filter(|_| self.cells.is_empty()) else { return };
        self.cells = find_cells(
            &self.pixels,
            self.width as i32,
            self.height as i32,
            state.radius() * self.scale,
            self.scale,
            bgra(styles::background(state)),
        );
    }

    pub fn paint(
        &self,
        dst: &mut [u8],
        w: u32,
        h: u32,
        scene: &Scene,
        font: &fontdue::Font,
        previous_pixels: Option<(i32, i32, i32, i32)>,
    ) {
        let sf = self.scale;
        if let Some(old) = previous_pixels {
            clear_rect(dst, w, h, physical_bounds(old, sf));
        }
        let top = (STAGE_PAD_TOP * sf).round() as i32;
        // Shadow and nav discs belong to open menus only.
        let mut chrome = 1.0;
        let (pw, ph, radius) = if let Some(f) = scene.moving() {
            let pw = (f.width * sf).round() as i32;
            let ph = (f.height * sf).round() as i32;
            let radius = (drop_radius(scene, f) * sf).min(pw.min(ph) as f32 * 0.5);
            if scene.opening() {
                chrome = morph::smoothstep(0.35, 1.0, f.progress);
            } else if scene.closing() {
                chrome = 1.0 - morph::smoothstep(0.0, 0.6, f.progress);
            }
            let grid = (styles::moves().grid * sf).round() as i32;
            let snap = |v: i32| if grid > 1 { (v + grid / 2) / (2 * grid) * 2 * grid } else { v };
            let (pw, ph) = (snap(pw).max(2), snap(ph).max(2));
            let shell = Shell::new(w as i32, h as i32, (w as i32 - pw) / 2, top, pw, ph, radius, scene, sf);
            shell.fill(dst);
            self.paint_cells(dst, &shell, scene, f, font);
            shell.outline(dst, sf);
            (pw, ph, radius)
        } else {
            blit_panel(
                dst,
                w,
                h,
                &self.pixels,
                self.width,
                self.height,
                (w as i32 - self.width as i32) / 2,
                top,
            );
            (self.width as i32, self.height as i32, scene.to.radius() * sf)
        };
        if chrome <= 0.0 || !(is_panel(scene.to) || scene.closing()) {
            return;
        }
        let x = (w as i32 - pw) / 2;
        let y = top;
        // Visit only the outside edge for shadows. Never walk the opaque interior.
        let pad = (sf * (PANEL_SHADOW_BLUR + PANEL_SHADOW_OFF.1 + 1.0)) as i32;
        let l = (x - pad).max(0);
        let r = (x + pw + pad).min(w as i32);
        for py in (y - pad).max(0)..(y + ph + pad).min(h as i32) {
            let inside = py >= y && py < y + ph;
            let start = if inside {
                (x + radius.ceil() as i32).clamp(l, r)
            } else {
                r
            };
            let end = if inside {
                (x + pw - radius.ceil() as i32).clamp(start, r)
            } else {
                r
            };
            for px in (l..start).chain(end..r) {
                let i = ((py as u32 * w + px as u32) * 4) as usize;
                if dst[i + 3] != 0 {
                    continue;
                }
                let a = panel_shadow_alpha(
                    (px as f32 + 0.5) / sf,
                    (py as f32 + 0.5) / sf,
                    x as f32 / sf,
                    y as f32 / sf,
                    pw as f32 / sf,
                    ph as f32 / sf,
                    radius / sf,
                );
                dst[i + 3] = (a * chrome * 255.0) as u8;
            }
        }
        let menu = if scene.closing() { scene.from } else { scene.to };
        if !MENU_CYCLE.contains(&menu) {
            return;
        }
        let off = (NAV_DISC_GAP + NAV_DISC_R) * sf;
        let cy = top as f32 + ph as f32 * 0.5;
        for side in [-1, 1] {
            let edge = if side < 0 { x as f32 } else { (x + pw) as f32 };
            let out = budding(scene, side);
            if scene.moving().is_none() || out == 1.0 {
                draw_nav_disc_scaled(dst, w, h, edge + side as f32 * off, cy, side as f32, 1.0, sf, styles::discs(menu));
            } else {
                let shell = Shell::new(w as i32, h as i32, x, y, pw, ph, radius, scene, sf);
                shell.bud(dst, side as f32, cy, out, sf);
            }
        }
    }

    fn paint_cells(
        &self,
        dst: &mut [u8],
        shell: &Shell,
        scene: &Scene,
        f: &morph::MorphFrame,
        font: &fontdue::Font,
    ) {
        let sf = self.scale;
        let (iw, ih) = (self.width as f32, self.height as f32);
        let left = (shell.w - self.width as i32) / 2;
        let dir = travel(scene.from, scene.to);
        let since_start = f.elapsed_ms / scene.time_scale;
        // Milliseconds this content has been leaving, if it is.
        let out = if scene.closing() {
            Some(since_start)
        } else {
            self.waiting_since.map(|t| scene.ms_since(t))
        };
        let menu = if scene.closing() { scene.from } else { scene.to };
        let flight = (!f.landed() && (scene.opening() || scene.closing()))
            .then(|| clock_anchor(menu, font))
            .flatten()
            // A style writes the time its own way in either place.
            .filter(|_| styles::current().is_none())
            .map(|(x, y, px)| (x * sf, y * sf, px * sf))
            // Without a matching element the panel would show two clocks.
            .filter(|(x, y, _)| self.cells.iter().any(|c| c.contains(*x, *y)));
        for c in &self.cells {
            if flight.is_some_and(|(x, y, _)| c.contains(x, y)) {
                continue;
            }
            let cx = (c.x0 + c.x1) as f32 * 0.5 / iw;
            let cy = (c.y0 + c.y1) as f32 * 0.5 / ih;
            let mut pose = Pose { dx: 0.0, dy: 0.0, alpha: 1.0 };
            if let Some((at, from_dir)) = self.entered.filter(|_| cy >= self.rows.0 && cy <= self.rows.1) {
                pose = arriving(from_dir, cx, cy, scene.ms_since(at), sf);
            }
            if let Some(ms) = out {
                let l = leaving(dir, cx, ms, sf);
                pose = Pose { dx: pose.dx + l.dx, dy: pose.dy + l.dy, alpha: pose.alpha * l.alpha };
            }
            shell.blit(dst, &self.pixels, self.width as i32, *c, left, pose);
        }
        if f.landed() || !(scene.opening() || scene.closing()) {
            return;
        }
        // The pill's own clock, between its resting place and the menu's.
        let rest = lock_timer::text_px(pill_h()) * sf;
        let mid = (shell.w as f32 * 0.5, shell.y as f32 + pill_h() * 0.5 * sf);
        let (x, y, px, alpha) = match flight {
            Some((ax, ay, apx)) => {
                let q = if scene.opening() { f.progress } else { 1.0 - f.progress }.clamp(0.0, 1.0);
                let lerp = |a: f32, b: f32| a + (b - a) * q;
                (lerp(mid.0, left as f32 + ax), lerp(mid.1, shell.y as f32 + ay), lerp(rest, apx), 1.0)
            }
            None if scene.opening() => {
                (mid.0, mid.1, rest, 1.0 - morph::smoothstep(0.0, 70.0, since_start))
            }
            None => (mid.0, mid.1, rest, morph::smoothstep(0.45, 0.95, f.progress.min(1.0))),
        };
        if alpha <= 0.0 {
            return;
        }
        let (cw, ch) = IslandState::Collapsed.size();
        if let Some(t) = styles::time_tile(&hhmm(), cw as f32, ch as f32, sf, font) {
            let at = ((x - t.w as f32 * 0.5).round() as i32, (y - t.h as f32 * 0.5).round() as i32);
            styles::ink(dst, shell.w, shell.h, &t, at.0, at.1, alpha);
            return;
        }
        let win = (px * 6.0).ceil();
        draw_text_centred_in(
            dst,
            shell.w as u32,
            shell.h as u32,
            (x - win * 0.5).round() as i32,
            (y - win * 0.5).round() as i32,
            win as u32,
            win as u32,
            clock_font().unwrap_or(font),
            &hhmm(),
            // Half-pixel sizes keep the glyph cache from growing per frame.
            (px * 2.0).round() * 0.5,
            alpha,
        );
    }
}

fn bgra(c: [u8; 3]) -> [u8; 4] {
    [c[2], c[1], c[0], 255]
}

/// The animated capsule on the stage: its rectangle, and the span of fully
/// covered pixels in each of its rows.
struct Shell {
    w: i32,
    h: i32,
    x: i32,
    y: i32,
    pw: i32,
    ph: i32,
    radius: f32,
    /// Fill of the shape right now, and what the menu's picture is filled with.
    bg: [u8; 4],
    image_bg: [u8; 4],
    corners: styles::Corners,
    frame: Option<(f32, [u8; 3])>,
    discs: [[u8; 3]; 3],
    sf: f32,
    /// Movement in steps of this many px, 1 = smooth.
    grid: f32,
}

impl Shell {
    #[allow(clippy::too_many_arguments)]
    fn new(w: i32, h: i32, x: i32, y: i32, pw: i32, ph: i32, radius: f32, scene: &Scene, sf: f32) -> Self {
        let menu = if scene.closing() { scene.from } else { scene.to };
        let fill = styles::background(menu);
        Self {
            w, h, x, y, pw, ph, radius,
            bg: bgra(fill),
            image_bg: bgra(fill),
            corners: styles::corners(menu),
            frame: styles::dressed(menu).and_then(|s| s.frame()).map(|f| (styles::frame_width(f.0, ph as f32 / sf), f.1)),
            discs: styles::discs(menu),
            sf,
            grid: (styles::moves().grid * sf).round().max(1.0),
        }
    }

    /// Covered pixels of stage row `sy`, and the coverage of the pixel just
    /// outside either end.
    fn span(&self, sy: i32) -> Option<(i32, i32, f32)> {
        let row = sy - self.y;
        if row < 0 || row >= self.ph || sy < 0 || sy >= self.h {
            return None;
        }
        let cy = row.min(self.ph - 1 - row) as f32 + 0.5;
        let inset = self.corners.inset(self.radius, cy, self.sf);
        let solid = inset.ceil();
        let x0 = (self.x + solid as i32).max(0);
        let x1 = (self.x + self.pw - solid as i32).min(self.w);
        (x1 > x0).then_some((x0, x1, solid - inset))
    }

    fn fill(&self, dst: &mut [u8]) {
        for sy in self.y..self.y + self.ph {
            let Some((x0, x1, coverage)) = self.span(sy) else { continue };
            let off = (sy * self.w) as usize * 4;
            let line = &mut dst[off..off + self.w as usize * 4];
            fill(&mut line[x0 as usize * 4..x1 as usize * 4], self.bg);
            // Antialias just the two moving boundary pixels.
            if coverage > 0.0 && x0 > 0 && x1 < self.w {
                let fringe = self.bg.map(|c| (c as f32 * coverage).round() as u8);
                for x in [x0 - 1, x1] {
                    let i = x as usize * 4;
                    line[i..i + 4].copy_from_slice(&fringe);
                }
            }
        }
    }

    /// Composite one element of the panel image, clipped to the capsule.
    /// Offsets are whole pixels so text stays crisp while it moves.
    fn blit(&self, dst: &mut [u8], src: &[u8], src_w: i32, c: Cell, left: i32, pose: Pose) {
        let a = (pose.alpha.clamp(0.0, 1.0) * 256.0) as i32;
        if a <= 0 {
            return;
        }
        let snap = |v: f32| ((v / self.grid).round() * self.grid) as i32;
        let (dx, dy) = (left + snap(pose.dx), self.y + snap(pose.dy));
        for row in c.y0..c.y1 {
            let Some((x0, x1, _)) = self.span(row + dy) else { continue };
            let (from, to) = (x0.max(c.x0 + dx), x1.min(c.x1 + dx));
            if to <= from {
                continue;
            }
            let n = (to - from) as usize * 4;
            let d = ((row + dy) * self.w + from) as usize * 4;
            let s = (row * src_w + from - dx) as usize * 4;
            for (d, s) in dst[d..d + n].chunks_exact_mut(4).zip(src[s..s + n].chunks_exact(4)) {
                // Nearly every pixel is empty, or lands on empty shell.
                let (d, s): (&mut [u8; 4], &[u8; 4]) = (d.try_into().unwrap(), s.try_into().unwrap());
                if *s == self.image_bg {
                    continue;
                }
                if a == 256 && *d == self.bg {
                    *d = *s;
                    continue;
                }
                for k in 0..3 {
                    // Neighbours may briefly overlap; the empty part of one
                    // element must not wipe the ink of another.
                    let bg = self.bg[k] as i32;
                    let v = bg + (((s[k] as i32 - bg) * a) >> 8);
                    if (v - bg).abs() > (d[k] as i32 - bg).abs() {
                        d[k] = v as u8;
                    }
                }
            }
        }
    }

    /// A nav disc part-way out of the island, joined to it by a neck that
    /// thins and snaps as the disc gets away.
    fn bud(&self, dst: &mut [u8], side: f32, cy: f32, out: f32, sf: f32) {
        let r = NAV_DISC_R * sf * (0.55 + 0.45 * out.clamp(0.0, 1.0));
        let reach = (NAV_DISC_GAP + NAV_DISC_R) * sf;
        let edge = if side < 0.0 { self.x as f32 } else { (self.x + self.pw) as f32 };
        let cx = edge + side * (reach * out - r * (1.0 - out));
        let neck = 36.0 * sf * morph::smoothstep(0.0, 0.4, out) * (1.0 - morph::smoothstep(0.62, 1.0, out)) + 0.01;
        let (mut x0, mut x1) = (edge.min(cx - r - 2.0) as i32, (cx + r + 2.0) as i32);
        if side < 0.0 {
            (x0, x1) = ((cx - r - 2.0) as i32, edge.max(cx + r + 2.0) as i32);
        }
        let tall = r + neck + 2.0;
        // It leaves in the island's colour and arrives in its own.
        let own = morph::smoothstep(0.5, 1.0, out);
        let fill: [f32; 4] = std::array::from_fn(|c| {
            let to = if c == 3 { 255.0 } else { self.discs[0][2 - c] as f32 };
            self.bg[c] as f32 * (1.0 - own) + to * own
        });
        for y in ((cy - tall) as i32).max(0)..((cy + tall) as i32).min(self.h) {
            for x in x0.max(0)..x1.min(self.w) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let body = design::sdf(px - self.x as f32, py - self.y as f32, self.pw as f32, self.ph as f32, self.radius);
                if body < -1.0 {
                    continue;
                }
                let disc = (px - cx).hypot(py - cy) - r;
                let k = (neck - (body - disc).abs()).max(0.0) / neck;
                let d = body.min(disc) - k * k * neck * 0.25;
                let cover = (0.5 - d).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let i = ((y * self.w + x) * 4) as usize;
                    for c in 0..4 {
                        dst[i + c] = (fill[c] * cover + dst[i + c] as f32 * (1.0 - cover)) as u8;
                    }
                }
            }
        }
        draw_nav_chevron(dst, self.w as u32, self.h as u32, cx, cy, side,
                         morph::smoothstep(0.6, 1.0, out), sf, self.discs[2]);
    }

    /// The hairline that settled panels carry, on the moving outline.
    fn outline(&self, dst: &mut [u8], sf: f32) {
        if self.corners != styles::Corners::Round || self.frame.is_some() || self.image_bg != bgra(design::bg()) {
            let Some((width, rgb)) = self.frame else { return };
            for row in 0..self.ph {
                if row + self.y < 0 || row + self.y >= self.h { continue; }
                let line = &mut dst[((row + self.y) * self.w * 4) as usize..][..(self.w * 4) as usize];
                let edge = row.min(self.ph - 1 - row) as f32 + 0.5;
                styles::frame_row(line, self.x, self.x + self.pw, edge, self.corners, self.radius, sf, width, rgb);
            }
            return;
        }
        let p = design::palette();
        let rgb = if p.is_obsidian { [34; 3] } else { p.border };
        let peak = 0.9 * if p.is_obsidian { 1.0 } else { p.border_alpha };
        let band = (1.2 * sf).ceil() as i32 + 1;
        let side = self.radius.ceil() as i32 + band;
        for row in 0..self.ph {
            let Some((x0, x1, _)) = self.span(row + self.y) else { continue };
            let edge_row = row < band || row >= self.ph - band;
            let (a, b) = if edge_row || x1 - x0 <= 2 * side { (x1, x1) } else { (x0 + side, x1 - side) };
            for x in (x0..a).chain(b..x1) {
                let ly = row as f32 + 0.5;
                let d = design::sdf(x as f32 + 0.5 - self.x as f32, ly, self.pw as f32, self.ph as f32, self.radius) / sf;
                if d < -1.2 {
                    continue;
                }
                let i = ((row + self.y) * self.w + x) as usize * 4;
                design::edge_pass_tinted(dst, i, d, ly / sf, self.ph as f32 / sf, 1.0, rgb, peak);
            }
        }
    }
}

fn fill(line: &mut [u8], color: [u8; 4]) {
    for px in line.chunks_exact_mut(4) {
        px.copy_from_slice(&color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rapid_retargets_cannot_freeze_the_first_image() {
        let mut image = MenuImage {
            state: Some(IslandState::Music),
            scale: 1.5,
            ..Default::default()
        };
        let t = Instant::now();
        assert!(image.reuse(IslandState::Launcher, 1.5, Some(0.05), t));
        assert!(image.reuse(
            IslandState::ControlCenter,
            1.5,
            Some(0.1),
            t + Duration::from_millis(16)
        ));
        assert!(!image.reuse(
            IslandState::Calendar,
            1.5,
            Some(0.0),
            t + Duration::from_millis(32)
        ));
    }

    #[test]
    fn refresh_when_settled_or_moving_between_displays() {
        let mut image = MenuImage {
            state: Some(IslandState::Themes),
            scale: 1.5,
            ..Default::default()
        };
        let t = Instant::now();
        assert!(image.reuse(IslandState::Themes, 1.5, Some(0.9), t));
        assert!(!image.reuse(IslandState::Themes, 1.5, None, t));
        assert!(!image.reuse(IslandState::Themes, 2.0, Some(0.0), t));
        assert!(!image.reuse(IslandState::Wallpaper, 1.5, Some(0.5), t));
    }

    fn canvas_with(rects: &[(i32, i32, i32, i32)], w: i32, h: i32) -> Vec<u8> {
        let mut px = [0, 0, 0, 255].repeat((w * h) as usize);
        for &(x0, y0, x1, y1) in rects {
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    px[i..i + 3].fill(200);
                }
            }
        }
        px
    }

    #[test]
    fn elements_are_found_along_the_gaps_and_cover_all_ink() {
        // Two tiles side by side, a two-line label, and a stray rim pixel.
        let rects = [(20, 20, 60, 40), (80, 20, 120, 40), (20, 60, 90, 66), (20, 69, 70, 74), (0, 50, 1, 51)];
        let px = canvas_with(&rects, 140, 100);
        let cells = find_cells(&px, 140, 100, 10.0, 1.0, [0, 0, 0, 255]);
        assert_eq!(cells, vec![
            Cell { x0: 20, y0: 20, x1: 60, y1: 40 },
            Cell { x0: 80, y0: 20, x1: 120, y1: 40 },
            Cell { x0: 20, y0: 60, x1: 90, y1: 74 },
        ]);
    }

    #[test]
    fn every_element_is_at_rest_when_the_tail_ends() {
        for (opening, shell) in [(true, 300.0), (false, 165.0)] {
            let lead = if opening { OPEN_LEAD_MS } else { SWITCH_OUT_MS + 16.0 };
            let end = shell + content_tail(shell, 1.0, opening).as_millis() as f32 - lead;
            for dir in [-1, 0, 1] {
                if opening != (dir == 0) {
                    continue;
                }
                for (cx, cy) in [(0.0, 0.0), (1.0, 1.0), (0.0, 1.0), (1.0, 0.0), (0.5, 0.5)] {
                    let p = arriving(dir, cx, cy, end, 2.0);
                    assert!(p.dx.abs() < 0.01 && p.dy.abs() < 0.01 && p.alpha == 1.0);
                    assert_eq!(arriving(dir, cx, cy, 0.0, 2.0).alpha, 0.0);
                }
            }
        }
    }

    #[test]
    fn travel_takes_the_short_way_round_the_cycle() {
        assert_eq!(travel(IslandState::Music, IslandState::Launcher), 1);
        assert_eq!(travel(IslandState::Launcher, IslandState::Music), -1);
        assert_eq!(travel(IslandState::Music, IslandState::Clipboard), -1);
        assert_eq!(travel(IslandState::Clipboard, IslandState::Music), 1);
        assert_eq!(travel(IslandState::Collapsed, IslandState::Music), 0);
        assert_eq!(travel(IslandState::Music, IslandState::Collapsed), 0);
    }

    /// Film strips of real transitions, for looking at.
    #[test]
    fn choreography_visual_dump() {
        let Some(dir) = std::env::var_os("DYN_FILM_DIR") else { return };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let font = crate::ui_font();
        let icons = load_icon_font();
        let lock = crate::lockscreen::LockscreenData::video_defaults(1002);
        let sf = 2.0f32;
        let (w, h) = (STAGE_W * 2, 1000);
        // Every 60 Hz frame, for cutting a video.
        let clip = std::env::var_os("DYN_CLIP").is_some();
        use IslandState::*;
        for (name, from, to) in [
            ("open-cc", Collapsed, ControlCenter), ("close-cc", ControlCenter, Collapsed),
            ("open-music", Collapsed, Music), ("open-calendar", Collapsed, Calendar),
            ("open-launcher", Collapsed, Launcher), ("close-launcher", Launcher, Collapsed),
            ("next-calendar-wallpaper", Calendar, Wallpaper), ("prev-calendar-cc", Calendar, ControlCenter),
            ("open-power", Collapsed, Power), ("next-themes-power", Themes, Power),
            ("next-launcher-cc", Launcher, ControlCenter),
        ] {
            let geom = |s: IslandState| { let (w, h) = s.size(); morph::Geometry::new(w as f32, h as f32, s.radius()) };
            let t0 = Instant::now();
            let mut img = MenuImage::default();
            if MENU_CYCLE.contains(&from) {
                let still = Scene { from, to: from, frame: None, now: t0, time_scale: 1.0 };
                img.prepare(&still, sf, font, icons.as_ref(), &lock);
            }
            let switching = MENU_CYCLE.contains(&from) && MENU_CYCLE.contains(&to);
            let (ms, z, o) = if switching { (165.0, 0.62, 46.7) } else if to == Collapsed { (230.0, 0.72, 38.0) } else { (300.0, 0.55, 32.0) };
            let tail = if to == Collapsed { Duration::ZERO } else { content_tail(ms, 1.0, !switching) };
            let m = morph::Morph::new_at(geom(from), geom(to), Duration::from_millis(ms as u64),
                morph::Easing::Spring { zeta: z, omega: o }, t0).with_tail(tail);
            for n in 0..if clip { 45 } else { 20u64 } {
                let now = t0 + Duration::from_millis(n * if clip { 16 } else { 32 });
                let f = m.frame_at(now);
                if f.done && to == Collapsed { break; }
                let scene = Scene { from, to, frame: Some(&f), now, time_scale: 1.0 };
                let mut dst = vec![0u8; (w * h * 4) as usize];
                img.prepare(&scene, sf, font, icons.as_ref(), &lock);
                let t = Instant::now();
                img.paint(&mut dst, w, h, &scene, font, None);
                eprintln!("{name} {n} paint {:?}", t.elapsed());
                // Over a mid blue desktop.
                let mut out = Vec::with_capacity(dst.len() / 4 * 3);
                for p in dst.chunks_exact(4) {
                    let inv = 255 - p[3] as u32;
                    for (c, b) in [(2, 96u32), (1, 120), (0, 160)] { out.push((p[c] as u32 + b * inv / 255).min(255) as u8); }
                }
                let mut file = format!("P6\n{w} {h}\n255\n").into_bytes();
                file.extend(out);
                std::fs::write(dir.join(format!("{name}-{n:02}.ppm")), file).unwrap();
                if f.done { break; }
            }
        }
    }

    /// A few scripted seconds with the island in one style (`DYN_STYLE`), piped
    /// to ffmpeg. `DYN_REEL` is the video to write, `DYN_REEL_IN` a directory
    /// with `N.rgb` (stage-sized wallpapers) and `N.rgba` (their thumbs), N
    /// being `DYN_REEL_WALL` and the one after. Prints what frames cost.
    #[test]
    fn showreel() {
        use std::io::Write;
        use IslandState::*;
        let first: usize = std::env::var("DYN_REEL_WALL").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
        let (Some(out), Some(input)) = (std::env::var_os("DYN_REEL"), std::env::var_os("DYN_REEL_IN")) else { return };
        let input = std::path::PathBuf::from(input);
        let font = crate::ui_font();
        let icons = load_icon_font();
        let lock = crate::lockscreen::LockscreenData::video_defaults(1002);
        let sf = 2.0f32;
        let (w, h) = (STAGE_W * 2, 1000u32);
        let walls: Vec<Vec<u8>> = (first..first + 2).map(|i| std::fs::read(input.join(format!("{i}.rgb"))).unwrap()).collect();
        let skins: Vec<_> = (first..first + 2).map(|i| crate::theme_engine::extract_from_rgba_thumb(
            &std::fs::read(input.join(format!("{i}.rgba"))).unwrap(), 154, 96, 0, "reel")).collect();
        crate::styles::select(&std::env::var("DYN_STYLE").unwrap_or_default());
        let mut ff = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{w}x{h}"), "-r", "60",
                   "-i", "-", "-vf", "scale=1764:750", "-c:v", "libx264", "-preset", "veryfast", "-crf", "17", "-pix_fmt", "yuv420p"])
            .arg(out).stdin(std::process::Stdio::piped()).spawn().unwrap();
        let mut pipe = ff.stdin.take().unwrap();

        let mut cc = controlcenter_panel::ControlCenterData::video_defaults();
        cc.wifi_ssid = Some("Home".into());
        (cc.night_light_on, cc.bluetooth_on, cc.notification_count) = (false, false, Some(2));
        cc.power_source_text = Some("On battery".into());
        let art = std::env::var_os("DYN_ART").and_then(|p| std::fs::read(p).ok());
        let mut song = music_panel::MusicData::playing("Joe Hisaishi", "One Summer's Day", 0.46);
        (song.position_secs, song.length_secs) = (114, 248);
        song.artwork = art;
        song.cover = std::env::var_os("DYN_COVER").and_then(|p| std::fs::read(p).ok()).map(Into::into);
        music_panel::show_sample(song);

        #[derive(Clone, Copy)]
        enum Do { Go(IslandState), Night, Level, Wall(usize), Down, Up, NightOn, Volume(f32), Lift }
        use Do::*;
        let script = [
            (0.4, Go(ControlCenter)), (1.3, Night), (1.75, Down), (1.83, NightOn), (1.91, Up), (2.4, Level), (2.8, Volume(0.35)),
            (3.6, Lift), (3.7, Wall(1)), (4.6, Go(Music)), (6.0, Go(Calendar)), (7.1, Go(Wallpaper)), (8.3, Go(Themes)), (9.5, Go(Power)), (10.5, Go(Collapsed)),
        ];
        let geom = |s: IslandState| { let (w, h) = s.size(); morph::Geometry::new(w as f32, h as f32, s.radius()) };
        let t0 = Instant::now();
        let mut img = MenuImage::default();
        let (mut from, mut state) = (Collapsed, Collapsed);
        let mut m: Option<morph::Morph> = None;
        let (mut old_wall, mut wall, mut wall_at) = (0usize, 0usize, t0);
        let (mut finger, mut goal, mut shown) = ((200.0f32, 300.0f32), (200.0f32, 300.0f32), 0.0f32);
        let mut held = false;
        design::set_palette(skins[0].clone());
        let mut next = 0;
        let mut paints = Vec::new();
        for n in 0..(11.0 * 60.0) as u64 {
            let secs = n as f32 / 60.0;
            let now = t0 + Duration::from_micros(n * 16_667);
            while next < script.len() && script[next].0 <= secs {
                match script[next].1 {
                    Go(to) => {
                        (from, state) = (state, to);
                        let (ms, z, o) = if MENU_CYCLE.contains(&from) && MENU_CYCLE.contains(&to) { (165.0, 0.62, 46.7) }
                            else if to == Collapsed { (230.0, 0.72, 38.0) } else { (300.0, 0.55, 32.0) };
                        let tail = if to == Collapsed { Duration::ZERO } else { content_tail(ms, 1.0, from == Collapsed) };
                        m = Some(morph::Morph::new_at(geom(from), geom(to), Duration::from_millis(ms as u64),
                            morph::Easing::Spring { zeta: z, omega: o }, now).with_tail(tail));
                    }
                    Night | Level => {
                        let night = matches!(script[next].1, Night);
                        goal = crate::styles::middle(|h| match h { crate::styles::Hit::Toggle(3) => night, crate::styles::Hit::Slide(s) => !night && s.which == 1, _ => false })
                            .unwrap_or(if night { (380.0, 160.0) } else { (150.0, 327.0) });
                        if shown == 0.0 { finger = (goal.0 - 60.0, goal.1 + 40.0); }
                        shown = shown.max(0.01);
                    }
                    Lift => shown = -shown.abs(),
                    Down => { motion::press(true); held = true; }
                    Up => { motion::press(false); held = false; }
                    NightOn => cc.night_light_on = true,
                    Volume(v) => cc.sound_level = Some(v),
                    Wall(i) => { (old_wall, wall, wall_at) = (wall, i, now); design::set_palette(skins[i].clone()); }
                }
                next += 1;
            }
            shown = if shown > 0.0 { (shown + 0.12).min(1.0) } else if shown < 0.0 { (shown + 0.12).min(0.0) } else { 0.0 };
            finger = (finger.0 + (goal.0 - finger.0) * 0.14, finger.1 + (goal.1 - finger.1) * 0.14);
            motion::pointer((shown > 0.0).then_some(finger));
            controlcenter_panel::show_sample(cc.clone());
            let frame = m.as_ref().map(|m| m.frame_at(now));
            if frame.as_ref().is_some_and(|f| f.done) { m = None; from = state; }
            let scene = Scene { from, to: state, frame: frame.as_ref().filter(|f| !f.done), now, time_scale: 1.0 };
            let mut dst = vec![0u8; (w * h * 4) as usize];
            let t = Instant::now();
            if MENU_CYCLE.contains(&state) || scene.frame.is_some() {
                img.prepare(&scene, sf, font, icons.as_ref(), &lock);
                img.paint(&mut dst, w, h, &scene, font, None);
            } else {
                let (pw, ph) = Collapsed.size();
                let (pw, ph) = ((pw as f32 * sf) as i32, (ph as f32 * sf) as i32);
                let shell = Shell::new(w as i32, h as i32, (w as i32 - pw) / 2, (STAGE_PAD_TOP * sf) as i32, pw, ph, ph as f32 * 0.5, &scene, sf);
                shell.fill(&mut dst);
                draw_text_centred_in(&mut dst, w, h, shell.x, shell.y, pw as u32, ph as u32, clock_font().unwrap_or(font),
                    &hhmm(), lock_timer::text_px(pill_h()) * sf, 1.0);
            }
            paints.push(t.elapsed());
            draw_text_centred_in(&mut dst, w, h, 0, h as i32 - 90, w, 50, font, crate::styles::current_name(), 40.0, 1.0);
            if shown != 0.0 {
                let (ox, oy) = panel_origin(state);
                let r = if held { 17.0 } else { 21.0 };
                design::disc_alpha(&mut dst, w, h, (ox + finger.0) * sf, (oy + finger.1) * sf, r, [255; 3], 0.55 * shown.abs());
            }
            let fade = (now.duration_since(wall_at).as_secs_f32() / 0.52).min(1.0);
            let mix = (morph::smoothstep(0.0, 1.0, fade) * 256.0) as u32;
            let mut rgb = vec![0u8; (w * h * 3) as usize];
            for (i, (px, o)) in dst.chunks_exact(4).zip(rgb.chunks_exact_mut(3)).enumerate() {
                let inv = 255 - px[3] as u32;
                for c in 0..3 {
                    let back = (walls[old_wall][i * 3 + c] as u32 * (256 - mix) + walls[wall][i * 3 + c] as u32 * mix) >> 8;
                    o[c] = (px[2 - c] as u32 + back * inv / 255).min(255) as u8;
                }
            }
            pipe.write_all(&rgb).unwrap();
        }
        drop(pipe);
        assert!(ff.wait().unwrap().success());
        paints.sort();
        eprintln!("reel {}: median {:?}, 95% {:?}, worst {:?}", crate::styles::current_id(), paints[paints.len() / 2], paints[paints.len() * 95 / 100], paints[paints.len() - 1]);
    }
}
