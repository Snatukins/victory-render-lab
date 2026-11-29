# Sampler-cache reuse and streaming completion wake-up

November 29, 2026. Source/build batch; no gameplay launch or visual claim.

## Why this batch

The reviewed last run ended around 2.8 FPS with extensive missing/patchy surfaces,
large pipeline queues and very little available physical RAM. This project is
not yet a demonstrated usable mid-tier experience. The aim is to reduce repeated
work without increasing memory pools, resident limits or compiler concurrency.

## Adapted upstream work

NVIDIA b987e995 establishes positions for static samplers made at startup and
permits eligible pipelines to use the native D3D12 library. The local host API
uses explicit optional library names, so this adaptation salts each compute,
mesh and graphics cache name explicitly rather than using thread-local guards.
Unknown/late samplers remain on the conservative path. A failed initial sampler
root, or samplers made before the initial prime, disables eligibility for that
inventory. An unknown adapter is treated conservatively too. Explicit
VICTORY_LIBRARY_STATIC_SAMPLERS=0 disables reuse; =1 remains an unsafe comparison
override and is not recommended for the trial. Leave the variable unset.

Quick pipeline loads also remove previously slow keys from the slow scheduling
list, following b987e995. No translated shader arithmetic or translation-cache
version changes are part of this batch.

NVIDIA dbba4ad7 provides the observed-write partial-texture retry. The adaptation
keeps the wake pending across same-frame retries instead of resetting the whole
write-watch query state. VICTORY_PARTIAL_WRITTEN=1 enables it. Without a write,
sparse reads retain their existing 30-rendered-frame fallback. Full reads clear
the sparse retry state. The feature remains opt-in.

## Local streaming-completion extension

VICTORY_TEXTURE_GENERATIONS=1 enables a fixed-size journal of 512 completed
storage writes and mapping arrivals. Hooks reuse the existing runtime completion
notifications, including the guest virtual addresses of physical-page aliases.
The descriptor range index still wakes the outer queue; staging additionally
checks whether an overlapping newer completion bypasses its inner throttle or
invalidates a once-only speculative upload. It does not request missing pages,
make unmapped memory readable, change shader semantics or bypass upload fences.

An unchanged global version is a lock-free fast path. A changed version checks
only the bounded journal. New versions stay pending across same-frame partial
retries; an event racing a read's snapshot is visible on the next check. Address
reuse is a new mapping event. An overwritten journal conservatively wakes the
texture rather than forgetting a possibly relevant write. This can add work
under intense streaming, so the extension is experimental and off by default.
The journal stores approximately 12 KiB of entries, not a second texture cache.

Diagnostics report completion events, journal queries, affected checks,
conservative overflow wakes and query time per reporting interval. These counters
must be measured alongside texture refresh/read bytes and frame-time tails; more
rapid texture updates can increase CPU work. The existing sparse all-zero-read
protection is preserved. The extension does not establish a fix for a particular
facial material, whiteout or lighting failure in the prior recording.

## Validation already completed

- 672 ordinary GPU regression tests passed, zero failed; 56 ignored by default.
- The previously ignored native descriptor/page-table creation test passed.
- A new native sampler-library test passed on NVIDIA in four fresh processes:
  cold: made=1, loaded=0, sampler positions [0,1]; warm: made=0, loaded=1;
  reordered inventory: made=1, loaded=0, positions [1,0]; warm reordered:
  made=0, loaded=1. All 64 numeric colour/filter samples passed in each case
  (256 total), using SM 6.6 heap-indexed texture sampling and the production
  library/name/priming helpers. Unknown late samplers were ineligible.
- New unit checks cover failed/incomplete priming, cache-key order, slow-list
  removal, same-frame partial retries, overlapping versus unrelated completion
  ranges, reused addresses, journal overflow, read races and range saturation.

Test compilation used opt-level 0 for victory-gpu to bound compiler RAM; that
is not a performance benchmark. Native colour checks are offscreen numeric
readbacks, not a visual gameplay comparison.

## Build, runtime and next comparison

The separate production-optimized diagnostics candidate built successfully in
the evidence directory named by work/active-sampler-texture-batch.txt. That directory
holds the inherited diff, before/after source snapshots, this-batch patch, source
hashes, logs and build outcome. The regular executable is preserved/restored and
hash checked by the build wrapper. Do not launch gameplay automatically.

Normal HLE launch opens the native pipeline library. The existing offline warm
command still prepares only the driver's cache; this batch does not claim to
change that. New sampler-keyed native entries are created by normal runs and
can be reused by later runs. A first run can still have cold library misses.
No blanket shader-cache deletion or full retranslation is needed.

Use the preserved scene/save, 1080p, DLSS Balanced and frame generation off for
the next requested comparison. Leave the broad static-sampler override unset.
Compare the experimental texture flags off/on on this same candidate. Keep the
existing memory/pipeline admission guards. Record the entire visual test and
review the entire recording before claiming visual improvements. Measure native
cache loads versus makes, requested pipeline misses, texture update latency,
CPU preparation/copyback, frame-time tails and memory pressure.

The larger buffer-access-footprint work remains unimplemented. The renderer
still uses a stage-wide buffer-store decision followed by whole-view write
ranges. It needs per-binding proofs and conservative unknown-access fallbacks,
not unchecked trimming of the large heaps. This batch does not claim to solve
that cost or establish an FPS gain.

## Repository state

Origin and the NVIDIA fork were fetched successfully. The NVIDIA head remains
829188e969ffd2907e5867c5d9aca29bd91cb1b6. Origin is still a local source checkout,
not an identified public default branch. This integration checkout is 1,057
commits ahead and zero behind that local origin HEAD. Inherited uncommitted work
is preserved. No push, PR, merge or public-fork superiority claim was made.

Build result: 242.1 seconds; lowest available physical RAM 7583.9 MiB. Candidate SHA-256: `2FD644B68845A49C8C41DEA186C7E5EE1BCCD8F73EDF3FF606C081D38C1072D0`. The regular executable and all eight source/test snapshots matched their expected hashes after the build. The candidate passed its --version smoke check. No gameplay launch or FPS result.
