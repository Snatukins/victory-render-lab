# Additional performance candidates: November 28, 2026

Target: RTX 4060 8 GB, Ryzen 5 5600, 16 GB RAM. This extends the earlier
`-Performance addons` package. No game launch is authorized for this batch;
validation uses unit tests, software/hardware GPU tests and launcher dry runs.
The first package's binary and evidence remain preserved.

## What the existing diagnostic log actually shows

The final interior samples of the prior diagnostic run included:

- About 14,000 refresh steps per frame, with roughly 14,000 known to copy
  nothing. The submitting thread still processed that work and its metadata.
- Around 140 MB per frame of CPU-side shader-write snapshots/comparisons across
  roughly 99 ranges. Many large copied buffers were mapped section memory.
- 2,887 ordered in-place indirect executions per frame. Each still needs its
  safety clamp after the preceding shader writes; disabling ordering has
  previously lost geometry in this checkout.
- Roughly 312,000 descriptor records inspected per frame, and 12 ms of heap
  synchronization in the last sample.
- About 97 ms with no work queued by this layer, most while submission
  preparation was working, alongside substantial waits for submitted work.

These categories overlap. The diagnostic timing mode changed asynchronous
submission, so they cannot be added together or treated as predicted FPS gains.
The user closed that run manually. It was not crash evidence.

## Isolated prototype: bounded mapped-buffer imports

The existing zero-copy port handled the low 32-bit graphics heap, while the
ordinary in-place buffer path rejected mapped section memory. Large buffers at
64-bit addresses could therefore keep a CPU-backed host mirror even after a
GPU-local allocation was refused. Those copies still needed refresh and
shader-write copyback. This is a console-memory adaptation cost, not proof that
one missing graphics API explains every stall.

`VICTORY_MAPPED_BUFFER_INPLACE=1` adds an experimental fallback for registered
buffers at addresses at or above 4 GiB, from 1 to 64 MiB long. It is reached
only after the existing private-memory placement failed and a preferred
GPU-local allocation was unavailable. Successful GPU-local allocations retain
priority. Loose windows do not use the new path.

The importer requires a known, contiguous run in one mapped section. It rejects
physical pages with another tracked title alias, holes and unknown mappings.
It opens only the requested 64 KiB-aligned span, rather than pinning the whole
section. A private second view keeps the GPU heap independent of the title's
own address mapping. Existing remapping invalidation remains in place.

`VICTORY_MAPPED_BUFFER_MB=128` is the default lifetime pin budget, bounded to
1-256 MiB. Failed openings do not charge it; a successfully opened region stays
charged even after it is forgotten or later placement fails, because the
existing importer keeps its private mapped view for the process lifetime.
Reusing a region does not charge it twice. New regions are refused below
512 MiB of available physical RAM. Refusal retains the existing copy path.

This may avoid copies and CPU comparisons when real buffers qualify. It may
also retain resident title pages and changes how CPU/GPU coherence is achieved.
It is **off even in the addons profile**. Native read/write, budget, alias
refusal and remapping tests passed, but those do not establish coherence with
other overlapping mirrored buffers or aliases introduced after an import.
Those interactions need additional implementation and validation before normal
trial use; it is not an established gameplay optimization. The previous unsupported
GPU-upload-heap feature is not forced or required by this implementation.

## New candidate: recording-time range coverage

`VICTORY_REFRESH_COVERAGE=1` replaces exact-range-only suppression of buffer
refreshes and GPU-write declarations with bounded byte-range coverage per
shadow copy and title-write epoch. A request is omitted only if all of its
bytes have already been requested. A request with any new byte is recorded
whole in its original position; work is never hoisted across a write.

Adjacent ranges can cover their union; a gap never counts as coverage. Each
copy retains at most 16 disjoint ranges. Cache overflow forgets old coverage,
causing extra work rather than dropping required work. Real title-memory
copies clear both coverage caches. `VICTORY_DECLARE_ONCE=0` still forces write
declarations. Different host copies remain separate even at the same address.

Synthetic helper benchmark, 21 interleaved trials, 14,000 overlapping requests:
exact-range recording took 0.496 ms and retained 14,000 steps; coverage took
0.069 ms and retained 64 steps. This deliberately models overlapping ranges;
it does not establish that the real frame has the same containment pattern or
that gameplay is seven times faster.

## New candidate: barrier bookkeeping and coalescing

The trial profile enables the pre-existing native barrier batching switch
`VICTORY_JOIN_BARRIERS=1`. New `VICTORY_COMPACT_BARRIERS=1` adds an adaptive
resource index for collision checks in batches of at least 16 barriers, while
small batches retain a linear scan. It also suppresses strictly consecutive,
identical full UAV waits. A transition or aliasing barrier between two waits
prevents their coalescing; resource-specific and global waits remain distinct.

State changes for a resource already named by held barriers still flush the
batch. Every ordinary command-list use flushes held barriers first. Indirect
clamps, work budgets, shader-write ordering and scratch transitions are kept.
No unsupported enhanced-barrier mode or global removal of waits was added.

Synthetic CPU helper benchmark, 21 interleaved trials, 32,768 requests in
64-resource batches: original collision scans took 0.933 ms; the adaptive
index took 0.371 ms. This measures bookkeeping, not GPU frame time.

## New candidate: preparation scheduling

`VICTORY_PREP_GRAIN=4` claims four indices per shared work-queue operation for
large preparation batches. Batches below 512 items retain one-at-a-time
balancing; the grain is reduced when needed to keep at least 32 chunks per
worker. Settings are bounded to 1-16. Empty and single-item work avoid the
unnecessary queue/Arc setup. Each item still executes once; no refresh or
texture work is skipped. A gameplay speed benefit is unmeasured.

## Control and trial

The default `-Performance current` keeps these new paths disabled, with grain
1. `-Performance addons` enables them alongside the first package. The mapped
buffer prototype stays off in both profiles. The other generic options can
still be selected individually with `-More`.

Shader translation is unchanged, so no shader-cache invalidation or additional
full shader rebuild is required. GPU BCPack remains off after its earlier
end-to-end benchmark was slower than CPU. Rendering resolution, DLSS mode,
frame generation, memory budgets and in-process pipeline priming are unchanged.

## Remaining larger work

The logs do not isolate the largest GPU passes. The following still require
further evidence or substantial implementation: per-resource shader-write
tracking for broad UAV ranges; fewer descriptor-record inspections without
missing CPU writes; lower indirect-clamp cost without reading records before
their producers; and accurate per-pass GPU profiling that does not serialize
the normal asynchronous submission path. Unsupported mandatory Wave64 code
needs semantic emulation; forcing a different metadata value is not a fix.

Microsoft's official enhanced-barrier specification was reviewed while
considering synchronization changes. Its interop/state requirements are why
this batch retains the existing barrier API and ordering model. A copy of that
specification is kept with the local evidence; its upstream location is:

```text
https://github.com/microsoft/DirectX-Specs/blob/master/d3d/D3D12EnhancedBarriers.md
```

## Validation

Final test counts, executable hashes and comparison manifests are recorded in
the sibling `coherency-addons-*` evidence folder for this batch. No visual
improvement, crash fix or gameplay FPS gain is claimed by offline tests.

The complete diagnostics GPU suite passed **625 tests with zero failures and
50 ignored optional tests**, separately with the current flags and with the
trial flags. The retained tests include byte equivalence after a deferred
title-memory copy, randomized range-coverage checks, and native WARP/RTX 4060
barrier and mapped-memory tests. The two helper benchmarks were run separately.

The evidence folder contains three dry-run-by-default scripts:
`compare-current.ps1` (the original control binary),
`compare-previous-addons.ps1` (the first package), and
`compare-trial-addons.ps1` (this extended package). They start from three
byte-identical copies of 11 save files, use the same warmed disk cache and
matching Series S/DLSS Balanced settings, and leave in-process priming off.
They require an explicit `-Launch` argument for the later recorded test.
No gameplay launch occurred while preparing or checking these scripts.

The diagnostics app build and `--version` check succeeded. The trial binary
SHA-256 is `40F126492754C08C8BF0190F50C64A30D7858775A941A71E3F32B22B9FA3F677`. The previous package binary was rechecked
unchanged against its recorded hash. Four PowerShell scripts passed parsing;
all three comparison wrappers passed settings-only dry runs. The current and
trial differ in eight intended settings (four from each batch). Both keep the
mapped-buffer prototype and GPU BCPack disabled. No game process was running
at verification.

The final local-origin fetch still shows the integration branch ahead by
1,057 commits and behind by zero. Its origin is a detached local checkout,
so the public default branch could not be compared or updated. All existing
work remains preserved and uncommitted; no push or publication was performed.
