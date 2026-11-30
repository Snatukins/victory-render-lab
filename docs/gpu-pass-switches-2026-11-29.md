# Pass switches and what the cell scene taught about the GPU, November 29, 2026

RTX 4060 8 GB, Ryzen 5 5600, 16 GB RAM, Series S profile, 1080p, DLSS Balanced, frame generation off,
standing in the cell. Candidate `victory-sampler-texture.exe` `78277962…02C6` (diagnostics build, 681
unit tests and 2 native tests pass). Run: `work\batch2-20261129-215254\run-switches-220031`, recorded from
game start; contact sheet of phases 12-17 reviewed (no change visible in a backlit, back-turned view).

## What was added

- `VICTORY_SKIP_SHADOW_MASK` and `VICTORY_SKIP_IDLE_RT` (`crates/victory-gpu/src/pipeline/make.rs`,
  `optional_skip`, `skipping`): the passes are made as usual and left out per call while the switch is
  on, so a `VICTORY_AB` run flips them live. Off by default. Idle ray passes are the ray-binning,
  shader-bin, trace and ray-request programs; never the ones `ambient.rs` reads.
- `scripts/play.ps1`: `-Graphics low|default` (the title's `settings.xml` quality keys, original kept as
  `settings.xml.bak`) and `-Fast` (DLSS Performance, ray-binning and idle ray passes left out,
  `-Graphics low`). The default profile is unchanged.
- Diagnostics: `VICTORY_BARRIER_TEST_GROUPS/_INDIRECT` live switches and counters of full waits
  (`copystat.rs`, `list.rs`).

## Matched phases (draws within 3 %: 4,515-4,633)

| Phase | Left out | Median |
|---|---|---|
| 12 | nothing | 230.5 ms |
| 13 | shadow masks | 213.9 ms (-7 %) |
| 14 | idle ray passes | 214.3 ms (-7 %) |
| 15 | both | 197.1 ms (-14 %) |
| 16 | nothing | 227.1 ms |

The first cycle (phases 8-11) was the scene still settling after load and is not used.
In phase 17 (shadow masks left out) the GPU reset at 13 s (`0x887A0007`); the pass writes real data
(about 8 % of its mask pixels are non-zero in the capture), so leaving it out is not a safe change.

## Other results of the day

- Barrier waits (all removed): -4 to -5 %, and the GPU resets. Not worth it.
- Nine settings keys lowered: about -5.5 % (238.7 against 252.7 ms, 4,416 against 4,506 draws).
- `VICTORY_PORT_CONSTANTS=0` (the 174 MB title heap on the card path): 10-20 % worse. The profile's
  `1` stays.
- `VICTORY_PAGE_WRITES=1`: mixed texture numbers, not kept.
- The six unnamed compute shaders (28 % of GPU time) are not wave-bound: 4k-20k instructions,
  1-4 loops, 150-530 buffer loads, almost no wave operations.

## Verdict

Idle ray passes: -6 to -7 %, no crash in three on-phases: in `-Fast` only until a longer run.
Shadow masks: off (crash risk, real data). Together the safe items reach about 5 FPS from 4.4; a
10 FPS cell needs the title's own GPU work cut roughly in half, which nothing measured so far does.
