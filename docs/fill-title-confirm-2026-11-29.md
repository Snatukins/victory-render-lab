# VICTORY_FILL_TITLE confirm run and GPU profile: November 29, 2026

Local target: RTX 4060 8 GB, Ryzen 5 5600, 16 GB RAM, Series S profile, 1080p output, DLSS
Balanced, frame generation off. Candidate `victory-sampler-texture.exe`, SHA-256
`184505602859D7E7705C04A0F4287C505C998EF1A2A37F76D58482BA79BA730B` (built from this checkout
plus an A/B hook for `VICTORY_INPLACE_GPU_READS` and split refusal reasons in `card_steps.rs`).
Evidence is outside the source tree in `work\flight-waits-ab-20261129-160840\` (runs
`test-20261129-161446` and `confirm-20261129-162910`).

## Settings

`VICTORY_TEXTURE_GENERATIONS=0`, `VICTORY_PARTIAL_WRITTEN=1`, static-sampler override unset,
`VICTORY_AB=20,VICTORY_FILL_TITLE,VICTORY_INPLACE_GPU_READS` (all four combinations in 20 s
phases in one run). The confirm run also had `-GpuProfile` (every 32nd submission, 128 commands).
The AB "on" phase of `VICTORY_FILL_TITLE` is mode 2, so the equivalent plain setting is
`VICTORY_FILL_TITLE=2`.

## Frame time (medians per 20 s phase; pairs compared only where draws/frame agree within 5 %)

| Run / phases | Both off | `FILL_TITLE` on | Gap |
|---|---|---|---|
| first run, standing, 3 cycles | 238.4, 243.3, 245.7 ms | 222.5, 226.2, 228.5 ms | about -7 % |
| confirm, standing (12-13) | 241.4 ms | 225.0 ms | -7 % |
| confirm, standing then moving (16-17) | 215.1 ms | 194.3 ms | -10 % |
| confirm, walking (24-25) | 244.0 ms | 227.1 ms | -7 % |

`VICTORY_INPLACE_GPU_READS` alone: 241-246 ms against 241-246 ms off, no effect. Both on is no
better than `FILL_TITLE` alone. Phases 28-29 of the confirm run were excluded (draws/frame
differed by 12 %).

Why `VICTORY_INPLACE_GPU_READS` cannot help: the blame lines now name the refusal. A fill of upload
memory is refused because the 174 MiB heap "aliases mapped title memory" (about 7.2 s of reported
waits over the first run); a buffer copy is refused because its destination "is kept on the old
path" (about 6.5 s). These need code, not a flag.

## Visual check

Both recordings were reviewed with contact sheets every 2-3 s over the whole run, plus full-size
frames in matched off/on phases (confirm run, 330 s phase 16 off and 350 s phase 17 on, 490 s phase
24 off and 510 s phase 25 on). No flicker, popping or jitter appeared in the on phases that was
absent in the off phases. A rare dark wedge at the top right (2 of 400 frames in the first run) also
appeared with all switches off.

The confirm run verified player-controlled walking: Lucia walks out of the cell and through the
corridor and cell block with a guard (about 14:38:35 UTC onward, contact sheets 5-6). Rendering
defects remain, so this is not an acceptable result:
- whiteout at the first 3D shots and the "PROLOGUE" title (cutscene start, roughly 2:05 and
  3:45 into the recording);
- white rectangular patches on faces in the first 3D shots;
- very dark characters and guards, strongly golden or orange hair in the window-lit scene;
- greenish skin on Lucia's arms and legs and on the guard in the corridor.

The contact-sheet resolution cannot show fine texture detail, and the scenes differ between phases
when walking, so small stale-constant artifacts could be missed.

## Other measurements

- Last frame report of the confirm run: about 4.9 fps, 139 ms on the GPU, 38.8 ms preparing, 226
  draws/frame dropped, 162 pipelines queued (the previous candidate run: 339 dropped, 798 queued).
  Native library reuse worked (1887 loaded, 371 made). This run did not isolate why the queue shrank.
- Memory: private peak 16.46 GiB, resident 5.08 GiB, lowest free RAM 25 MiB in the first run.

## GPU profile (confirm run, sampled, so shares are approximate)

From 202 sampled submissions longer than 1 ms (mean 5.6 ms each), time by command type:

| Type | Share |
|---|---|
| compute dispatches | 42.9 % |
| indexed draws | 19.6 % |
| indirect executions | 15.0 % |
| non-indexed draws | 11.3 % |
| texture uploads | 8.6 % |
| mesh | 1.3 % |
| argument clamps | 0.8 % |

The indirect argument clamps, the earlier prime suspect, are under 1 % of sampled GPU time, so
batching them would not help much. The biggest single items are compute shader `5cf00dc39042edaf`
(dispatch 142x80x1, up to 32.6 ms in one dispatch, about 70 ms summed over the sample),
`82a2ad6d07417d36`, `4518151afe8c6c09`, and indexed-draw shader `d166c341988178de` (about 132 ms
summed). Intervals are attributed to the marker before them and are sampled one submission in 32.

## Limits

One scene sequence, one machine, one run each of the two recordings. No claim beyond these phase
medians. `VICTORY_FILL_TITLE` is not promoted into the 4060 profile; it stays opt-in
(`-More @{VICTORY_FILL_TITLE='2'}`) until a further run or review decides otherwise. Nothing is
committed; the changes remain local and uncommitted.
