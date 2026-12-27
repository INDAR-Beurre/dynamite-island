//! Render the visible menu at device resolution. Keep one tightly sized image
//! across flicks instead of repainting both endpoints on full stage canvases.
use super::*;
use std::time::Instant;

pub(super) fn physical_bounds(r: (i32, i32, i32, i32), s: f32) -> (i32, i32, i32, i32) {
    (
        (r.0 as f32 * s).floor() as i32,
        (r.1 as f32 * s).floor() as i32,
        (r.2 as f32 * s).ceil() as i32,
        (r.3 as f32 * s).ceil() as i32,
    )
}

#[derive(Default)]
pub(super) struct MenuImage {
    state: Option<IslandState>,
    pixels: Vec<u8>,
    scale: f32,
    width: u32,
    height: u32,
    waiting_since: Option<Instant>,
}

impl MenuImage {
    pub fn is_populated(&self) -> bool {
        self.state.is_some()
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
        state: IslandState,
        scale: f32,
        frame: Option<&morph::MorphFrame>,
        font: &fontdue::Font,
        icons: Option<&fontdue::Font>,
        lock: &lockscreen::LockscreenData,
    ) {
        // Keep the last visible panel while the new spring is just starting.
        // If the user has already moved on by the handoff, no raster work is
        // spent on the skipped destination. Refresh live data once settled.
        let progress = frame.filter(|f| !f.done).map(|f| f.progress);
        if self.reuse(state, scale, progress, Instant::now()) {
            return;
        }
        let (pw, ph) = state.size();
        self.scale = scale;
        self.width = (pw as f32 * scale).round() as u32;
        self.height = (ph as f32 * scale).round() as u32;
        self.state = Some(state);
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
    }

    pub fn paint(
        &self,
        dst: &mut [u8],
        w: u32,
        h: u32,
        state: IslandState,
        frame: Option<&morph::MorphFrame>,
        previous_pixels: Option<(i32, i32, i32, i32)>,
    ) {
        let sf = self.scale;
        if let Some(old) = previous_pixels {
            clear_rect(dst, w, h, physical_bounds(old, sf));
        }
        let top = (STAGE_PAD_TOP * sf).round() as i32;
        let (pw, ph, radius) = if let Some(f) = frame.filter(|f| !f.done) {
            let pw = (f.width * sf).round() as i32;
            let ph = (f.height * sf).round() as i32;
            let radius = f.radius * sf;
            let left = (w as i32 - pw) / 2;
            let src_x = (w as i32 - self.width as i32) / 2;
            let p = design::palette();
            let bg = [p.background[2], p.background[1], p.background[0], 255];
            // Clip rows of the unscaled image to the animated rounded outline.
            // Keep text on an integer pixel grid even between layout sizes.
            for row in 0..ph.min(h as i32 - top) {
                let cy = row.min(ph - 1 - row) as f32 + 0.5;
                let inset = if cy >= radius {
                    0.0
                } else {
                    radius - (cy * (2.0 * radius - cy)).sqrt()
                };
                let x0 = (left + inset.ceil() as i32).max(0);
                let x1 = (left + pw - inset.ceil() as i32).min(w as i32);
                if x1 <= x0 {
                    continue;
                }
                let off = ((top + row) * w as i32) as usize * 4;
                let line = &mut dst[off..off + w as usize * 4];
                // Antialias just the two moving boundary pixels. Text and
                // icons inside the outline stay on the native pixel grid.
                let coverage = inset.ceil() - inset;
                if coverage > 0.0 && x0 > 0 && x1 < w as i32 {
                    let fringe = bg.map(|c| (c as f32 * coverage).round() as u8);
                    for x in [x0 - 1, x1] {
                        let i = x as usize * 4;
                        line[i..i + 4].copy_from_slice(&fringe);
                    }
                }
                let start = x0.max(src_x);
                let end = x1.min(src_x + self.width as i32);
                if row >= self.height as i32 || end <= start {
                    fill(&mut line[x0 as usize * 4..x1 as usize * 4], bg);
                    continue;
                }
                fill(&mut line[x0 as usize * 4..start as usize * 4], bg);
                fill(&mut line[end as usize * 4..x1 as usize * 4], bg);
                let i = (row as usize * self.width as usize + (start - src_x) as usize) * 4;
                let out = &mut line[start as usize * 4..end as usize * 4];
                out.copy_from_slice(&self.pixels[i..i + out.len()]);
                // Corners of a smaller image must never punch holes in a larger one.
                let band = (state.radius() * sf + 2.0) as usize;
                if row < band as i32 || row >= self.height as i32 - band as i32 {
                    let n = out.len() / 4;
                    for x in (0..band.min(n)).chain(n.saturating_sub(band)..n) {
                        let px = &mut out[4 * x..4 * x + 4];
                        if px[3] < 255 {
                            px.copy_from_slice(&bg);
                        }
                    }
                }
            }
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
            (self.width as i32, self.height as i32, state.radius() * sf)
        };
        if !MENU_CYCLE.contains(&state) {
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
                dst[i + 3] = (a * 255.0) as u8;
            }
        }
        let off = (NAV_DISC_GAP + NAV_DISC_R) * sf;
        let cy = top as f32 + ph as f32 * 0.5;
        let pop = frame.map_or(1.0, morph::MorphFrame::disc_scale);
        draw_nav_disc_scaled(dst, w, h, x as f32 - off, cy, -1.0, 1.0, sf * pop);
        draw_nav_disc_scaled(dst, w, h, (x + pw) as f32 + off, cy, 1.0, 1.0, sf * pop);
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
}
