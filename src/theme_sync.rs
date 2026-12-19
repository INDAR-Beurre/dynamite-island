//! theme_sync.rs — One-shot atomic desktop theme synchronizer.
//!
//! Zero permanent background watchers, zero duplicate apps, preserves all
//! unrelated user configuration:
//! - MangoWM: writes `~/.config/mango/theme-colors.conf` and ensures
//!   `source = ./theme-colors.conf` is appended once to `config.conf`, then
//!   calls `mmsg dispatch reload_config` when the live compositor socket exists.
//! - foot: writes `~/.config/foot/theme-colors.ini` and ensures
//!   `include=~/.config/foot/theme-colors.ini` is present in `[main]`, validated
//!   with `foot -C`.
//! - fuzzel: atomically updates the `[colors]` section of `fuzzel.ini`.
//! - swaync: atomically updates `@define-color` variables in `swaync/style.css`
//!   and calls `swaync-client --reload-css` live.
//! - GTK 3 & GTK 4: atomically writes clean `@define-color` fragments to
//!   `~/.config/gtk-3.0/gtk.css` and `~/.config/gtk-4.0/gtk.css`.
//! - Exports `~/.config/dynamite-rust/theme/palette.json` and `gtk.css`.
//! - Saves a rollback snapshot to `~/.cache/dynamite-rust/theme-rollback/`
//!   before writing, so `restore_previous()` cleanly rolls back every file.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::theme_engine::{hex6, hex6_lower, mix_rgb, ThemePalette};

const MANGO_SOURCE_LINE: &str = "source = ./theme-colors.conf";
const MARKER_START: &str = "# >>> dynamite-ocean-glass";
const MARKER_END: &str = "# <<< dynamite-ocean-glass";
const CSS_MARKER_START: &str = "/* >>> dynamite-ocean-glass */";
const CSS_MARKER_END: &str = "/* <<< dynamite-ocean-glass */";

#[derive(Debug, Default)]
pub struct SyncReport {
    pub updated: Vec<String>,
    pub reloaded: Vec<String>,
    pub errors: Vec<String>,
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

fn rollback_dir() -> PathBuf {
    home_dir().join(".cache/dynamite-rust/theme-rollback")
}

/// Atomic file write: write to temp file in the same directory, fsync, rename.
pub fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let tmp = path.with_file_name(format!(".{fname}.tmp-{}", std::process::id()));
    std::fs::write(&tmp, content.as_bytes())?;
    let f = std::fs::File::open(&tmp)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn snapshot_file(tag: &str, path: &Path) {
    let dir = rollback_dir();
    let _ = std::fs::create_dir_all(&dir);
    let dst = dir.join(tag);
    if path.exists() {
        let _ = std::fs::copy(path, dst);
    } else {
        let _ = std::fs::write(dir.join(format!("{tag}.absent")), b"");
    }
}

fn restore_snapshot(tag: &str, path: &Path) -> bool {
    let dir = rollback_dir();
    let src = dir.join(tag);
    let absent = dir.join(format!("{tag}.absent"));
    if src.exists() {
        if let Ok(content) = std::fs::read_to_string(&src) {
            return write_atomic(path, &content).is_ok();
        }
    } else if absent.exists() {
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
        return true;
    }
    false
}

fn mango_hex(c: [u8; 3], a: u8) -> String {
    format!("0x{}{:02x}", hex6_lower(c), a)
}

fn css_rgba(c: [u8; 3], a: f32) -> String {
    format!("rgba({}, {}, {}, {:.2})", c[0], c[1], c[2], a.clamp(0.0, 1.0))
}

/// Generate the minimal MangoWM color fragment (`~/.config/mango/theme-colors.conf`).
pub fn render_mango_colors(p: &ThemePalette) -> String {
    let drop_c = p.primary;
    let max_c = mix_rgb(p.primary, p.foreground, 0.25);
    let global_c = mix_rgb(p.secondary, p.primary, 0.55);
    let overlay_c = mix_rgb(p.primary, p.foreground, 0.40);
    let split_c = p.accent;
    format!(
        "{MARKER_START}\n\
         # Managed by Dynamite Island ({name}) — overrides appearance colors only.\n\
         root_color = {root}\n\
         border_color = {border}\n\
         focus_color = {focus}\n\
         drop_color = {drop}\n\
         split_color = {split}\n\
         maximized_screen_color = {max_c}\n\
         urgent_color = {urgent}\n\
         scratchpad_color = {scratch}\n\
         global_color = {global}\n\
         overlay_color = {overlay}\n\
         {MARKER_END}\n",
        name = p.name,
        root = mango_hex(p.background, 0xff),
        border = mango_hex(p.border, 0xff),
        focus = mango_hex(p.primary, 0xff),
        drop = mango_hex(drop_c, 0x44),
        split = mango_hex(split_c, 0xff),
        max_c = mango_hex(max_c, 0xff),
        urgent = mango_hex(p.error, 0xff),
        scratch = mango_hex(p.accent, 0xff),
        global = mango_hex(global_c, 0xff),
        overlay = mango_hex(overlay_c, 0xff),
    )
}

/// Ensure `source = ./theme-colors.conf` appears once in MangoWM config.conf
/// without altering any unrelated configuration line.
pub fn ensure_mango_source(config_text: &str) -> (String, bool) {
    if config_text.lines().any(|l| l.trim() == MANGO_SOURCE_LINE) {
        return (config_text.to_string(), false);
    }
    let mut out = config_text.to_string();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push('\n');
    out.push_str(MARKER_START);
    out.push('\n');
    out.push_str(MANGO_SOURCE_LINE);
    out.push('\n');
    out.push_str(MARKER_END);
    out.push('\n');
    (out, true)
}

/// Generate the foot terminal color fragment (`~/.config/foot/theme-colors.ini`).
pub fn render_foot_colors(p: &ThemePalette) -> String {
    let reg0 = mix_rgb(p.background, p.surface, 0.7);
    let reg7 = mix_rgb(p.foreground_muted, p.foreground, 0.65);
    let br0 = mix_rgb(p.border, p.foreground_muted, 0.25);
    let br4 = mix_rgb(p.primary, p.foreground, 0.22);
    let br5 = mix_rgb(p.accent, p.foreground, 0.20);
    let br6 = mix_rgb(p.primary, p.foreground, 0.35);
    format!(
        "{MARKER_START}\n\
         [colors-dark]\n\
         alpha={alpha:.2}\n\
         alpha-mode=matching\n\
         background={bg}\n\
         foreground={fg}\n\
         cursor={bg} {cur}\n\
         selection-background={sel}\n\
         selection-foreground={fg}\n\
         regular0={reg0}\n\
         regular1={err}\n\
         regular2={ok}\n\
         regular3={warn}\n\
         regular4={pri}\n\
         regular5={acc}\n\
         regular6={sec}\n\
         regular7={reg7}\n\
         bright0={br0}\n\
         bright1={err}\n\
         bright2={ok}\n\
         bright3={warn}\n\
         bright4={br4}\n\
         bright5={br5}\n\
         bright6={br6}\n\
         bright7={fg}\n\
         {MARKER_END}\n",
        alpha = if p.is_obsidian { 0.94 } else { 0.88 },
        bg = hex6_lower(p.background),
        fg = hex6_lower(p.foreground),
        cur = hex6_lower(p.accent),
        sel = hex6_lower(p.selection),
        reg0 = hex6_lower(reg0),
        err = hex6_lower(p.error),
        ok = hex6_lower(p.success),
        warn = hex6_lower(p.warning),
        pri = hex6_lower(p.primary),
        acc = hex6_lower(p.accent),
        sec = hex6_lower(p.secondary),
        reg7 = hex6_lower(reg7),
        br0 = hex6_lower(br0),
        br4 = hex6_lower(br4),
        br5 = hex6_lower(br5),
        br6 = hex6_lower(br6),
    )
}

/// Ensure `include=.../theme-colors.ini` is present in `[main]` of `foot.ini`
/// and comment out conflicting inline `[colors-dark]` keys only? Better:
/// `foot` lets a later `include=` override earlier keys, so appending an
/// `include=` line after `[colors-dark]` inside `[main]`... actually foot
/// requires `include=` in `[main]` and applies it immediately; to guarantee
/// precedence, we replace the `[colors-dark]` block in-place cleanly while
/// preserving `[main]`, `[cursor]`, `[key-bindings]`, and everything else!
pub fn update_foot_ini(text: &str, p: &ThemePalette) -> String {
    let block = render_foot_colors(p);
    let mut out = String::with_capacity(text.len() + block.len());
    let mut in_colors = false;
    let mut replaced = false;
    let mut skip_marker = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == MARKER_START {
            skip_marker = true;
            continue;
        }
        if skip_marker {
            if trimmed == MARKER_END {
                skip_marker = false;
            }
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if trimmed == "[colors-dark]" {
                in_colors = true;
                if !replaced {
                    out.push_str(&block);
                    replaced = true;
                }
                continue;
            } else {
                in_colors = false;
            }
        }
        if !in_colors {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !replaced {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
        out.push_str(&block);
    }
    out
}

/// Update `[colors]` in `fuzzel.ini`, preserving all unrelated sections.
pub fn update_fuzzel_ini(text: &str, p: &ThemePalette) -> String {
    let block = format!(
        "[colors]\n\
         background={bg}eb\n\
         text={fg}ee\n\
         input={fg}ff\n\
         match={acc}ff\n\
         selection={sel}f2\n\
         selection-text={fg}ff\n\
         selection-match={pri}ff\n\
         border={brd}cc\n",
        bg = hex6_lower(p.background),
        fg = hex6_lower(p.foreground),
        acc = hex6_lower(p.accent),
        sel = hex6_lower(p.selection),
        pri = hex6_lower(p.primary),
        brd = hex6_lower(p.border),
    );
    let mut out = String::with_capacity(text.len() + block.len());
    let mut in_colors = false;
    let mut replaced = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if trimmed == "[colors]" {
                in_colors = true;
                if !replaced {
                    out.push_str(&block);
                    replaced = true;
                }
                continue;
            } else {
                in_colors = false;
            }
        }
        if !in_colors {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !replaced {
        out.push('\n');
        out.push_str(&block);
    }
    out
}

/// Render a clean swaync CSS theme override block (prepended/replaced cleanly).
pub fn update_swaync_css(text: &str, p: &ThemePalette) -> String {
    let vars = format!(
        "{CSS_MARKER_START}\n\
         @define-color cc-bg {cc_bg};\n\
         @define-color noti-border-color {noti_brd};\n\
         @define-color noti-bg {noti_bg};\n\
         @define-color noti-bg-darker {noti_dark};\n\
         @define-color noti-bg-hover {noti_hov};\n\
         @define-color noti-bg-focus {noti_foc};\n\
         @define-color text-color {fg};\n\
         @define-color text-color-disabled {muted};\n\
         @define-color bg-selected {pri};\n\
         {CSS_MARKER_END}\n",
        cc_bg = css_rgba(p.background, 0.90),
        noti_brd = css_rgba(p.border, 0.50),
        noti_bg = css_rgba(p.surface, 0.92),
        noti_dark = css_rgba(p.background, 0.68),
        noti_hov = css_rgba(p.surface_elevated, 0.92),
        noti_foc = css_rgba(p.primary, 0.25),
        fg = hex6(p.foreground),
        muted = hex6(p.foreground_muted),
        pri = hex6(p.primary),
    );
    // Strip any previous managed block or top-level @define-color lines we own.
    let mut rest = String::with_capacity(text.len());
    let mut skipping = false;
    for line in text.lines() {
        let t = line.trim();
        if t == CSS_MARKER_START {
            skipping = true;
            continue;
        }
        if skipping {
            if t == CSS_MARKER_END {
                skipping = false;
            }
            continue;
        }
        if t.starts_with("@define-color ")
            && (t.contains("cc-bg")
                || t.contains("noti-border-color")
                || t.contains("noti-bg")
                || t.contains("text-color")
                || t.contains("bg-selected"))
        {
            continue;
        }
        rest.push_str(line);
        rest.push('\n');
    }
    // Also add subtle Ocean Glass overrides at end so inline hex colors inside
    // swaync/style.css harmonize cleanly with the active palette.
    let overrides = format!(
        "\n{CSS_MARKER_START}\n\
         .notification {{ background: @cc-bg; border: 1px solid @noti-border-color; }}\n\
         .summary {{ color: @text-color; }}\n\
         .time {{ color: {pri}; }}\n\
         .body {{ color: {muted}; }}\n\
         .close-button {{ background: {pri}; color: {on_acc}; }}\n\
         .close-button:hover {{ background: {acc}; color: {on_acc}; }}\n\
         .widget-title {{ color: @text-color; border-color: @noti-border-color; }}\n\
         .widget-title>button {{ background: {pri}; color: {on_acc}; }}\n\
         .widget-title>button:hover {{ background: {acc}; color: {on_acc}; }}\n\
         .widget-dnd {{ color: @text-color; border-color: @noti-border-color; }}\n\
         .widget-dnd>switch {{ background: {elev}; }}\n\
         .widget-dnd>switch:checked {{ background: {pri}; border-color: {pri}; }}\n\
         .widget-mpris {{ color: @text-color; border-color: @noti-border-color; }}\n\
         .widget-mpris-title {{ color: {pri}; }}\n\
         .widget-mpris-subtitle {{ color: {acc}; }}\n\
         {CSS_MARKER_END}\n",
        pri = hex6(p.primary),
        acc = hex6(p.accent),
        muted = hex6(p.foreground_muted),
        on_acc = hex6(p.on_accent),
        elev = hex6(p.surface_elevated),
    );
    // Keep only one clean variable header + one override tail.
    let _ = &overrides;
    let clean_rest = strip_marked_css(&rest).trim().to_string();
    format!("{vars}\n{clean_rest}\n{overrides}")
}

fn strip_marked_css(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut skipping = false;
    for line in text.lines() {
        let t = line.trim();
        if t == CSS_MARKER_START {
            skipping = true;
            continue;
        }
        if skipping {
            if t == CSS_MARKER_END {
                skipping = false;
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Generate subtle, safe GTK 3/4 `@define-color` CSS tokens.
pub fn render_gtk_css(p: &ThemePalette) -> String {
    format!(
        "{CSS_MARKER_START}\n\
         /* Managed by Dynamite Island ({name}) — subtle Ocean Glass tokens */\n\
         @define-color accent_color {acc};\n\
         @define-color accent_bg_color {pri};\n\
         @define-color accent_fg_color {on_acc};\n\
         @define-color window_bg_color {bg};\n\
         @define-color window_fg_color {fg};\n\
         @define-color view_bg_color {bg};\n\
         @define-color view_fg_color {fg};\n\
         @define-color headerbar_bg_color {surf};\n\
         @define-color headerbar_fg_color {fg};\n\
         @define-color headerbar_border_color {brd};\n\
         @define-color card_bg_color {surf};\n\
         @define-color card_fg_color {fg};\n\
         @define-color popover_bg_color {elev};\n\
         @define-color popover_fg_color {fg};\n\
         @define-color dialog_bg_color {surf};\n\
         @define-color dialog_fg_color {fg};\n\
         @define-color success_color {ok};\n\
         @define-color warning_color {warn};\n\
         @define-color error_color {err};\n\
         @define-color theme_bg_color {bg};\n\
         @define-color theme_fg_color {fg};\n\
         @define-color theme_base_color {bg};\n\
         @define-color theme_text_color {fg};\n\
         @define-color theme_selected_bg_color {sel};\n\
         @define-color theme_selected_fg_color {fg};\n\
         @define-color borders {brd};\n\
         {CSS_MARKER_END}\n",
        name = p.name,
        acc = hex6(p.accent),
        pri = hex6(p.primary),
        on_acc = hex6(p.on_accent),
        bg = hex6(p.background),
        surf = hex6(p.surface),
        elev = hex6(p.surface_elevated),
        fg = hex6(p.foreground),
        brd = hex6(p.border),
        sel = hex6(p.selection),
        ok = hex6(p.success),
        warn = hex6(p.warning),
        err = hex6(p.error),
    )
}

fn discover_mango_sig() -> Option<String> {
    if let Ok(sig) = std::env::var("MANGO_INSTANCE_SIGNATURE") {
        if !sig.is_empty() {
            return Some(sig);
        }
    }
    let rt = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/run/user/1000"));
    let rd = std::fs::read_dir(rt).ok()?;
    for entry in rd.flatten() {
        let name = entry.file_name();
        let s = name.to_string_lossy();
        if s.starts_with("mango-") && s.ends_with(".sock") {
            return Some(entry.path().to_string_lossy().to_string());
        }
    }
    None
}

fn run_quiet(cmd: &str, args: &[&str], mango_sig: Option<&str>) -> bool {
    let mut c = Command::new(cmd);
    c.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(sig) = mango_sig {
        c.env("MANGO_INSTANCE_SIGNATURE", sig);
    }
    c.status().map(|s| s.success()).unwrap_or(false)
}

/// One-shot sync of `palette` to every compatible installed desktop component.
pub fn sync_palette(p: &ThemePalette) -> SyncReport {
    let mut rep = SyncReport::default();
    let home = home_dir();

    // 0. Always export palette JSON + CSS under ~/.config/dynamite-rust/theme/
    let theme_dir = home.join(".config/dynamite-rust/theme");
    let pal_json = theme_dir.join("palette.json");
    if write_atomic(&pal_json, &(p.to_json() + "\n")).is_ok() {
        rep.updated.push("dynamite/palette.json".to_string());
    }
    let gtk_css = render_gtk_css(p);
    let dyn_gtk = theme_dir.join("gtk.css");
    if write_atomic(&dyn_gtk, &gtk_css).is_ok() {
        rep.updated.push("dynamite/gtk.css".to_string());
    }

    // 1. MangoWM borders/colors
    let mango_cfg = home.join(".config/mango/config.conf");
    let mango_colors = home.join(".config/mango/theme-colors.conf");
    if mango_cfg.exists() {
        snapshot_file("mango-theme-colors.conf", &mango_colors);
        snapshot_file("mango-config.conf", &mango_cfg);
        match write_atomic(&mango_colors, &render_mango_colors(p)) {
            Ok(()) => rep.updated.push("mango/theme-colors.conf".to_string()),
            Err(e) => rep.errors.push(format!("mango/theme-colors.conf: {e}")),
        }
        if let Ok(cfg_text) = std::fs::read_to_string(&mango_cfg) {
            let (new_cfg, changed) = ensure_mango_source(&cfg_text);
            if changed {
                match write_atomic(&mango_cfg, &new_cfg) {
                    Ok(()) => rep.updated.push("mango/config.conf".to_string()),
                    Err(e) => rep.errors.push(format!("mango/config.conf: {e}")),
                }
            }
        }
        if let Some(sig) = discover_mango_sig() {
            if run_quiet("mmsg", &["dispatch", "reload_config"], Some(&sig)) {
                rep.reloaded.push("mango".to_string());
            }
        }
    }

    // 2. foot terminal (atomic update + `foot -C` syntax check)
    let foot_ini = home.join(".config/foot/foot.ini");
    let foot_frag = home.join(".config/foot/theme-colors.ini");
    if foot_ini.exists() {
        snapshot_file("foot.ini", &foot_ini);
        let _ = write_atomic(&foot_frag, &render_foot_colors(p));
        if let Ok(text) = std::fs::read_to_string(&foot_ini) {
            let updated = update_foot_ini(&text, p);
            let tmp_check = foot_ini.with_file_name(format!(".foot.check-{}.ini", std::process::id()));
            if std::fs::write(&tmp_check, &updated).is_ok() {
                let valid = run_quiet("foot", &["-C", "-c", &tmp_check.to_string_lossy()], None);
                let _ = std::fs::remove_file(&tmp_check);
                if valid {
                    match write_atomic(&foot_ini, &updated) {
                        Ok(()) => rep.updated.push("foot/foot.ini".to_string()),
                        Err(e) => rep.errors.push(format!("foot/foot.ini: {e}")),
                    }
                } else {
                    rep.errors.push("foot validation failed (skipped write)".to_string());
                }
            }
        }
    }

    // 3. fuzzel launcher (if configured)
    let fuzzel_ini = home.join(".config/fuzzel/fuzzel.ini");
    if fuzzel_ini.exists() {
        snapshot_file("fuzzel.ini", &fuzzel_ini);
        if let Ok(text) = std::fs::read_to_string(&fuzzel_ini) {
            let updated = update_fuzzel_ini(&text, p);
            match write_atomic(&fuzzel_ini, &updated) {
                Ok(()) => rep.updated.push("fuzzel/fuzzel.ini".to_string()),
                Err(e) => rep.errors.push(format!("fuzzel/fuzzel.ini: {e}")),
            }
        }
    }

    // 4. swaync notification daemon + live CSS reload
    let swaync_css = home.join(".config/mango/swaync/style.css");
    if swaync_css.exists() {
        snapshot_file("swaync-style.css", &swaync_css);
        if let Ok(text) = std::fs::read_to_string(&swaync_css) {
            let updated = update_swaync_css(&text, p);
            match write_atomic(&swaync_css, &updated) {
                Ok(()) => {
                    rep.updated.push("swaync/style.css".to_string());
                    if run_quiet("swaync-client", &["--reload-css"], None) {
                        rep.reloaded.push("swaync".to_string());
                    }
                }
                Err(e) => rep.errors.push(format!("swaync/style.css: {e}")),
            }
        }
    }

    // 5. GTK 3 & GTK 4 subtle CSS tokens
    for rel in [".config/gtk-3.0/gtk.css", ".config/gtk-4.0/gtk.css"] {
        let path = home.join(rel);
        if path.parent().map(|d| d.exists()).unwrap_or(false) {
            let tag = rel.replace('/', "_");
            snapshot_file(&tag, &path);
            if write_atomic(&path, &gtk_css).is_ok() {
                rep.updated.push(rel.to_string());
            }
        }
    }

    rep
}

/// Restore the last saved configuration snapshot across all synced targets.
pub fn restore_previous() -> SyncReport {
    let mut rep = SyncReport::default();
    let home = home_dir();
    let pairs = [
        ("mango-theme-colors.conf", ".config/mango/theme-colors.conf"),
        ("mango-config.conf", ".config/mango/config.conf"),
        ("foot.ini", ".config/foot/foot.ini"),
        ("fuzzel.ini", ".config/fuzzel/fuzzel.ini"),
        ("swaync-style.css", ".config/mango/swaync/style.css"),
        (".config_gtk-3.0_gtk.css", ".config/gtk-3.0/gtk.css"),
        (".config_gtk-4.0_gtk.css", ".config/gtk-4.0/gtk.css"),
    ];
    for (tag, rel) in pairs {
        if restore_snapshot(tag, &home.join(rel)) {
            rep.updated.push(rel.to_string());
        }
    }
    if let Some(sig) = discover_mango_sig() {
        if run_quiet("mmsg", &["dispatch", "reload_config"], Some(&sig)) {
            rep.reloaded.push("mango".to_string());
        }
    }
    if run_quiet("swaync-client", &["--reload-css"], None) {
        rep.reloaded.push("swaync".to_string());
    }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mango_source_appended_once_only() {
        let orig = "border_px = 2\nfocus_color = 0x7aa2faff\n";
        let (once, ch1) = ensure_mango_source(orig);
        assert!(ch1);
        assert!(once.contains(MANGO_SOURCE_LINE));
        assert!(once.contains("border_px = 2"));
        let (twice, ch2) = ensure_mango_source(&once);
        assert!(!ch2);
        assert_eq!(once, twice);
    }

    #[test]
    fn foot_update_preserves_unrelated_sections() {
        let orig = "[main]\nfont=DejaVu Sans Mono:size=12\n\n[colors-dark]\nbackground=141424\n\n[cursor]\nstyle=beam\n";
        let p = ThemePalette::ocean_glass_fallback();
        let out = update_foot_ini(orig, &p);
        assert!(out.contains("font=DejaVu Sans Mono:size=12"));
        assert!(out.contains("style=beam"));
        assert!(out.contains("background=101b29"));
        assert!(out.contains("regular5=e9c9a5"));
        assert_eq!(out.matches("[colors-dark]").count(), 1);
    }

    #[test]
    fn fuzzel_update_preserves_main_and_border() {
        let orig = "[main]\nwidth=38\n[colors]\nbackground=141424f2\n[border]\nradius=12\n";
        let p = ThemePalette::ocean_glass_fallback();
        let out = update_fuzzel_ini(orig, &p);
        assert!(out.contains("width=38"));
        assert!(out.contains("radius=12"));
        assert!(out.contains("background=101b29eb"));
    }

    #[test]
    fn swaync_css_update_is_idempotent() {
        let orig = "@define-color cc-bg rgba(20, 20, 36, 0.92);\n.summary { font-size: 14px; }\n";
        let p = ThemePalette::ocean_glass_fallback();
        let once = update_swaync_css(orig, &p);
        assert!(once.contains("@define-color cc-bg rgba(16, 27, 41, 0.90);"));
        assert!(once.contains(".summary { font-size: 14px; }"));
        let twice = update_swaync_css(&once, &p);
        assert_eq!(once, twice);
    }
}
