# DLSS Performance against Balanced on the RTX 4060: November 29, 2026

Same candidate as `fill-title-confirm-2026-11-29.md` (SHA-256 `18450560…730B`), same save copy,
Series S profile, 1080p output, frame generation off, `VICTORY_TEXTURE_GENERATIONS=0`,
`VICTORY_PARTIAL_WRITTEN=1`. One variable changed: `VICTORY_DLSS` `balanced` to `performance`.
`VICTORY_AB=20,VICTORY_FILL_TITLE` ran inside the run as a control. Evidence:
`work\flight-waits-ab-20261129-160840\dlss-perf-20261129-164755` (recorded from game start) and
`confirm-20261129-162910` (Balanced).

Why DLSS mode and not `VICTORY_RENDER_SCALE`: that setting only accepts 0.5 to 1.0 and 0.5 is
already the minimum; the DLSS quality mode sets the render resolution (ratio 1.7 Balanced, about
1129x635; 2.0 Performance, 960x540; `crates/victory-hle/src/modules/fidelityfx/dlss.rs`,
`upscale_ratio`). The top compute shader's 142x80 dispatch (8x8 groups, 1136x640) matches the
Balanced render size, so it runs per render pixel.

## Frame time (standing in the cell, medians per 20 s phase)

| | Both off | `FILL_TITLE` on | draws/frame |
|---|---|---|---|
| Balanced (confirm run, phases 12, 13) | 241.4 ms | 225.0 ms | about 4,500-4,575 |
| Performance, phases 12/13 | 223.2 ms | 207.7 ms | about 4,480-4,500 |
| Performance, phases 14/15 | 221.9 ms | 205.1 ms | about 4,400-4,430 |
| Performance, phases 16/17 | 217.3 ms | 203.7 ms | about 4,385 |
| Performance, phases 18/19 | 218.5 ms | 203.9 ms | about 4,390 |

- Performance is about 8-10 % lower frame time than Balanced for 29 % fewer rendered pixels
  (draws/frame within about 4 %), so the frame is only partly pixel-bound.
- `VICTORY_FILL_TITLE`: -6 % to -8 % in 4 of 4 pairs here, 9 of 9 comparable pairs over the three
  runs. The control phases landed near the Balanced baseline, so the runs are comparable.

## GPU profile (sampled; sampled submissions longer than 1 ms, per submission)

| | Balanced | Performance |
|---|---|---|
| all sampled GPU time | 5.56 ms | 5.06 ms (-9 %) |
| compute dispatches | 2.38 ms | 1.95 ms (-18 %) |
| indexed draws | 1.09 ms | 0.96 ms (-12 %) |
| non-indexed draws | 0.63 ms | 0.55 ms (-13 %) |
| indirect executions | 0.83 ms | 1.08 ms (+30 %, not explained) |

Per-shader figures (`5cf00dc3…` 0.35 to 0.24 ms) rest on 3-5 sampled calls each and are too noisy to
use. The -9 % GPU time matches the -9 % frame time.

## Visual comparison (full-size matched cutscene shot, 168 s Balanced against 147 s Performance)

Both show the same shot: the face, hair, shirt and background are comparable; Performance is
slightly softer in fine fabric detail (shirt weave) and the car's detail. Not judged: motion
behaviour of DLSS between frames at 4 FPS, and fine detail at contact-sheet resolution.

Defects seen in both runs, so not caused by this setting:
- the eyes glow white/violet in the face close-ups (both runs, full-size frames);
- very dark characters and guards, golden hair, greenish skin in the corridor (confirm run);
- in the Performance run's final standing scene the face of the character facing the camera appears
  black in some contact-sheet frames and lit in others (full-size frames at 534 s and 540 s were
  lit). Not seen at all in the Balanced runs (the character faced away there), so whether it depends
  on the setting is unknown.

## Trade-off

Image quality for performance: about 9 % less frame time at the cost of slightly less fine detail.
Not promoted: DLSS stays Balanced in the 4060 profile; Performance is opt-in
(`-Dlss performance`).
