# In-place argument clamps: 154 to 141 ms in the cell, and why the faster 105 ms blinks (November 30, 2026)

RTX 4060 8 GB, Ryzen 5 5600, 16 GB RAM, Series S profile, 1920x1080 output, DLSS Balanced, card buffers from
4 MB (768 MB), standing or walking in the cell. Every number is from live `VICTORY_AB` phases of 20 s inside
one run (same scene, same launch), so the run-to-run noise of about 5 % does not apply. Late in the day the
desktop monitor was turned to portrait; the game window was then narrower, so absolute numbers of those runs
are not comparable with earlier days, only phases within a run.

## What costs the time

The title's culling writes the arguments of about 3,867 indirect executions a frame into its own graphics
memory, which the card reads in place (renderer port 1): about 3,200 mesh draws, 320 plain draws and 75
dispatches. Every one was clamped by a pass of its own right before it (`VICTORY_PORT_CONSTANTS_ORDER`), each
pass a compute dispatch between two full waits. That is about 50 ms a frame.

| Mode (matched phases, standing) | Median |
| --- | ---: |
| each execution clamped alone (before today) | 152-156 ms |
| ordering off (`VICTORY_PORT_CONSTANTS_ORDER=0`) | 101-104 ms |
| batch opened after the last shader that may write buffers (`VICTORY_PORT_CONSTANTS_ORDER_ALONE=0`) | 104-108 ms |
| batch, and one full wait before each batched execution (`VICTORY_PORT_CONSTANTS_BATCH_WAIT=1`) | **140-143 ms** |

## Why the batch alone blinks

Played with the batch, papers on the cell walls came and went while the camera moved (still camera: nothing).
Tools added to find out why:

- A flicker count from the recording (`work\fps-runs\flicker.py`, 15 frames a second): pixels that differ from
  both neighbouring frames while those agree, per A/B phase. Walking: batch 1.3-1.6 pixels a frame, a clamp per
  execution 0.0-0.3.
- `VICTORY_BATCH_VERIFY=1` (diagnostics): the batch pass keeps a hash of each raw record it read; right before
  an execution reads its batched record, one thread hashes the source again. Walking: **0** of about 3,900
  records a frame had changed. The arguments are not stale.
- With that check (a full wait and a dispatch in front of each batched execution) the blinking was gone
  (0.1 pixels a frame). A plain full wait there does the same (0.2).

So the batched draws read something that earlier commands had not finished writing; the wait each clamp of its
own had covered it. A wait only after draws and dispatches whose shaders can store to buffers or images
(`VICTORY_PORT_CONSTANTS_BATCH_WAIT_DIRTY=1`) still blinks (0.7-1.0): what is unfinished is not a shader's
buffer or image write. Not found yet; candidates are render-target writes and copies of ours between draws.

## Decision

The 4060 profile uses the batch with a full wait before each batched execution: 154 to 141 ms (about -8 %),
blinking as with a clamp per execution. Off: `-More @{VICTORY_PORT_CONSTANTS_ORDER_ALONE='1'}`. The other 36 ms
(to 105 ms) need the missing ordering found and kept narrow.

## Later the same evening: no wait between back-to-back batched executions

`VICTORY_PORT_CONSTANTS_BATCH_WAIT_RUNS=1` waits only when something other than a batched in-place execution
was recorded since the last wait. In the cell that is never the case (0 waits a frame), so it is the same as
no wait: standing 100-103 ms, walking blinking 5.0 pixels a frame (no wait 6.0-7.5, a wait before each 1.5;
this run walked more, so all numbers are higher than the earlier ones). The batched draws depend on each other:
a draw reads what the one before it wrote, without a write the shader classification sees. The 4060 profile
keeps the wait (`..._BATCH_WAIT_RUNS=0`); `-Fast` leaves it out (102 ms, occasional blinking).

## The cause: VICTORY_FILL_TITLE=2

Walking, no wait before batched executions, `VICTORY_AB=20,VICTORY_UPLOAD_AHEAD,VICTORY_FILL_TITLE`: blinking
3.9-4.7 pixels a frame with `VICTORY_FILL_TITLE=2`, 0.7-1.1 without it; the copy queue's texture uploads make no
difference. `FILL_TITLE=2` lets small fills of title memory skip the wait for flights ("a constant a shader writes
later is read as it was"); the waits of the slow modes kept the card behind enough to hide that. Standing,
matched phases: FILL_TITLE 0 without the wait 119-125 ms, FILL_TITLE 2 without it 105-111 ms, FILL_TITLE 2 with
it 144-146 ms, FILL_TITLE 0 with it 153-164 ms. The 4060 profile is now FILL_TITLE 0 without the wait (about
-15 % against the evening's default, no blinking); `-Fast` turns FILL_TITLE 2 back on (about 110 ms, blinks).

## Three more switches, one run (static, matched phases)

`VICTORY_PRELUDE_UPLOADS=1`, `VICTORY_AB=20,VICTORY_TEXTURE_UP_QUEUE,<shadow masks every other frame>,VICTORY_UPLOAD_AHEAD_UNGATED`:

- Shadow masks every other frame: 123 -> 115 ms, but the lighting flashes (change per frame 3.7-4.2 against
  0.7-1.3; seen in the game too). The masks are not kept from the frame before. Removed.
- Prelude texture uploads through the copy queue (`VICTORY_TEXTURE_UP_QUEUE`): 123 ms either way. Kept, off.
- Copy-queue first uploads not turned down for memory pressure (`VICTORY_UPLOAD_AHEAD_UNGATED`): 123 ms either
  way at steady state; start lag not measured. Kept, off.

## Translator: RDNA's short float forms on the RTX 4060 (branch `render-lab/rdna-forms`, not merged)

Console code against our DXIL for the hot programs: legacy multiplies are 7-15 % of their instructions
(shadow masks 811 of 6,177; `82a2ad6d` 998 of 10,308), and our shadow-mask DXIL has 14,500 operations against
6,177 console instructions, much of it the portable legacy multiply (two bitcasts, two ands, two compares, an or
and a select each). `VICTORY_HOST_RDNA=1` at run time selects the short forms written for AMD cards. On the RTX
4060 the game died silently twice in a row with it (50 s into the cell once, during the load once; no device
removal logged), while the control run with the portable forms ran (141.8 ms, 5,106 draws). Not merged. Next
attempt: one form at a time (`VICTORY_RDNA_FLOAT` bits: 1 max/min, 2 legacy, 4 med3, 8 fract) to find the one
that breaks, then a portable legacy multiply of two to three operations.
