# Skipping the two top unnamed compute shaders, November 29, 2026 (diagnostic)

RTX 4060 8 GB, Ryzen 5 5600, 16 GB RAM, Series S profile, 1080p, DLSS Balanced, frame generation off.
Candidate `victory-sampler-texture.exe` `BB1167B8…A99EE`, no source change. Run:
`work\midtier-track2a-20261129-173801\run-skip17-183249`, recorded from game start. Setting added:
`VICTORY_SKIP_PIPELINES=8f9eb68d0c6dd5cf,82a2ad6d07417d36`.

## Why

In the sampled GPU profile, six unnamed compute shaders with varying 1-D dispatch sizes and the same
two heaps took 28 % of sampled GPU time: `8f9eb68d0c6dd5cf` 9.0 %, `82a2ad6d07417d36` 8.2 %,
`3cf39f4495b908d0` 3.2 %, `904e7a51e3fab26c` 3.1 %, `dd24ff46af3ae6ee` 2.6 %, `4518151afe8c6c09`
1.8 %. Their containers carry no program name (`name=""`), so skipping the top two was the way to see
what they do.

## Result

The skip worked (`dropped 10.0/frame without a host pipeline: skipped shader 8f9eb68d…`, 2.4-3.0 a
frame for `82a2ad6d…`). Standing phases p9-p14:

| | Skip run | Earlier standing runs |
|---|---|---|
| Median frame time | 241-259 ms | 215-245 ms |
| Draws a frame | 5,860-5,976 | 4,400-4,600 |

No gain: frame time is as high or higher, and draws a frame rose about 29 %, so the phases do not
match the earlier ones (more than 5 % apart in draws) and no FPS comparison is claimed. The extra
draws suggest these shaders feed indirect draw arguments or visibility for later work: removing them
changes what the later passes do, it does not remove their cost.

## Visual review (contact sheets every 9 s, whole recording)

Nothing froze or vanished and the cell scene is lit. In one frame the forearm of the walking
character is grey-green where the baseline shows the white sleeve (about 190 s against the baseline
at 258 s; different poses and lighting, one frame): possible effect of the skip, not confirmed.

## Verdict

Dead end for now: these shaders are not free to drop. Not promoted, no opt-in added. Identifying them
needs more than their names (there are none): e.g. resource shapes in the capture's operation list.
