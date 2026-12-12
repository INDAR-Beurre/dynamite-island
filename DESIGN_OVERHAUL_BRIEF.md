# Dynamite Island — Obsidian Precision Glass Design Overhaul

All panels share the exact visual language implemented in `src/design.rs` (`use crate::design as ui;`).

## Shared Surface & Chrome Contract
- `design::material()` runs automatically after every panel's draw function, adding the outer obsidian depth lift, subtle top sheen, and crisp 1.2 px top-lit pearl glass rim.
- Panels that fill their own capsule (`controlcenter_panel.rs`, `launcher_panel.rs`) MUST replace any dead `#000000` fill with `ui::obsidian_capsule(canvas, w, h, radius)` so every panel shares the exact same deep obsidian-slate body.
- Available tokens in `src/design.rs`:
  - Ink: `ui::INK`, `ui::INK2`, `ui::INK3`, `ui::INK4`, `ui::ON_ACCENT`
  - Surfaces: `ui::CANVAS_TOP`, `ui::CANVAS_BOT`, `ui::SURF0`, `ui::SURF1`, `ui::SURF1_TOP`, `ui::SURF1_BOT`, `ui::SURF2`, `ui::SURF2_TOP`, `ui::SURF2_BOT`
  - Accent: `ui::ACCENT`, `ui::ACCENT_TOP`, `ui::ACCENT_BOT`, `ui::ACCENT_WASH`, `ui::ACCENT_WASH_TOP`, `ui::ACCENT_WASH_BOT`, `ui::ACCENT_RIM`
  - Semantic: `ui::GREEN`, `ui::AMBER`, `ui::RED`
  - Primitives: `ui::obsidian_capsule`, `ui::glass_card`, `ui::card`, `ui::accent_card`, `ui::recessed_well`, `ui::accent_pill_grad`, `ui::slider_bar`, `ui::glow_radial`, `ui::keycap`, `ui::badge_r`, `ui::stroke_rr`, `ui::fill_rr`, `ui::fill_rr_alpha`, `ui::fill_rr_grad`, `ui::rule`, `ui::disc`, `ui::disc_alpha`, `ui::ring`, `ui::chip`, `ui::icon`, `ui::text*`, `ui::ellipsize`

## Panel-Specific Specifications

### Control Center (`src/controlcenter_panel.rs`)
- Keep all public APIs, live data, `cc_layout()` hit rects, slider drag math, toggle commands, and Bluetooth/Sound submenus 100% working.
- Header: `Control Center` (`ui::INK`) + charging/wattage sub-label (`ui::INK3`) on left; clock (`data.time_hhmm` when non-empty) + sculpted glass battery pill badge (icon + `%` + semantic green/amber/red fill indicator) on right.
- 2×2 Toggle Tiles (`Wi-Fi`, `Focus`, `Bluetooth` + chevron, `Night light`):
  - Active: `ui::accent_card` + subtle `ui::glow_radial` behind circular `ui::accent_pill_grad` icon disc with `ui::ON_ACCENT` glyph, `ui::INK` title, `ui::ACCENT` / `ui::INK2` status.
  - Inactive: `ui::glass_card(SURF1_TOP, SURF1_BOT, INK, 0.13)`, recessed dark circular icon well with subtle ring + `ui::INK2` glyph, `ui::INK` label, `ui::INK3` status.
  - Bluetooth submenu chevron sits inside a sleek circular glass mini-button.
- Sliders (`Brightness`, `Volume`): `ui::slider_bar` aligned cleanly with `layout.display_track` & `layout.sound_track`, crisp icon + label above left, tabular `%` readout above right, refined glass circular chevron button for Sound output submenu.
- Notification Card: elevated `ui::glass_card` with circular bell badge (sapphire-tinted when unread > 0), bold unread headline + muted subtitle + subtle right chevron.
- Power Mode Segmented Control (`Saver` / `Balanced` / `Performance`): `ui::recessed_well` housing with elevated active segment (`ui::accent_pill_grad` or `ui::accent_card` with luminous top rim + crisp text) and clean inactive labels.
- Bluetooth & Sound Submenus: update to match Obsidian Precision Glass (back pill button, elevated glass device rows, active sapphire highlight).

### Music (`src/music_panel.rs` — 612×150)
- Keep all public APIs, MPRIS data, transport button hit centres, and seek bar hit-testing intact.
- Idle state ("Nothing playing"): Two-zone obsidian glass layout — left editorial clock block (large crisp time + weekday + date in `ui::INK3`) separated by a subtle vertical divider from a sleek right `ui::glass_card` media well with a sculpted circular music emblem (`ui::glow_radial` sapphire aura + glass disc + music icon), bold `Nothing playing`, clean muted subtitle, and subtle ghosted transport indicator so idle looks intentional and refined.
- Active playback: Sample dominant color from album art to cast a soft `ui::glow_radial` ambient color wash behind the rounded album artwork well; frame artwork with crisp 1 px specular `ui::stroke_rr`; bold ellipsized track title (`ui::INK`), artist/album (`ui::INK2`/`ui::INK3`), tactile circular glass prev/next buttons + luminous primary circular play/pause button, and thick rounded `ui::slider_bar`-style progress bar with tabular elapsed/total timestamps.

### Calendar (`src/calendar_panel.rs` — 342×262)
- Keep all public APIs, chevron hit coordinates, and month navigation intact.
- Header: bold `Month` (`ui::INK`) + muted `Year` (`ui::INK3`) centered between sleek circular glass `<` / `>` buttons (`ui::glass_card` circles at existing chevron hit coordinates).
- Weekday row (`Mo..Su`, subtle distinction on `Sa Su`) separated from the 6-row grid by a subtle `ui::rule`.
- Clean contrast hierarchy: current-month weekdays `ui::INK`, weekends `ui::INK2`, adjacent-month days `ui::INK4`.
- Today badge: soft ambient sapphire `ui::glow_radial` behind a luminous gradient circle (`ui::accent_pill_grad`) with crisp bold `ui::ON_ACCENT` numeral.

### Power / Session (`src/power_panel.rs` — 316×118)
- Keep all public APIs, 5 button hit rects, hover states, and power commands intact.
- Header: `Session` (`ui::INK`) on left + sleek glass uptime pill badge (`ui::badge_r`, e.g. `Up 3h 19m`) on right.
- 5 sculpted Obsidian Glass action tiles (`Sleep`, `Log out`, `Lock`, `Restart`, `Power off`): crisp circular icon wells, razor-sharp top-lit hairlines via `ui::glass_card` (or `ui::accent_card` for focused/Lock), semantic icon accents (`Lock` sapphire, `Power off` `ui::RED`, `Restart` `ui::AMBER`, `Sleep` cool periwinkle, `Log out` `ui::INK2`), crisp centered labels.

### Launcher (`src/launcher_panel.rs` — 504×366)
- Keep all public APIs, search/typing, keyboard nav, row hit-testing, and app launching intact.
- Replace dead pitch-black background with `ui::obsidian_capsule`.
- Recessed search bar: `ui::recessed_well(..., focused: true)` with sapphire focus hairline, crisp magnifier icon, clean query + luminous sapphire cursor or placeholder `Search applications…`.
- Section header: `Applications` (`ui::INK3`) on left + count pill (`ui::badge_r`, e.g. `1–6 of 42`) on right.
- Rows: selected row uses `ui::accent_card` + 3 px vertical sapphire accent pill on left + crisp 24×24 icon + bold `ui::INK` title + right-aligned sculpted `↵` `ui::keycap`; unselected rows clean with `ui::INK2` title; subtle scrollbar pill.
- Footer: subtle `ui::rule`, ellipsized description on left (`ui::INK3`), sculpted `ui::keycap` hints (`Enter` Open · `Esc` Close) on right.

### Clipboard (`src/clipboard_panel.rs`)
- Keep all public APIs, cliphist backend, search, image thumbnails, keyboard nav, and click hit-testing intact.
- Unified Raycast/Linear visual family matching Launcher:
  - Header: `Clipboard` (`ui::INK`) on left + sculpted pill badge (`ui::badge_r`) on right (`63 items` or subtle live syncing indicator instead of plain `Updating...`).
  - Recessed search bar: `ui::recessed_well(..., focused: true)` matching Launcher.
  - Section header: `Recent copies` / `Search results` (`ui::INK3`) + range readout (`1–6 of 63`).
  - History rows: selected row uses `ui::accent_card` + 3 px vertical sapphire left bar + rounded type-icon well / framed 32×32 thumbnail + bright `ui::INK` preview + `ui::INK2`/`ui::ACCENT` metadata + sculpted `↵` `ui::keycap`; unselected rows use whisper-subtle `ui::glass_card` (`SURF1_TOP`/`SURF1_BOT`, rim 0.09) with clean breathing room and `ui::INK3` metadata; clean empty/no-results state.

### Wallpaper (`src/wallpaper_panel.rs` — 1008×270)
- Keep all public APIs, thumbnail loading, filtering, hit-testing, and apply commands intact.
- Header: `Wallpapers` (`ui::INK`) + sleek count pill (`81 images`) on left; recessed search bar (`ui::recessed_well`) on right.
- Filmstrip: zero overlapping chevrons! Flanking cards have rounded corners + subtle 1 px glass border (`ui::stroke_rr`, `ui::INK` 0.14) + ellipsized filenames (`ui::INK3`). Center selected card gets soft ambient sapphire `ui::glow_radial` aura + crisp 2 px luminous sapphire focus ring (`ui::stroke_rr`, `ui::ACCENT_RIM` 0.92) + bold `ui::INK` filename.
- Bottom bar (below subtle `ui::rule`): selected filename (`ui::INK`) + theme chip (`ui::ACCENT_WASH` + `ui::ACCENT`) + subtle apply hint on left; counter (`74 / 81`) + sculpted obsidian glass `< Previous` / `Next >` pill buttons (`ui::glass_card`) at existing hit rects on right.

### Themes (`src/themes_panel.rs` — 600×366)
- Keep all public APIs, theme discovery, filtering, preview rendering, hit-testing, and theme apply logic intact.
- Header: `Themes` (`ui::INK`) on left + sleek count pill (`ui::badge_r`, `24 themes`) on right.
- Recessed search bar: `ui::recessed_well(..., focused: true)` matching Launcher/Clipboard.
- Showcase Active/Selected Theme Hero Card: `ui::accent_card` with subtle sapphire radial glow behind the framed preview; left side has crisp `SELECTED` sapphire micro-pill, bold editorial theme name (`ui::INK`), 6 sculpted palette dots (each with crisp dark outer ring so light swatches pop), and wallpaper count pill; right side has cleanly rounded wallpaper preview with crisp 1 px specular `ui::stroke_rr` frame (no stray teal dots or muddy fade).
- List rows: clean breathing room, subtle glass selection/hover highlight, theme name + right-aligned sculpted 6-dot palette swatches with dark outlines.
- Footer: subtle `ui::rule`, sculpted `ui::keycap` hints (`↑↓` Browse · `Enter` Apply) on left, crisp counter (`23 / 24`) on right.
