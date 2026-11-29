# NVIDIA texture and CPU integration

November 29, 2026. Source changes; gameplay gains have not been measured.

Compared with trustno1-coder/VIctory-NVIDIA main at
`d4b5d51702db615bd0aec74a35b042f60ba4cf62`, fetched directly from its GitHub
repository. No merge/reset was performed; inherited local changes were retained.
Both projects use GPL-3.0-or-later. This batch adapts selected changes rather
than replacing Vice-Tay's renderer, memory ownership or existing DLSS stack.

## Packed colour tables

Adapted from CristianCiubancan's `71add4c99cbc5c6849a424f66e749405997fe192`.
Under the default placed-texture alias rule, a texture's exclusive head is now
the smaller of its own byte length and 4 KiB. Adjacent 256-byte colour tables
no longer invalidate one another simply because they share a page. Real
overlaps still invalidate; address-zero views describe no backing memory.

The local tests cover insertion in both address orders, a replacement spanning
two tables, same-start replacement, large texture heads, all three alias rules
for empty views, and saturation at the end of the address space. This addresses
one mechanism for missing/black material colours, not every lighting problem.

## Small bindless UAV resources

Adapted from seabed-dev's `cfa18bfbbe97b2188c67af68eae599ea3c9344c8`.
A small UAV-only texture can be written and read exclusively through indices
in the descriptor heap, so no command names it and triggers ordinary lazy
host creation. Such resources now request their host copy when their view is
mirrored into the shader-visible heap. The terrain indirection page table is
an upstream example. Render/depth targets and large UAV resources keep their
existing paths. Normal retry and allocation-failure handling remain.

For mid-tier memory constraints the local port computes the complete mip
payload with checked arithmetic, including arrays, shrinking volume slices
and compressed-block tails. It does not use the upstream first-level-plus-a-
third approximation, which undercounts long thin mip chains. Invalid dimensions,
unsupported formats, overflow and multisampling are ineligible.

`VICTORY_UNORDERED_NOW_KB` defaults to 1024 KiB **per resource**, not a total
budget. Zero disables early creation; explicit overrides are capped at
16 MiB per resource to prevent overflow or accidentally unbounded eager
creation. Native allocation granularity/driver overhead can exceed payload
size; this is not a hard total RAM or VRAM cap.

## CPU descriptor preparation

Adapted two bounded parts of mint17's
`0a68f4accafb666c410905cbc5af914c4d24c313`:

- Indexed descriptor selections use the existing stack-backed `Few` type for
  up to 16 entries, sorting and deduplicating with the same semantics as the
  prior Vec. Larger selections spill dynamically and are never truncated.
- The per-list root SRV/UAV maps use the existing address hasher already used
  elsewhere in the renderer, avoiding the default general-purpose hasher on
  these internal address keys. Resource ownership and refreshes are unchanged.

Boundary/property tests compare the selection output against the prior Vec
algorithm, including spill, deduplication back to inline storage and later
growth. This reduces particular CPU allocation/hash costs; no gameplay FPS
percentage follows from the code change alone.

## Separate peak-reserve trial

Adapted from victory-4060's
`05a269d86306da6f0c68b69d68f57ae2f7539849` in the fetched NVIDIA fork.
The fetched fork sizes unused render-target headroom from a retained peak:
`min(configured maximum, max(256 MiB, peak * 1.5)) - current targets`, saturating
at zero. This avoids permanently reserving a flat 3 GiB allowance for a low-
resolution target set. The port is **off by default** here:
`VICTORY_TARGET_RESERVE_PEAK=1` enables it; absent/zero keeps the old policy.
The peak is updated atomically and is retained when targets shrink.

This is an admission allowance, not an allocation. Reducing it can permit
MORE textures into VRAM and increase memory pressure. It does not free system
RAM, force unsupported CPU-mapped VRAM, or guarantee that a later scene's
targets fit. Test separately with the same candidate and other settings fixed.
Required-target allocation and earlier physical/commit growth guards remain.

## Existing and deliberately unported work

The lock-free shadow-pending checks, batched dirty ranges and binary-search
copyback exclusion are already present locally. They were not added by this
batch. The earlier NVIDIA static-sampler-order port is also inherited WIP;
this batch must not claim it as a new implementation.

The fork's blanket grey substitute for missing 2D textures was not imported:
the correct substitute depends on whether a view holds colour, depth, masks
or encoded data. Larger texture budgets, wholesale async/copy-queue changes,
frame-generation replacement and memory-heavy full in-process priming were
not bundled into this change. No shader semantics changed or blanket shader
cache invalidation was introduced.

## Evidence and next trial

663 ordinary GPU regression tests passed, with zero failures. The suite left
54 tests ignored by default. The new native D3D12 resource-creation check was
then run explicitly and passed, so 664 distinct tests passed and 53 optional
tests remain unexecuted. The native check requires a device (no silent skip)
and verifies both eager creation of the small resource during heap mirroring
and continued lazy creation of a larger UAV. An initial fixture incorrectly
expected an unregistered temporary CPU slot to be mirrored automatically;
that test was corrected to exercise actual heap synchronization. Its first
failure and corrected successful result are both retained in the evidence.

Test compilation used optimization level 0 for victory-gpu to reduce compiler
memory, retaining line-table debug information. This validates correctness,
not the speed of the optimized runtime. The candidate application is built
separately at the normal production optimization level with one Cargo job.

`work/active-nvidia-texture-batch.txt` locates the separate evidence directory.
It contains source snapshots, the inherited diff, exact upstream/local hashes,
test/build logs and the isolated candidate once successfully built. Validation
results are recorded there; no visual/FPS improvement is claimed without a
matched recorded gameplay comparison and review of the entire recording.

The protected regular runtime must be restored and hash-verified after the
candidate build. Keep the game closed for this source/build batch. A future
trial first tests the texture/CPU changes with peak reserve disabled; only
then compare peak reserve off/on on the same candidate, scene and settings.

## Build and repository closeout

The normal optimized diagnostics application built successfully in 248.3
seconds, passed its --version smoke check, and was staged as
victory-nvidia-textures.exe in the evidence directory. Minimum physical RAM
available during the build was 5345.1 MiB; the build
safeguard did not engage. Candidate SHA-256:
52E07315A8135C49366F7FACECF68DF4AB544891E5870B68C931024DDB231233.

The original regular executable was restored and hash-verified. The four
changed production-source files also matched their pre-build hashes after
compilation. No game launch, visual comparison or gameplay FPS measurement
was performed.

Origin was fetched successfully. It remains a local checkout at detached
HEAD, not an identified public default branch; this checkout is 1,057 commits
ahead and zero behind that local origin HEAD. The fetched NVIDIA fork has
diverged history, so selected changes were adapted without a wholesale merge.
Existing WIP remains uncommitted and preserved. Publishing would require
identifying the intended public target and reviewing the inherited changes;
no push, pull request or merge was performed by this batch.
