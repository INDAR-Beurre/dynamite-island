# dynamite-island — design overhaul report (2026-12-08)

## What it was
Pure-black CPU-rasterised capsule (67x25) + 9 panels, flat #000 fill, one bold face,
no material, no motion identity. Judges scored it **3.1/10** (Judge Judy) and **3.8/10**
(DeepSeek) on 30 categories.

## What changed
- **Shared design system** `src/design.rs` (new): ink/surface/accent tokens, 5-step type
  scale, `shade()` lit-edge model, `material()` post-pass applied to every panel.
- **Liquid-glass material**: two-band specular edge (54 + 12), 7-level body gradient,
  caustic band on panels >40 px, top sheen, bottom shade, 1 LSB ordered grain, chromatic
  fringe, and a diagonal specular **sweep that travels with the morph**.
- **Motion**: duration now follows distance (150–250 ms, log on area ratio) instead of a
  fixed 233 ms; content rides the shell scale so a collapsing panel shrinks into the pill
  instead of being guillotined; surface-tension radius (+3.5 px at mid-morph).
- **Crossfade fixed**: outgoing fade 0→0.55 raw, incoming 0.32→1.0 eased — the old timings
  left ~50 ms of bare capsule ("blackout"), which both judges ranked as the #1 defect.
- **Panels**: calendar rules + tracked weekday caps + today ring; music idle re-laid out
  (no dead progress rail, no page dots, two-line empty state); control-center cards +
  accent-only-on-active toggles + thumb rebuild; launcher search field + accent rail +
  ↵ hint; power discs with halo on the armed action; clipboard accent rail; workspace
  discs now slide out of the capsule on hover (`WS_POP_TRAVEL` 24 px, 26 rad/s spring).
- Tests: **321 passing** (was 317). Deploy race fixed: the supervisor respawns the old
  inode, so `pkill -f 'dynamite_autostar[t]'` must run before `cp`.

## Before / after
| | before | after |
|---|---|---|
| material | flat #000, no rim | lit rim, body gradient, sweep, grain |
| morph | fixed 233 ms, 50 ms blackout | distance-scaled, continuous content |
| collapsed | 4 static discs + pill | clean pill, discs pop on hover |
| tests | 317 | 321 |
| idle CPU / RSS | 2 % / 28 MB | 2 % / 45 MB |

## Still open (judges' remaining complaints)
- Tray icons render as a white slab + a glyph with no container.
- Music panel is still bottom-heavy; transport is off the panel centre.
- Clipboard/themes/wallpaper don't yet use the token system.
- No hover/press micro-interaction is visible in captures.
- Lockscreen lacks a date line and contrast protection over bright wallpapers.
