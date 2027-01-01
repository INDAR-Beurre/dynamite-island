//! theme_engine.rs — Native pure-Rust wallpaper color engine (OKLab / OKLCH).
//!
//! Zero external crates, zero persistent daemons, zero double full-res decodes:
//! - Prefers existing pre-rendered RGBA library thumbnails (`154x96`), or
//!   downsamples straight to `<=128x128` via `wallpaper_blur::decode_wallpaper_rgb`.
//! - Runs deterministic weighted k-means (k=8, 10 iterations) in OKLab space.
//! - Extracts dominant navy/dark base, secondary hue, and preserves visually
//!   important warm highlights (clouds, sun, amber lamps) without muddy or
//!   neon-saturated output.
//! - Enforces WCAG 2.1 contrast ratios on foreground and muted text.
//! - Caches results in a bounded in-memory ring (64) and bounded disk cache
//!   (`~/.cache/dynamite-rust/palettes.json`, 128 entries, atomic write).

use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub const THUMB_MAX_DIM: usize = 128;
const MEM_CACHE_CAP: usize = 64;
const DISK_CACHE_CAP: usize = 128;
const KMEANS_K: usize = 8;
const KMEANS_ITERS: usize = 10;

/// Origin of the active palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeSource {
    /// Derived automatically from the current wallpaper via OKLab extraction.
    AutoWallpaper,
    /// Built from one of the user's manual themes in `themes.json`.
    Manual,
    /// Classic matte solid-black Obsidian look.
    Obsidian,
}

impl ThemeSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AutoWallpaper => "auto",
            Self::Manual => "manual",
            Self::Obsidian => "obsidian",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "auto" => Self::AutoWallpaper,
            "obsidian" => Self::Obsidian,
            _ => Self::Manual,
        }
    }
}

/// All 16 semantic tokens driving Dynamite Island + system-wide theme sync.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemePalette {
    pub name: String,
    pub source: ThemeSource,
    pub background: [u8; 3],
    pub surface: [u8; 3],
    pub surface_elevated: [u8; 3],
    pub surface_translucent: [u8; 3],
    pub pill_alpha: f32,
    pub panel_alpha: f32,
    pub primary: [u8; 3],
    pub secondary: [u8; 3],
    pub accent: [u8; 3],
    pub foreground: [u8; 3],
    pub foreground_muted: [u8; 3],
    pub border: [u8; 3],
    pub border_alpha: f32,
    pub border_active: [u8; 3],
    pub success: [u8; 3],
    pub warning: [u8; 3],
    pub error: [u8; 3],
    pub selection: [u8; 3],
    pub shadow: [u8; 3],
    pub on_accent: [u8; 3],
    /// The colour the wallpaper is remembered by, and the one that answers it.
    /// Everything that is on, selected or large is drawn in these two.
    pub lead: [u8; 3],
    pub second: [u8; 3],
    pub is_obsidian: bool,
    pub hash: u64,
}

impl ThemePalette {
    /// Official Ocean Glass fallback palette (inspired by the ocean wallpaper).
    pub fn ocean_glass_fallback() -> Self {
        Self {
            name: "ocean-glass".to_string(),
            source: ThemeSource::AutoWallpaper,
            background: [0x10, 0x1B, 0x29],          // #101B29
            surface: [0x19, 0x2D, 0x40],             // #192D40
            surface_elevated: [0x24, 0x3C, 0x50],    // #243C50
            surface_translucent: [0x10, 0x1B, 0x29], // #101B29 @ 86-90%
            pill_alpha: 1.0,
            panel_alpha: 1.0,
            primary: [0x83, 0xAD, 0xC2],             // #83ADC2
            secondary: [0x56, 0x7F, 0x96],           // #567F96
            accent: [0xE9, 0xC9, 0xA5],              // #E9C9A5
            foreground: [0xE8, 0xEE, 0xF2],          // #E8EEF2
            foreground_muted: [0x91, 0xA7, 0xB6],    // #91A7B6
            border: [0x38, 0x54, 0x6A],              // #38546A
            border_alpha: 0.24,
            border_active: [0x83, 0xAD, 0xC2],       // #83ADC2
            success: [0x94, 0xBF, 0xA4],             // #94BFA4
            warning: [0xE6, 0xBC, 0x83],             // #E6BC83
            error: [0xD9, 0x8F, 0x91],               // #D98F91
            selection: [0x24, 0x3C, 0x50],           // #243C50
            shadow: [0x06, 0x0B, 0x12],              // #060B12
            on_accent: [0x10, 0x1B, 0x29],           // dark navy on warm peach
            lead: [0x6F, 0xC3, 0xEE],
            second: [0xFF, 0xC0, 0x85],
            is_obsidian: false,
            hash: 0,
        }
    }

    /// Classic solid-black Obsidian palette (preserves exact legacy aesthetic).
    pub fn obsidian_black() -> Self {
        Self {
            name: "obsidian".to_string(),
            source: ThemeSource::Obsidian,
            background: [0, 0, 0],
            surface: [18, 18, 18],
            surface_elevated: [28, 28, 28],
            surface_translucent: [0, 0, 0],
            pill_alpha: 1.0,
            panel_alpha: 1.0,
            primary: [245, 245, 245],
            secondary: [153, 153, 153],
            accent: [255, 255, 255],
            foreground: [245, 245, 245],
            foreground_muted: [153, 153, 153],
            border: [34, 34, 34],
            border_alpha: 0.90,
            border_active: [88, 88, 88],
            success: [235, 235, 235],
            warning: [205, 205, 205],
            error: [205, 205, 205],
            selection: [26, 26, 26],
            shadow: [0, 0, 0],
            on_accent: [0, 0, 0],
            lead: [245, 245, 245],
            second: [170, 170, 170],
            is_obsidian: true,
            hash: 0,
        }
    }

    /// 6 representative swatch dots for the Themes panel preview.
    pub fn swatch_dots(&self) -> [(u8, u8, u8); 6] {
        [
            rgb_t(self.background),
            rgb_t(self.surface_elevated),
            rgb_t(self.secondary),
            rgb_t(self.primary),
            rgb_t(self.accent),
            rgb_t(self.foreground),
        ]
    }

    /// Apply a user accent override while keeping text contrast legible.
    pub fn with_accent_override(mut self, rgb: [u8; 3]) -> Self {
        self.accent = rgb;
        self.lead = rgb;
        self.border_active = mix_rgb(self.border, rgb, 0.72);
        self.on_accent = best_on_color(rgb, self.background, [248, 250, 252]);
        self
    }

    /// This palette, `t` of the way to `to`.
    pub fn towards(&self, to: &Self, t: f32) -> Self {
        let mut p = to.clone();
        let from = [self.background, self.surface, self.surface_elevated, self.surface_translucent, self.primary,
                    self.secondary, self.accent, self.foreground, self.foreground_muted, self.border,
                    self.border_active, self.success, self.warning, self.error, self.selection, self.shadow,
                    self.on_accent, self.lead, self.second];
        let slots = [&mut p.background, &mut p.surface, &mut p.surface_elevated, &mut p.surface_translucent, &mut p.primary,
                     &mut p.secondary, &mut p.accent, &mut p.foreground, &mut p.foreground_muted, &mut p.border,
                     &mut p.border_active, &mut p.success, &mut p.warning, &mut p.error, &mut p.selection, &mut p.shadow,
                     &mut p.on_accent, &mut p.lead, &mut p.second];
        for (slot, from) in slots.into_iter().zip(from) {
            *slot = mix_rgb(from, *slot, t);
        }
        p
    }

    /// Secondary ink sitting halfway between foreground and muted foreground.
    pub fn ink2(&self) -> [u8; 3] {
        if self.is_obsidian {
            [195, 195, 195]
        } else {
            mix_rgb(self.foreground_muted, self.foreground, 0.56)
        }
    }

    /// Quaternary quiet ink for hints and adjacent calendar days.
    pub fn ink4(&self) -> [u8; 3] {
        if self.is_obsidian {
            [92, 92, 92]
        } else {
            mix_rgb(self.surface_elevated, self.foreground_muted, 0.48)
        }
    }

    /// Subtle surface well slightly deeper than `surface`.
    pub fn well(&self) -> [u8; 3] {
        if self.is_obsidian {
            [16, 16, 16]
        } else {
            mix_rgb(self.background, self.surface, 0.45)
        }
    }

    /// Format a compact JSON representation for disk cache & external export.
    pub fn to_json(&self) -> String {
        format!(
            concat!(
                "{{\"name\":\"{}\",\"source\":\"{}\",\"hash\":\"{:016x}\",",
                "\"background\":\"{}\",\"surface\":\"{}\",\"surface_elevated\":\"{}\",",
                "\"surface_translucent\":\"{}\",\"primary\":\"{}\",\"secondary\":\"{}\",",
                "\"accent\":\"{}\",\"foreground\":\"{}\",\"foreground_muted\":\"{}\",",
                "\"border\":\"{}\",\"border_active\":\"{}\",\"success\":\"{}\",",
                "\"warning\":\"{}\",\"error\":\"{}\",\"selection\":\"{}\",\"shadow\":\"{}\",",
                "\"lead\":\"{}\",\"second\":\"{}\"}}"
            ),
            escape_json(&self.name),
            self.source.as_str(),
            self.hash,
            hex6(self.background),
            hex6(self.surface),
            hex6(self.surface_elevated),
            hex6(self.surface_translucent),
            hex6(self.primary),
            hex6(self.secondary),
            hex6(self.accent),
            hex6(self.foreground),
            hex6(self.foreground_muted),
            hex6(self.border),
            hex6(self.border_active),
            hex6(self.success),
            hex6(self.warning),
            hex6(self.error),
            hex6(self.selection),
            hex6(self.shadow),
            hex6(self.lead),
            hex6(self.second),
        )
    }

    fn from_json_line(line: &str) -> Option<Self> {
        let get = |key: &str| -> Option<String> {
            let needle = format!("\"{key}\":\"");
            let start = line.find(&needle)? + needle.len();
            let rest = &line[start..];
            let end = rest.find('"')?;
            Some(rest[..end].to_string())
        };
        let get_c = |key: &str| -> Option<[u8; 3]> { parse_hex(&get(key)?) };
        let name = get("name")?;
        let source = ThemeSource::from_str(&get("source")?);
        let hash = u64::from_str_radix(&get("hash")?, 16).ok()?;
        let bg = get_c("background")?;
        let surface = get_c("surface")?;
        let surface_elevated = get_c("surface_elevated")?;
        let surface_translucent = get_c("surface_translucent").unwrap_or(bg);
        let primary = get_c("primary")?;
        let secondary = get_c("secondary")?;
        let accent = get_c("accent")?;
        let foreground = get_c("foreground")?;
        let foreground_muted = get_c("foreground_muted")?;
        let border = get_c("border")?;
        let border_active = get_c("border_active").unwrap_or(primary);
        let success = get_c("success").unwrap_or([0x94, 0xBF, 0xA4]);
        let warning = get_c("warning").unwrap_or([0xE6, 0xBC, 0x83]);
        let error = get_c("error").unwrap_or([0xD9, 0x8F, 0x91]);
        let selection = get_c("selection").unwrap_or(surface_elevated);
        let shadow = get_c("shadow").unwrap_or([0x06, 0x0B, 0x12]);
        let is_obsidian = source == ThemeSource::Obsidian;
        let on_accent = best_on_color(accent, bg, [248, 250, 252]);
        // Entries cached before these existed are extracted again.
        let (lead, second) = (get_c("lead")?, get_c("second")?);
        Some(Self {
            lead,
            second,
            name,
            source,
            background: bg,
            surface,
            surface_elevated,
            surface_translucent,
            pill_alpha: 1.0,
            panel_alpha: 1.0,
            primary,
            secondary,
            accent,
            foreground,
            foreground_muted,
            border,
            border_alpha: if is_obsidian { 0.90 } else { 0.42 },
            border_active,
            success,
            warning,
            error,
            selection,
            shadow,
            on_accent,
            is_obsidian,
            hash,
        })
    }
}

#[inline]
fn rgb_t(c: [u8; 3]) -> (u8, u8, u8) {
    (c[0], c[1], c[2])
}

pub fn hex6(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

pub fn hex6_lower(c: [u8; 3]) -> String {
    format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().strip_prefix('#').unwrap_or(s.trim());
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r, g, b])
}

fn escape_json(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '"' | '\\' | '\n' | '\r' | '\t'))
        .collect()
}

pub fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round().clamp(0.0, 255.0) as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round().clamp(0.0, 255.0) as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round().clamp(0.0, 255.0) as u8,
    ]
}

// ---------------------------------------------------------------------------
// OKLab / OKLCH (Björn Ottosson) — pure f32, zero deps
// ---------------------------------------------------------------------------

#[inline]
fn srgb_to_linear(u: f32) -> f32 {
    if u <= 0.04045 {
        u / 12.92
    } else {
        ((u + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_to_srgb(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    if u <= 0.003_130_8 {
        12.92 * u
    } else {
        1.055 * u.powf(1.0 / 2.4) - 0.055
    }
}

pub fn rgb_to_oklab(rgb: [u8; 3]) -> [f32; 3] {
    let r = srgb_to_linear(rgb[0] as f32 / 255.0);
    let g = srgb_to_linear(rgb[1] as f32 / 255.0);
    let b = srgb_to_linear(rgb[2] as f32 / 255.0);

    let l = 0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
    let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;

    let l_ = l.cbrt();
    let m_ = m.cbrt();
    let s_ = s.cbrt();

    [
        0.210_454_26 * l_ + 0.793_617_8 * m_ - 0.004_072_047 * s_,
        1.977_998_5 * l_ - 2.428_592_2 * m_ + 0.450_593_7 * s_,
        0.025_904_037 * l_ + 0.782_771_77 * m_ - 0.808_675_77 * s_,
    ]
}

pub fn oklab_to_rgb(lab: [f32; 3]) -> [u8; 3] {
    let l_ = lab[0] + 0.396_337_78 * lab[1] + 0.215_803_76 * lab[2];
    let m_ = lab[0] - 0.105_561_346 * lab[1] - 0.063_854_17 * lab[2];
    let s_ = lab[0] - 0.089_484_18 * lab[1] - 1.291_485_5 * lab[2];

    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;

    let r = 4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s;
    let g = -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s;
    let b = -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s;

    [
        (linear_to_srgb(r) * 255.0).round().clamp(0.0, 255.0) as u8,
        (linear_to_srgb(g) * 255.0).round().clamp(0.0, 255.0) as u8,
        (linear_to_srgb(b) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Convert RGB to OKLCH `(L in 0..1, C >= 0, H in radians -PI..PI)`.
pub fn rgb_to_oklch(rgb: [u8; 3]) -> [f32; 3] {
    let [l, a, b] = rgb_to_oklab(rgb);
    let c = (a * a + b * b).sqrt();
    let h = b.atan2(a);
    [l, c, h]
}

/// Convert OKLCH `(L, C, H radians)` to sRGB with soft gamut-chroma bisection.
pub fn oklch_to_rgb(l: f32, c: f32, h: f32) -> [u8; 3] {
    let l = l.clamp(0.0, 1.0);
    let (sh, ch) = h.sin_cos();
    let try_lin = |cc: f32| -> ([f32; 3], bool) {
        let a = cc * ch;
        let b = cc * sh;
        let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
        let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
        let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
        let ll = l_ * l_ * l_;
        let mm = m_ * m_ * m_;
        let ss = s_ * s_ * s_;
        let r = 4.076_741_7 * ll - 3.307_711_6 * mm + 0.230_969_94 * ss;
        let g = -1.268_438 * ll + 2.609_757_4 * mm - 0.341_319_38 * ss;
        let bl = -0.004_196_086_3 * ll - 0.703_418_6 * mm + 1.707_614_7 * ss;
        let ok = (0.0..=1.0).contains(&r) && (0.0..=1.0).contains(&g) && (0.0..=1.0).contains(&bl);
        ([r, g, bl], ok)
    };
    let c = c.max(0.0);
    let (lin, ok) = try_lin(c);
    let final_lin = if ok {
        lin
    } else {
        let mut lo = 0.0f32;
        let mut hi = c;
        for _ in 0..8 {
            let mid = 0.5 * (lo + hi);
            if try_lin(mid).1 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        try_lin(lo).0
    };
    [
        (linear_to_srgb(final_lin[0]) * 255.0).round().clamp(0.0, 255.0) as u8,
        (linear_to_srgb(final_lin[1]) * 255.0).round().clamp(0.0, 255.0) as u8,
        (linear_to_srgb(final_lin[2]) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

// ---------------------------------------------------------------------------
// WCAG 2.1 Contrast
// ---------------------------------------------------------------------------

pub fn relative_luminance(rgb: [u8; 3]) -> f32 {
    let r = srgb_to_linear(rgb[0] as f32 / 255.0);
    let g = srgb_to_linear(rgb[1] as f32 / 255.0);
    let b = srgb_to_linear(rgb[2] as f32 / 255.0);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub fn contrast_ratio(a: [u8; 3], b: [u8; 3]) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Adjust `fg` lightness in OKLCH until it reaches `min_ratio` against `bg`.
pub fn ensure_contrast(fg: [u8; 3], bg: [u8; 3], min_ratio: f32) -> [u8; 3] {
    if contrast_ratio(fg, bg) >= min_ratio {
        return fg;
    }
    let [mut l, c, h] = rgb_to_oklch(fg);
    let bg_l = relative_luminance(bg);
    let lighten = bg_l < 0.45;
    for _ in 0..24 {
        if lighten {
            l = (l + 0.03).min(0.985);
        } else {
            l = (l - 0.03).max(0.08);
        }
        let cand = oklch_to_rgb(l, c, h);
        if contrast_ratio(cand, bg) >= min_ratio {
            return cand;
        }
    }
    if lighten {
        [242, 246, 249]
    } else {
        [16, 24, 34]
    }
}

fn best_on_color(bg: [u8; 3], dark: [u8; 3], light: [u8; 3]) -> [u8; 3] {
    if contrast_ratio(dark, bg) >= contrast_ratio(light, bg) {
        dark
    } else {
        light
    }
}

// ---------------------------------------------------------------------------
// Palette Extraction (weighted OKLab k-means)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Cluster {
    lab: [f32; 3],
    weight: f32,
}

fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dl = a[0] - b[0];
    let da = a[1] - b[1];
    let db = a[2] - b[2];
    dl * dl + da * da + db * db
}

fn hue_deg(h_rad: f32) -> f32 {
    let d = h_rad.to_degrees();
    if d < 0.0 { d + 360.0 } else { d }
}

/// The lightness at which a hue is at its most colourful.
fn cusp(hue: f32) -> f32 {
    const AT: [(f32, f32); 10] = [(-10.0, 0.70), (29.0, 0.68), (55.0, 0.76), (75.0, 0.82), (100.0, 0.89),
                                  (145.0, 0.82), (195.0, 0.83), (255.0, 0.73), (300.0, 0.71), (350.0, 0.70)];
    let h = hue.rem_euclid(360.0);
    for p in AT.windows(2) {
        if h <= p[1].0 {
            return p[0].1 + (p[1].1 - p[0].1) * (h - p[0].0) / (p[1].0 - p[0].0);
        }
    }
    0.70
}

/// `hue` (degrees) as strong as the screen allows, up to `chroma`.
fn vivid(hue: f32, chroma: f32) -> [u8; 3] {
    let (l, h) = (cusp(hue), hue.to_radians());
    let mut c = chroma;
    // Outside the gamut channels clip and the hue drifts: back off instead.
    while c > 0.02 {
        let rgb = oklch_to_rgb(l, c, h);
        let [_, got, gh] = rgb_to_oklch(rgb);
        if (got - c).abs() < 0.006 && (gh - h).sin().abs() < 0.035 {
            return rgb;
        }
        c -= 0.005;
    }
    oklch_to_rgb(l, c, h)
}

/// The two colours a picture is remembered by. Colourful pixels vote for
/// their hue, so a red gate wins over the grey sky around it.
fn signature(pixels: impl Iterator<Item = [f32; 3]>, neutral: [u8; 3]) -> ([u8; 3], [u8; 3]) {
    const BINS: usize = 36;
    let mut votes = [0.0f32; BINS];
    let mut chroma = [0.0f32; BINS];
    let mut n = 0.0f32;
    for lab in pixels {
        n += 1.0;
        let c = lab[1].hypot(lab[2]);
        // Near black, a hue is noise.
        let v = (c - 0.03).max(0.0) * ((lab[0] - 0.18) / 0.25).clamp(0.0, 1.0);
        if v > 0.0 {
            let b = (hue_deg(lab[2].atan2(lab[1])) / 10.0) as usize % BINS;
            votes[b] += v;
            chroma[b] += v * c;
        }
    }
    let around = |a: &[f32; BINS], b: usize| a[(b + BINS - 1) % BINS] + 2.0 * a[b] + a[(b + 1) % BINS];
    let score: [f32; BINS] = std::array::from_fn(|b| around(&votes, b));
    let best = |allow: &dyn Fn(usize) -> f32| {
        (0..BINS).max_by(|a, b| (score[*a] * allow(*a)).total_cmp(&(score[*b] * allow(*b)))).unwrap_or(0)
    };
    let strength = |b: usize| (around(&chroma, b) / score[b].max(1e-6) * 1.45).clamp(0.10, 0.20);
    let hue = |b: usize| {
        // The centre of gravity, not the middle of the bin.
        let (l, c, r) = (votes[(b + BINS - 1) % BINS], votes[b], votes[(b + 1) % BINS]);
        b as f32 * 10.0 + 5.0 + 10.0 * (r - l) / (l + 2.0 * c + r).max(1e-6)
    };
    // Skies are blue in most pictures. What glows warm in one is what you
    // remember it by.
    let first = best(&|b| if b <= 10 || b >= 31 { 1.6 } else { 1.0 });
    if score[first] / n.max(1.0) < 0.004 {
        // A picture without colour gets an island without colour.
        return (neutral, mix_rgb([0; 3], neutral, 0.66));
    }
    let apart = |b: usize| {
        let d = b.abs_diff(first) * 10;
        d.min(360 - d)
    };
    let other = best(&|b| if apart(b) < 50 { 0.0 } else { apart(b) as f32 });
    let lead = vivid(hue(first), strength(first));
    let second = if score[other] > score[first] * 0.03 && apart(other) >= 50 {
        vivid(hue(other), strength(other))
    } else {
        // One colour only: answer with a pale version of it.
        oklch_to_rgb(0.92, 0.045, hue(first).to_radians())
    };
    (lead, second)
}

/// Extract a quiet, cohesive Ocean-Glass semantic palette from an RGB8 buffer.
/// Input is internally strided down to at most ~128x128 samples; zero mutation.
pub fn extract_from_rgb(rgb: &[u8], w: usize, h: usize, hash: u64, name: &str) -> ThemePalette {
    if w == 0 || h == 0 || rgb.len() < w * h * 3 {
        return ThemePalette::ocean_glass_fallback();
    }

    let step_x = (w / THUMB_MAX_DIM).max(1);
    let step_y = (h / THUMB_MAX_DIM).max(1);
    let approx = ((w / step_x) + 1) * ((h / step_y) + 1);
    let mut samples: Vec<([f32; 3], f32)> = Vec::with_capacity(approx.min(16_384));

    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let i = (y * w + x) * 3;
            let lab = rgb_to_oklab([rgb[i], rgb[i + 1], rgb[i + 2]]);
            let c = (lab[1] * lab[1] + lab[2] * lab[2]).sqrt();
            // Slight boost for mid/high chroma so small warm highlights (clouds,
            // lamps) stay visible against giant flat skies or shadows.
            let weight = 1.0 + (c * 5.0).min(1.8);
            samples.push((lab, weight));
            x += step_x;
        }
        y += step_y;
    }
    if samples.len() < 4 {
        return ThemePalette::ocean_glass_fallback();
    }

    // Deterministic farthest-point seed initialization.
    let mut centers: [[f32; 3]; KMEANS_K] = [samples[0].0; KMEANS_K];
    let n = samples.len();
    for k in 1..KMEANS_K {
        let mut best_i = (k * n) / KMEANS_K;
        let mut best_score = -1.0f32;
        let stride = (n / 128).max(1);
        let mut idx = 0;
        while idx < n {
            let lab = samples[idx].0;
            let mut min_d = f32::MAX;
            for c in &centers[..k] {
                min_d = min_d.min(dist2(lab, *c));
            }
            let score = min_d * samples[idx].1;
            if score > best_score {
                best_score = score;
                best_i = idx;
            }
            idx += stride;
        }
        centers[k] = samples[best_i].0;
    }

    let mut sums: [[f32; 3]; KMEANS_K];
    let mut weights = [0.0f32; KMEANS_K];
    for _ in 0..KMEANS_ITERS {
        sums = [[0.0; 3]; KMEANS_K];
        weights = [0.0; KMEANS_K];
        for &(lab, wt) in &samples {
            let mut bi = 0usize;
            let mut bd = f32::MAX;
            for (ci, c) in centers.iter().enumerate() {
                let d = dist2(lab, *c);
                if d < bd {
                    bd = d;
                    bi = ci;
                }
            }
            sums[bi][0] += lab[0] * wt;
            sums[bi][1] += lab[1] * wt;
            sums[bi][2] += lab[2] * wt;
            weights[bi] += wt;
        }
        for ci in 0..KMEANS_K {
            if weights[ci] > 0.0 {
                centers[ci] = [
                    sums[ci][0] / weights[ci],
                    sums[ci][1] / weights[ci],
                    sums[ci][2] / weights[ci],
                ];
            }
        }
    }

    let mut clusters: Vec<Cluster> = (0..KMEANS_K)
        .filter(|&i| weights[i] > 0.0)
        .map(|i| Cluster { lab: centers[i], weight: weights[i] })
        .collect();
    if clusters.is_empty() {
        return ThemePalette::ocean_glass_fallback();
    }
    clusters.sort_by(|a, b| b.weight.partial_cmp(&a.weight).unwrap_or(std::cmp::Ordering::Equal));

    let total_w: f32 = clusters.iter().map(|c| c.weight).sum::<f32>().max(1.0);
    let lab_chroma = |lab: [f32; 3]| (lab[1] * lab[1] + lab[2] * lab[2]).sqrt();
    let lab_hue = |lab: [f32; 3]| lab[2].atan2(lab[1]);

    // 1. Base hue: pick the most prominent chromatic cluster (avoids grey/black).
    let base_cluster = clusters
        .iter()
        .max_by(|a, b| {
            let sa = a.weight * (0.25 + lab_chroma(a.lab).min(0.18) * 6.0);
            let sb = b.weight * (0.25 + lab_chroma(b.lab).min(0.18) * 6.0);
            sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .copied()
        .unwrap_or(clusters[0]);
    let base_c = lab_chroma(base_cluster.lab);
    let base_h = if base_c > 0.01 { lab_hue(base_cluster.lab) } else { 242.0f32.to_radians() };

    // 2. Dark deep-surface hue: prefer a darker chromatic cluster if present.
    let dark_cluster = clusters
        .iter()
        .filter(|c| c.lab[0] < 0.55)
        .max_by(|a, b| {
            let sa = a.weight * (0.4 + lab_chroma(a.lab).min(0.16) * 4.0);
            let sb = b.weight * (0.4 + lab_chroma(b.lab).min(0.16) * 4.0);
            sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .copied()
        .unwrap_or(base_cluster);
    let bg_h = if lab_chroma(dark_cluster.lab) > 0.015 {
        lab_hue(dark_cluster.lab)
    } else {
        base_h
    };
    let bg_chroma = (lab_chroma(dark_cluster.lab) * 0.24).clamp(0.006, 0.022);

    // Restrained ink-navy depth ramp (tight tonal steps, zero blue-soup).
    let background = oklch_to_rgb(0.16, bg_chroma, bg_h);
    let surface = oklch_to_rgb(0.215, (bg_chroma * 1.06).min(0.026), bg_h);
    let surface_elevated = oklch_to_rgb(0.265, (bg_chroma * 1.12).min(0.028), bg_h);
    let border = oklch_to_rgb(0.32, (bg_chroma * 1.05).min(0.026), bg_h);
    let shadow = oklch_to_rgb(0.09, bg_chroma * 0.4, bg_h);

    // 3. Primary & secondary: quiet harmonious tints of the dominant hue.
    let pri_c = (base_c * 0.78).clamp(0.040, 0.088);
    let primary = ensure_contrast(oklch_to_rgb(0.73, pri_c, base_h), background, 4.6);
    let secondary = oklch_to_rgb(0.57, (pri_c * 0.85).clamp(0.032, 0.072), base_h);

    // 4. Accent: preserve visually important warm highlights (clouds/sand/amber)
    //    if they appear with meaningful weight; otherwise pick a distinct
    //    complementary-hue luminous cluster.
    let warm_accent = clusters
        .iter()
        .filter(|c| {
            let h = hue_deg(lab_hue(c.lab));
            let ch = lab_chroma(c.lab);
            let frac = c.weight / total_w;
            (25.0..=100.0).contains(&h) && c.lab[0] >= 0.58 && ch >= 0.025 && frac >= 0.02
        })
        .max_by(|a, b| {
            let sa = a.lab[0] * (0.4 + lab_chroma(a.lab) * 5.0) * (0.5 + (a.weight / total_w).min(0.25) * 4.0);
            let sb = b.lab[0] * (0.4 + lab_chroma(b.lab) * 5.0) * (0.5 + (b.weight / total_w).min(0.25) * 4.0);
            sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .copied();

    let accent_cluster = warm_accent.or_else(|| {
        clusters
            .iter()
            .filter(|c| {
                let dh = (lab_hue(c.lab) - base_h).sin().abs();
                lab_chroma(c.lab) >= 0.035 && dh > 0.35 && (c.weight / total_w) >= 0.025
            })
            .max_by(|a, b| {
                let sa = lab_chroma(a.lab) * (0.4 + a.lab[0]);
                let sb = lab_chroma(b.lab) * (0.4 + b.lab[0]);
                sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
            })
            .copied()
    });

    let accent_raw = match accent_cluster {
        Some(ac) => {
            let ac_c = lab_chroma(ac.lab).clamp(0.028, 0.062);
            oklch_to_rgb(ac.lab[0].clamp(0.80, 0.88), ac_c, lab_hue(ac.lab))
        }
        None => oklch_to_rgb(0.84, 0.036, 72.0f32.to_radians()),
    };
    let accent = ensure_contrast(accent_raw, background, 6.0);

    // 5. Foreground & muted foreground (slightly tinted toward base hue, high contrast).
    let fg_raw = oklch_to_rgb(0.945, 0.008, bg_h);
    let foreground = ensure_contrast(fg_raw, surface_elevated, 7.0);
    let muted_raw = oklch_to_rgb(0.71, 0.026, bg_h);
    let foreground_muted = ensure_contrast(muted_raw, surface, 4.5);

    // 6. Harmonized semantic status colors (quiet, never neon).
    let success = ensure_contrast(oklch_to_rgb(0.76, 0.068, 152.0f32.to_radians()), surface, 4.5);
    let warning = ensure_contrast(oklch_to_rgb(0.80, 0.088, 78.0f32.to_radians()), surface, 4.5);
    let error = ensure_contrast(oklch_to_rgb(0.71, 0.092, 22.0f32.to_radians()), surface, 4.5);

    let border_active = mix_rgb(border, primary, 0.85);
    let on_accent = best_on_color(accent, background, [248, 250, 252]);
    let (lead, second) = signature(samples.iter().map(|(lab, _)| *lab), foreground);

    ThemePalette {
        name: name.to_string(),
        source: ThemeSource::AutoWallpaper,
        background,
        surface,
        surface_elevated,
        surface_translucent: background,
        pill_alpha: 1.0,
        panel_alpha: 1.0,
        primary,
        secondary,
        accent,
        foreground,
        foreground_muted,
        border,
        border_alpha: 0.24,
        border_active,
        success,
        warning,
        error,
        selection: surface_elevated,
        shadow,
        on_accent,
        lead,
        second,
        is_obsidian: false,
        hash,
    }
}

/// Extract from a straight-alpha RGBA thumbnail buffer (e.g. `thumbs/<stem>-154.rgba`),
/// reusing existing pre-rendered thumbs so we never decode a full-res 4K image twice.
pub fn extract_from_rgba_thumb(rgba: &[u8], w: usize, h: usize, hash: u64, name: &str) -> ThemePalette {
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return ThemePalette::ocean_glass_fallback();
    }
    let mut rgb = Vec::with_capacity(w * h * 3);
    for px in rgba.chunks_exact(4).take(w * h) {
        if px[3] >= 200 {
            rgb.push(px[0]);
            rgb.push(px[1]);
            rgb.push(px[2]);
        } else {
            // Skip rounded transparent corners by mirroring dark edge neutrality
            rgb.push(16);
            rgb.push(27);
            rgb.push(41);
        }
    }
    // Filter corners accurately by passing only opaque pixels when possible.
    let mut opaque_rgb = Vec::with_capacity(w * h * 3);
    for px in rgba.chunks_exact(4).take(w * h) {
        if px[3] >= 220 {
            opaque_rgb.push(px[0]);
            opaque_rgb.push(px[1]);
            opaque_rgb.push(px[2]);
        }
    }
    let count = opaque_rgb.len() / 3;
    if count >= 64 {
        extract_from_rgb(&opaque_rgb, count, 1, hash, name)
    } else {
        extract_from_rgb(&rgb, w, h, hash, name)
    }
}

/// Build a cohesive, readable semantic palette from a manual `themes.json` 6-dot definition.
pub fn from_theme_dots(name: &str, dots: &[(u8, u8, u8); 6]) -> ThemePalette {
    let to_arr = |t: (u8, u8, u8)| [t.0, t.1, t.2];
    let c0 = to_arr(dots[0]);
    let c2 = to_arr(dots[2]);
    let c3 = to_arr(dots[3]);
    let c4 = to_arr(dots[4]);
    let c5 = to_arr(dots[5]);

    let [_l0, ch0, h0] = rgb_to_oklch(c0);
    let [_l3, _ch3, h3] = rgb_to_oklch(c3);
    let bg_h = if ch0 > 0.015 { h0 } else { h3 };
    let bg_c = (ch0 * 0.24).clamp(0.006, 0.022);

    let background = oklch_to_rgb(0.16, bg_c, bg_h);
    let surface = oklch_to_rgb(0.215, (bg_c * 1.06).min(0.026), bg_h);
    let surface_elevated = oklch_to_rgb(0.265, (bg_c * 1.12).min(0.028), bg_h);
    let border = oklch_to_rgb(0.32, (bg_c * 1.05).min(0.026), bg_h);
    let shadow = oklch_to_rgb(0.09, bg_c * 0.4, bg_h);

    let [_, pc, ph] = rgb_to_oklch(c3);
    let primary = ensure_contrast(oklch_to_rgb(0.73, pc.clamp(0.042, 0.11), ph), background, 4.5);
    let [_, sc, sh] = rgb_to_oklch(c2);
    let secondary = oklch_to_rgb(0.57, sc.clamp(0.032, 0.088), sh);
    let [al, ac, ah] = rgb_to_oklch(c4);
    let accent = ensure_contrast(oklch_to_rgb(al.clamp(0.76, 0.87), ac.clamp(0.048, 0.11), ah), background, 5.5);

    let foreground = ensure_contrast(mix_rgb(c5, [242, 246, 249], 0.55), surface_elevated, 7.0);
    let foreground_muted = ensure_contrast(oklch_to_rgb(0.70, 0.024, bg_h), surface, 4.5);
    let success = ensure_contrast(oklch_to_rgb(0.76, 0.068, 152.0f32.to_radians()), surface, 4.5);
    let warning = ensure_contrast(oklch_to_rgb(0.80, 0.088, 78.0f32.to_radians()), surface, 4.5);
    let error = ensure_contrast(oklch_to_rgb(0.71, 0.092, 22.0f32.to_radians()), surface, 4.5);

    let border_active = mix_rgb(border, primary, 0.85);
    let on_accent = best_on_color(accent, background, [248, 250, 252]);
    let (lead, second) = signature(dots.iter().map(|d| rgb_to_oklab(to_arr(*d))), foreground);

    ThemePalette {
        name: name.to_string(),
        source: ThemeSource::Manual,
        background,
        surface,
        surface_elevated,
        surface_translucent: background,
        pill_alpha: 1.0,
        panel_alpha: 1.0,
        primary,
        secondary,
        accent,
        foreground,
        foreground_muted,
        border,
        border_alpha: 0.24,
        border_active,
        success,
        warning,
        error,
        selection: surface_elevated,
        shadow,
        on_accent,
        lead,
        second,
        is_obsidian: false,
        hash: 0,
    }
}

// ---------------------------------------------------------------------------
// Stable fast hash + bounded memory & disk cache
// ---------------------------------------------------------------------------

/// Stable FNV-1a 64-bit hash over `(len, mtime_secs, head 4KB, tail 4KB)`.
/// Avoids reading an entire 4K wallpaper into RAM just to hit the palette cache.
pub fn fast_file_hash(path: &Path) -> Option<u64> {
    let mut f = std::fs::File::open(path).ok()?;
    let meta = f.metadata().ok()?;
    let len = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= b as u64;
            *h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    mix(&mut h, &len.to_le_bytes());
    mix(&mut h, &mtime.to_le_bytes());

    let mut buf = [0u8; 4096];
    let n = f.read(&mut buf).ok()?;
    mix(&mut h, &buf[..n]);
    if len > 4096 {
        let _ = f.seek(SeekFrom::End(-(4096.min(len as i64))));
        let n = f.read(&mut buf).ok()?;
        mix(&mut h, &buf[..n]);
    }
    Some(h)
}

fn cache_file_path() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join(".cache/dynamite-rust/palettes.json")
}

struct PaletteCache {
    entries: VecDeque<(u64, ThemePalette)>,
    loaded_disk: bool,
}

static CACHE: OnceLock<Mutex<PaletteCache>> = OnceLock::new();

fn cache() -> &'static Mutex<PaletteCache> {
    CACHE.get_or_init(|| {
        Mutex::new(PaletteCache {
            entries: VecDeque::new(),
            loaded_disk: false,
        })
    })
}

fn ensure_disk_loaded(c: &mut PaletteCache) {
    if c.loaded_disk {
        return;
    }
    c.loaded_disk = true;
    let Ok(text) = std::fs::read_to_string(cache_file_path()) else {
        return;
    };
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with('{') {
            continue;
        }
        if let Some(p) = ThemePalette::from_json_line(line) {
            if c.entries.len() >= DISK_CACHE_CAP {
                c.entries.pop_front();
            }
            c.entries.push_back((p.hash, p));
        }
    }
}

fn cache_get(hash: u64) -> Option<ThemePalette> {
    let mut c = cache().lock().unwrap_or_else(|e| e.into_inner());
    ensure_disk_loaded(&mut c);
    if let Some(pos) = c.entries.iter().position(|(h, _)| *h == hash) {
        let entry = c.entries.remove(pos)?;
        let out = entry.1.clone();
        c.entries.push_back(entry);
        return Some(out);
    }
    None
}

fn cache_put(hash: u64, palette: &ThemePalette) {
    let snapshot: Vec<String> = {
        let mut c = cache().lock().unwrap_or_else(|e| e.into_inner());
        ensure_disk_loaded(&mut c);
        if let Some(pos) = c.entries.iter().position(|(h, _)| *h == hash) {
            c.entries.remove(pos);
        }
        c.entries.push_back((hash, palette.clone()));
        while c.entries.len() > MEM_CACHE_CAP.max(DISK_CACHE_CAP) {
            c.entries.pop_front();
        }
        c.entries
            .iter()
            .rev()
            .take(DISK_CACHE_CAP)
            .rev()
            .map(|(_, p)| p.to_json())
            .collect()
    };
    let path = cache_file_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let body = snapshot.join("\n") + "\n";
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    if std::fs::write(&tmp, body).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Resolve the automatic wallpaper palette for `wallpaper_path`, checking
/// cache first, then an optional pre-rendered RGBA thumbnail, then decoding
/// straight to 128x128 RGB. Never panics; returns Ocean Glass fallback on error.
pub fn extract_for_wallpaper(
    wallpaper_path: &Path,
    thumb_rgba: Option<(&[u8], usize, usize)>,
    label: &str,
) -> ThemePalette {
    let Some(hash) = fast_file_hash(wallpaper_path) else {
        return ThemePalette::ocean_glass_fallback();
    };
    if let Some(mut cached) = cache_get(hash) {
        cached.name = label.to_string();
        return cached;
    }

    let palette = if let Some((rgba, tw, th)) = thumb_rgba {
        extract_from_rgba_thumb(rgba, tw, th, hash, label)
    } else if let Some(rgb) = crate::wallpaper_blur::decode_wallpaper_rgb(
        wallpaper_path,
        THUMB_MAX_DIM,
        THUMB_MAX_DIM,
    ) {
        extract_from_rgb(&rgb, THUMB_MAX_DIM, THUMB_MAX_DIM, hash, label)
    } else {
        return ThemePalette::ocean_glass_fallback();
    };

    cache_put(hash, &palette);
    palette
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_ocean_glass_matches_spec_hex() {
        let p = ThemePalette::ocean_glass_fallback();
        assert_eq!(hex6(p.background), "#101B29");
        assert_eq!(hex6(p.surface), "#192D40");
        assert_eq!(hex6(p.surface_elevated), "#243C50");
        assert_eq!(hex6(p.primary), "#83ADC2");
        assert_eq!(hex6(p.secondary), "#567F96");
        assert_eq!(hex6(p.accent), "#E9C9A5");
        assert_eq!(hex6(p.foreground), "#E8EEF2");
        assert_eq!(hex6(p.foreground_muted), "#91A7B6");
        assert_eq!(hex6(p.border), "#38546A");
        assert_eq!(hex6(p.success), "#94BFA4");
        assert_eq!(hex6(p.warning), "#E6BC83");
        assert_eq!(hex6(p.error), "#D98F91");
        assert!(contrast_ratio(p.foreground, p.background) >= 10.0);
        assert!(contrast_ratio(p.foreground, p.surface_elevated) >= 7.0);
        assert!(contrast_ratio(p.foreground_muted, p.surface) >= 4.5);
    }

    #[test]
    fn oklab_roundtrip_is_accurate() {
        for c in [
            [0x10, 0x1B, 0x29],
            [0xE9, 0xC9, 0xA5],
            [0x83, 0xAD, 0xC2],
            [255, 255, 255],
            [0, 0, 0],
            [217, 143, 145],
        ] {
            let rt = oklab_to_rgb(rgb_to_oklab(c));
            for k in 0..3 {
                assert!((rt[k] as i32 - c[k] as i32).abs() <= 1, "{c:?} -> {rt:?}");
            }
        }
    }

    #[test]
    fn extracts_ocean_with_warm_highlight_and_contrast() {
        // 64x64 synthetic ocean wallpaper: deep navy water, slate sky, peach clouds
        let (w, h) = (64, 64);
        let mut rgb = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let c = if y > 40 {
                    [20, 52, 92] // deep ocean navy
                } else if y > 16 && y < 28 && x > 14 && x < 42 {
                    [236, 200, 162] // warm peach clouds
                } else {
                    [92, 134, 162] // slate-blue sky
                };
                let i = (y * w + x) * 3;
                rgb[i] = c[0];
                rgb[i + 1] = c[1];
                rgb[i + 2] = c[2];
            }
        }
        let t0 = std::time::Instant::now();
        let p = extract_from_rgb(&rgb, w, h, 42, "test-ocean");
        let elapsed = t0.elapsed();
        assert!(elapsed.as_millis() < 200, "extract too slow: {elapsed:?}");
        assert!(contrast_ratio(p.foreground, p.background) >= 7.0);
        assert!(contrast_ratio(p.foreground, p.surface_elevated) >= 7.0);
        assert!(contrast_ratio(p.foreground_muted, p.surface) >= 4.5);
        // Warm peach highlight should be preserved (R > B on accent).
        assert!(p.accent[0] > p.accent[2], "expected warm accent, got {:?}", p.accent);
        // Background stays dark navy (B > R).
        assert!(p.background[2] > p.background[0], "expected cool navy bg, got {:?}", p.background);
    }

    #[test]
    fn bright_and_black_wallpapers_stay_readable() {
        let white = vec![248u8; 32 * 32 * 3];
        let pw = extract_from_rgb(&white, 32, 32, 1, "bright");
        assert!(contrast_ratio(pw.foreground, pw.surface_elevated) >= 7.0);
        assert!(contrast_ratio(pw.foreground_muted, pw.surface) >= 4.5);

        let black = vec![0u8; 32 * 32 * 3];
        let pb = extract_from_rgb(&black, 32, 32, 2, "black");
        assert!(contrast_ratio(pb.foreground, pb.surface_elevated) >= 7.0);
        assert!(contrast_ratio(pb.foreground_muted, pb.surface) >= 4.5);
    }

    #[test]
    fn the_lead_is_the_colour_you_remember() {
        // A grey sky with a small red gate, and the same without the gate.
        let grey = [118u8, 122, 128];
        let mut rgb: Vec<u8> = grey.repeat(64 * 64);
        for i in 0..200 {
            rgb[i * 3..i * 3 + 3].copy_from_slice(&[214, 48, 36]);
        }
        let p = extract_from_rgb(&rgb, 64, 64, 1, "gate");
        assert!(p.lead[0] > 200 && p.lead[0] > p.lead[2] + 80, "{:?}", p.lead);
        assert!(contrast_ratio(p.lead, p.background) >= 4.5);
        let p = extract_from_rgb(&grey.repeat(64 * 64), 64, 64, 1, "grey");
        assert_eq!(p.lead, p.foreground);
    }

    /// Prints the two colours for every wallpaper thumb in `DYN_THUMBS`.
    #[test]
    fn signature_dump() {
        let Some(dir) = std::env::var_os("DYN_THUMBS") else { return };
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path())
            .filter(|p| p.to_string_lossy().ends_with("-154.rgba")).collect();
        files.sort();
        for f in files {
            let p = extract_from_rgba_thumb(&std::fs::read(&f).unwrap(), 154, 96, 0, "x");
            println!("SIG {} {} {} {}", f.display(), hex6(p.background), hex6(p.lead), hex6(p.second));
        }
    }

    #[test]
    fn json_roundtrip_preserves_tokens() {
        let p = ThemePalette::ocean_glass_fallback();
        let line = p.to_json();
        let parsed = ThemePalette::from_json_line(&line).expect("parse");
        assert_eq!(parsed.background, p.background);
        assert_eq!(parsed.accent, p.accent);
        assert_eq!((parsed.lead, parsed.second), (p.lead, p.second));
        assert_eq!(parsed.primary, p.primary);
        assert_eq!(parsed.foreground, p.foreground);
        assert_eq!(parsed.border, p.border);
    }

    #[test]
    fn benchmark_live_wallpaper_extraction_if_present() {
        let path = std::path::PathBuf::from(
            std::env::var("HOME").unwrap_or_default(),
        )
        .join(".config/mango/wallpaper/wallpaper.png");
        if !path.exists() {
            return;
        }
        let t0 = std::time::Instant::now();
        let rgb = crate::wallpaper_blur::decode_wallpaper_rgb(&path, THUMB_MAX_DIM, THUMB_MAX_DIM)
            .expect("decode");
        let t_dec = t0.elapsed();
        let t1 = std::time::Instant::now();
        let p = extract_from_rgb(&rgb, THUMB_MAX_DIM, THUMB_MAX_DIM, 0, "live");
        let t_ext = t1.elapsed();
        eprintln!(
            "LIVE WALLPAPER PALETTE: decode={t_dec:?} extract={t_ext:?} bg={} surf={} elev={} pri={} sec={} acc={} fg={} muted={} border={}",
            hex6(p.background), hex6(p.surface), hex6(p.surface_elevated),
            hex6(p.primary), hex6(p.secondary), hex6(p.accent),
            hex6(p.foreground), hex6(p.foreground_muted), hex6(p.border),
        );
        assert!(contrast_ratio(p.foreground, p.surface_elevated) >= 7.0);
    }
}
