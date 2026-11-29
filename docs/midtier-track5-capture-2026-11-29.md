# Mid-tier roadmap, Track 5 (visuals): capture run, November 29, 2026

Run `work\midtier-track2a-20261129-173801\run-eyes-180049` (candidate `BB1167B8…A99EE`, same
settings as the other runs; `VICTORY_CAPTURE_SCENE_BEFORE_FRAMEGEN=1`, `VICTORY_DUMP_TARGETS=1`,
a helper wrote `scene-trace` at intervals once 3D started). Recorded from game start (whole session
reviewed as contact sheets every 8 s). Capture slows frames: no timing taken from this run.

## Captured

Five traced frames (1582, 1606, 1624, 1645, 1662) with scene PNG, `frame-<n>-ops.txt` and 88 MB of
target dumps in the run's `capture\` folder, all from the opening cutscene before the cell.

| Frame | What shows |
|---|---|
| 1582 | Close-up of a phone in a dark room; a bright white glow sits at the ear (earring). Same kind of white glare as the eye glow seen in earlier runs |
| 1606 | Diner, **flat low-detail** walls and props (the "low poly at the start" look: textures not streamed yet) |
| 1624 | Same room one shot later, fully textured |
| 1645, 1662 | Face and cell window: lit, no defect |

## Not captured

The glowing white/violet eyes of the close-up shots: in this run the close-ups in the recording show
normal eyes, so the defect did not repeat (it came in earlier runs, with or without DLSS Performance).
The glowing earring in 1582 is the same family and is the lead for the cause: a bright small surface
overshooting. Ops file for frame 1582 not yet read.

## Next

Read `frame-1582-ops.txt` and the target dumps for the pass that writes the glow, or time a second
run's traces to the eye shot.
