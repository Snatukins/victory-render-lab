# Launch options added on the RTX 4060 profile (moved from the README)

Notes kept from the earlier README so the front page can stay short.

`-PrimePipelines` optionally creates up to 256 previously used, successfully
warmed pipelines on the game's own D3D12 device before the title starts.
Known long compilation stalls go first. `-PrimeLimit 128` selects a smaller trial.
This adds startup time and retains the prepared pipelines for the run; it does
not enable additional shader features or promise an FPS gain.

Priming stops claiming work at 384 MiB of additional private memory, below
1 GiB of free physical RAM or 2 GiB of commit headroom, or after 120 seconds. Driver
calls already running finish first, so these are cooperative limits rather
than hard ceilings. Deferred pipelines use the normal runtime compilation path.
Advanced overrides through `-More` are `VICTORY_PRIME_WORKERS` (1-4),
`VICTORY_PRIME_MEMORY_MB`, `VICTORY_PRIME_FREE_MB`, `VICTORY_PRIME_COMMIT_MB`,
and `VICTORY_PRIME_SECONDS`. Priming remains opt-in on every profile. A 16 GB
trial prepared and reused two pipelines but retained 616 MiB while driver
calls were running; it has not established a performance improvement.

The RTX 4060 profile also enables a one-thread clamp for single-record indirect
commands and omits its redundant trailing global UAV wait. The leading input
wait, scratch transitions, argument limits, and per-list work budget remain.
`-Safe` keeps the regular path. For an explicit comparison use
`-More @{VICTORY_INDIRECT_SINGLE_THREAD='0'; VICTORY_INDIRECT_POST_WAIT='1'}`.
Per-thread diagnostic accounting removes a separate shared lock from recording
threads. These changes do not invalidate the title's translated shader cache.
See [the mid-tier test notes](docs/mid-tier-2026-11-28.md) for measured scope and limitations.
The optional [sampled GPU profiler](docs/async-profile-2026-11-28.md) preserves
asynchronous submission and documents the existing mip residency behavior.

`-More @{VICTORY_TEXTURE_PASS_SINGLE='1'}` coalesces overlapping speculative
texture sweeps of the same descriptor heap. Required material bakes continue
to run and unserved textures stay queued. This CPU scheduling experiment is
opt-in pending matching scene measurements; it does not raise texture detail
or disable memory residency checks.

## Frame-rate options (November 30, 2026)

Measured standing in the cell on the RTX 4060 (8 GB, Ryzen 5 5600, 16 GB RAM, Series S profile, 1080p). Write-up and
numbers: [card-buffers-2026-11-30.md](card-buffers-2026-11-30.md) and
[gpu-pass-switches-2026-11-29.md](gpu-pass-switches-2026-11-29.md).

| Option | What it does | Measured | Cost |
| --- | --- | --- | --- |
| default 4060 profile: `VICTORY_CARD_BUFFERS_MIN_KB=4096`, `VICTORY_CARD_BUFFERS_MB=768` | title buffers of 4 MB and up get a copy in card memory instead of being read over PCIe | 229.4 to 157.7 ms (4.36 to 6.34 FPS), GPU 158 to 91 ms | about 370 MB more card memory; `-Safe` keeps `16384` / `256` |
| `-Fast` | DLSS Performance, ray-binning and idle ray passes left out, `-Graphics low` | about 4.4 to 5.0 FPS before the buffer change | softer picture, less shadow detail |
| `-Graphics low` / `lowest` | writes the title's own quality keys into `settings.xml` (original kept as `settings.xml.bak`); `lowest` also shortens draw distance, drops grass and sharpening, shrinks reflections and flares | `low`: about -5.5 %; `lowest` with no 4K interface plane: within noise of baseline | lower detail |
| `-Dlss ultra` (`VICTORY_DLSS=ultra`) | DLSS Ultra Performance, a third of the output each way (640x360 at 1080p) | not benchmarked: dropped, the picture is too soft | very soft |
| `VICTORY_UI_PLANE=0` | draws the interface at 1080p instead of 3840x2160 | within noise (one run) | none seen |
| `VICTORY_PANEL=0`, `VICTORY_D3D12_DRED=0` | performance panel and device-removed data off | 231.1 against 229.4 ms: no gain | n/a |

Run-to-run noise between launches is about 5 %, so a gain under that needs matched A/B phases (`VICTORY_AB`).

## `VICTORY_FILL_TITLE_FILLS=1` (off: no gain on its own)

The `VICTORY_FILL_TITLE=2` rule (a small read of a page no shader's write ever landed in goes on without
waiting for flights) for fills of upload memory only, not for buffer copies. Its target is the frame's longest
wait: one 480-byte fill of the title's ring of constants a frame, 56.5 ms of a 122 ms frame in the cell.

Measured (`VICTORY_AB=20,VICTORY_FILL_TITLE_FILLS`, one run, standing then walking, DLSS Balanced): each on
phase against its two off neighbours, median -7 % over 10 pairs (standing: 123.7 -> 116.9 ms at the same draws);
blinking per frame 0.3 on against 0.4 off. A diagnostics counter showed that no landing wrote into a page a
skipped read had taken (0 pages): the blinking of `FILL_TITLE=2` does not come from stale shader writes in fills.

Plain run with it on (no A/B): 121.7 ms at 4,300-4,500 draws against 121.0 for the morning's control: no gain.
The fill no longer waits, but the frame still settles twice for every flight: the wait moves to the next read in
the heap, a 20 KB buffer copy (56.3 ms a frame "for a buffer copy's source +0x5000"). The A/B phases' -7 % was
an artifact of switching. A gain needs the copies too (which `FILL_TITLE=2` let go, with blinking); off.

## `VICTORY_INPLACE_GPU_READS_ALIASED=1` (experimental, off)

With `VICTORY_INPLACE_GPU_READS=1`: a buffer copy whose source lies in an import that the title's mapped views
also hold is done on the card, in order behind the flights, instead of waiting for them. With
`VICTORY_FILL_TITLE_FILLS=1` this is the next refusal: "imported source aliases mapped title memory", 64 ms a frame
for a 20 KB copy from the title's 174 MB heap.

## `VICTORY_INPLACE_GPU_COPY_DESTS=1` (experimental, off)

A buffer copy done on the card may write an import (title memory itself); with the switch above also one that
mapped views hold. With the three switches above the 20 KB copy was refused next for its destination ("imported
destination is kept on the old path"): it copies within the 174 MB heap. Overlapping mirrors and textures of the
written bytes are not told, as for the draws' own writes to the import.

### Results of the card-copy chain (Dec 1, plain runs, standing in the cell)

| Switches on (with `VICTORY_LEGACY_SHORT=1`) | ms at 4,300-4,500 draws | Longest wait left |
|---|---|---|
| none (control) | 121.0 | a 480-byte fill, 56.5 ms |
| `FILL_TITLE_FILLS` | 121.7 | a 20 KB buffer copy's source, 56.3 ms |
| + `INPLACE_GPU_READS` | 117.4 | same copy: "imported source aliases mapped title memory" |
| + `INPLACE_GPU_READS_ALIASED` | 121.1 | same copy: "imported destination is kept on the old path" |
| + `INPLACE_GPU_COPY_DESTS` | 118.6 | 70-80 ms: "a refresh of another host copy" of what the copy wrote |

With all four, 8 buffer copies a frame run on the card and preparing fell from 42 to 34 ms, but the frame still
settles about twice for every flight: a later submission refreshes another host copy (a 1.25 MB buffer at
`0x1caac0000`) over bytes the card copy wrote, and reads them from title memory, where they are not until the copy
has run (`card_steps::copied_read`). Blinking unchanged in every step. Next: patch that host copy on the card from
the import, behind the copy, instead of waiting. All four switches stay off.

## `VICTORY_CARD_COPY_MIRRORS=1` (on in the 4060 profile, with the four above)

With `VICTORY_INPLACE_GPU_COPY_DESTS`: a card copy that writes an import also writes every other host copy of
those bytes in the same list, and declares them. What the card writes to an import never lands, so nothing told
those host copies; a later refresh of one waited for the copy's flight (70-80 ms a frame in the cell).

Result: the card copy wrote an import at `0x1caadd310` (20 KB) and the refreshed host copy was the 1.25 MB import at
`0x1caac0000`: both title memory itself, so that refresh no longer waits. Plain run, standing in the cell, all five
switches on: **104.9 ms** (121 the same day without), blinking 0.23 px/frame (about 1.3 without); walking A/B on this
switch: 0.4 against 0.5. Frames checked: same picture. The settles left are for "lists in the air" (33.6 ms a frame in
1.8 waits). All five are on in the 4060 profile.

## `VICTORY_DEPTH_UNUSED_SKIP=1` (experimental)

A draw whose pipeline neither tests nor writes depth or stencil no longer counts as writing the depth target bound
beside it. The game's 4K interface plane is cleared by a blit (`VS_Blit`/`PS_BlitColour`) with a 3840x2160 depth
target bound and depth off; counted as a write, it cost a copy between that depth texture and its colour twin each
frame (10 twin copies a frame in the cell). The first draw on the 4K target took 1.3 ms (median, 378 samples), the
next ones 9 us.
