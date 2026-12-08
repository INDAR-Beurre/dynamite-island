# dynamite-island — design overhaul report

## Before (first capture, 2026-12-08)
Capsule 67x25, flat #000 fill, one bold face, no rim, no depth, no motion identity.
1-2-3-4 workspace discs permanently on screen; tray icons floating outside the pill.
Judge Judy 3.1/10, DeepSeek critic 3.8/10 over 30 categories.

## After (deployed 75bf286, 324 tests green)
| | before | after |
|---|---|---|
| capsule top lip (luma over a 92-luma wallpaper) | none | 181-186 |
| capsule bottom lip | none | 106-109 (clears the backdrop) |
| AA-band dark notch at arc corners | 53-58 | 81-90 = wallpaper |
| pill interior | 16 -> 0 grey wash | 0,0,0 exactly |
| collapse transition | 0 intermediate frames (hard cut) | 3 interpolated frames |
| expand transition | ~2 poses | 6-9 poses, clock pinned to the header row |
| type scale | literals per panel | design::T_* in calendar, music, power, wallpaper, workspace numbers, control centre |
| workspace discs / tray | always on | hidden until the pointer is over the capsule |
| slab tray icons | white rounded square | lettered placeholder disc |

## Council scores by round (independent critics, screenshot-verified)
- R1 A 5.5 / B 5.5 / C 2.5
- R2 A 5.0 / B 6.5 / C 4.0
- R3 A 6.0 / B 7.0 / C 5.5
- R4 A 8.0 / B timeout / C 6.0
- R5 A 8.0 / B 7.5 / C 5.5

## Root causes found (not cosmetics)
1. Morph double-island: both endpoint scratch buffers were sampled without the geometry translation, so every frame composited two islands offset by (17,30).
2. `to_menu` was inverted, so the migrating clock anchored and faded on the wrong leg.
3. Content was clipped by the capsule as it shrank; the outgoing panel is now composited at its own settled origin, scaled and faded in place.
4. The back-pressure cap was 250 ms, longer than the 150 ms collapse: a close that began inside the window waited out the whole animation and drew the settled pill. Cap is now 34 ms (two ticks).
5. Workspace discs were stuck on because WS_POP defaulted to 1.0 AND pointer_over latched true anywhere in the 1176x636 stage rather than the 67x25 capsule.

## Still open
- Collapse is smoother but coarse (3 poses; expand gets 6-9).
- Clock handoff: last morph frame 44 px vs settled 50 px (font size still scaled by `s` in the CC landing path).
- Capsule clip ramp is 1 px, not the 3 px the render code claims.
- Calendar month header (11.5 px) is smaller than its date cells (13.5 px); fixing it re-calibrates the chevron band, which has to be re-measured on screen.
- Lockscreen: no date line, ~1.1:1 secondary contrast.
- Notification card occupies 115 px of the control centre for one line of text.
- Wallpaper filmstrip inner chevrons overlap the first and last thumbnail.

## Verdict
Not yet 9/10. Capsule chrome 8.0; panels 7.5; motion 5.5-6.5 until the collapse reaches the expand's frame density and the clock handoff is pixel-exact.
