# Ambient 1.0 in the corridor and cell block, November 29, 2026 (Track 5.1)

RTX 4060 8 GB, Ryzen 5 5600, 16 GB RAM, Series S profile, 1080p, DLSS Balanced, frame generation off.
Candidate `victory-sampler-texture.exe` `BB1167B8…A99EE`; only `VICTORY_AMBIENT=1.0` differs from the
default 0.8. Run: `work\midtier-track2a-20261129-173801\run-ambient10-184241`, recorded from game
start; the whole recording reviewed as contact sheets every 8 s (no crash, no stop other than ours).
The walk: cell, corridor, guard escort, the cell-block gate.

## What the recording shows at 1.0

| Scene | Observation |
|---|---|
| Cell, walking | Characters lit, faces readable, orange suits correct. No blown highlights |
| Corridor | Walls green-teal (the title's paint). Forearms of the walking character grey-green where a white sleeve is expected |
| Guard in the corridor | The guard's forearm shows a bright multicolour speckle (green, pink, yellow): a wrong texture, not shading |
| Cell block, backlit | Inmates and the player character are near-black silhouettes against bright light; faces unreadable |
| Gate, last minute | Player character dark from behind; bars and floor lit |

## What this tells us

- Ambient 1.0 itself shows no new defect and no over-exposure in these scenes. There is no matched
  0.8 corridor run, so the corridor is not an A/B: the claim is "nothing wrong attributable to 1.0",
  not "1.0 improves the corridor".
- Dark silhouettes in backlit scenes remain at 1.0: a scalar ambient cannot replace the missing
  ray-traced indirect light there. This stays open.
- New defect to track: the guard's speckled forearm (a texture or format problem; frames at about
  2:40-3:20 of the recording).

## Decision

`VICTORY_AMBIENT=1.0` goes into the RTX 4060 profile (non-Safe) in `scripts/play.ps1`, opt out with
`-More @{VICTORY_AMBIENT='0.8'}`. Trade-off: scenes are a little brighter; no frame-time cost
(`docs/ambient-1-0-2026-11-29.md`). Not promoted for other profiles.
