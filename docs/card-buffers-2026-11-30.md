# Title buffers in card memory: 229 to 158 ms in the cell, November 30, 2026

RTX 4060 8 GB, Ryzen 5 5600, 16 GB RAM, Series S profile, 1920x1080 output, DLSS Balanced, frame generation off,
`VICTORY_AMBIENT=1.0`, standing in the cell. Diagnostics build (candidate `1BDE07DE...19AB`, same code as the
earlier candidate plus the opt-in `ultra` preset). Each run was started, passed the title screen and loaded the
scene without help; the median is over the 210 seconds that start 120 seconds after the scene appeared. All runs
were recorded from game start.

## Why the frame rate is this low

The console has one pool of fast memory. A PC has two: 8 GB on the card and 16 GB of system RAM behind a PCIe link
(x8 on the 4060). The translated title keeps its buffers in system memory unless the renderer places a copy on the
card, and every shader load and store to such a buffer crosses PCIe. The 4060 profile inherited a laptop policy that
only placed buffers of 16 MB and up, 256 MB in all: 11 buffers (272 MB). The cell's culling and skinning compute
passes read many smaller buffers over the link. Builds that run faster than this one generally have more card memory
and RAM to keep everything local (or a faster card); making 8 GB and 16 GB behave like that is the work.

## Results (one run per row)

| Run | Setting | Median | FPS | GPU ms | Draws |
| --- | --- | ---: | ---: | ---: | ---: |
| base (earlier build, `-Fast`, DLSS Performance) | 16 MB / 256 MB | 212.9 | 4.70 | 139.5 | 4,500 |
| `-Graphics lowest`, no 4K interface plane | 16 MB / 256 MB | 207.8 | 4.81 | 138.6 | 4,386 |
| 768 MB pool, 16 MB minimum | 16 MB / 768 MB | 202.8 | 4.93 | 136.3 | 4,448 |
| control, DLSS Balanced | 16 MB / 256 MB | 229.4 | 4.36 | 158.1 | 4,422 |
| performance panel and DRED off | 16 MB / 256 MB | 231.1 | 4.33 | 158.4 | 4,400 |
| **4 MB minimum, 768 MB pool** | 4 MB / 768 MB | **157.7** | **6.34** | **91.2** | 4,394 |

Between launches the same setting varies by about 5 %. The first three rows are DLSS Performance, the last three
Balanced, so compare within each group. The 768 MB pool alone changed nothing, because only buffers of 16 MB and up
were admitted: the card held the same 11 buffers (272 MB) in both runs. Lowering the minimum to 4 MB admitted 45
buffers (498 MB).

## What it costs

- Card memory in use: 4,312 MB to 4,678 MB of a 7,189 MB budget (3,722 MB still reservable).
- Free system RAM: identical at steady state (about 2.1 GiB). During loading the minimum was lower, 0.52 GiB against
  1.30 GiB, in one run each. Watch this on 16 GB machines.
- Picture: the same frame of the cell (window, character, HUD) in both recordings shows no difference in lighting,
  textures or the interface. Both show the same blocky streaming artefacts in the window glass at that moment.
  The recordings were reviewed at one late frame each, not end to end.

## Decision

The 4060 profile now uses `VICTORY_CARD_BUFFERS_MIN_KB=4096` and `VICTORY_CARD_BUFFERS_MB=768`
(`scripts/play.ps1`); `-Safe` keeps the old policy. Turn it off with
`-More @{VICTORY_CARD_BUFFERS_MIN_KB='16384'; VICTORY_CARD_BUFFERS_MB='256'}`.

## Not measured

- Larger pools: minimum 1 MB with 1 GB, and 64 KB with 1.5 GB (the 16 GB-card settings). Queued, the session ended.
- A live A/B of `VICTORY_PORT_CONSTANTS_ORDER` and `VICTORY_JOIN_BARRIERS`; the run never reached the scene.
- Several runs per setting; every row above is a single run.
