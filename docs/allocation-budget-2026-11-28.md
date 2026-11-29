# Optional allocation budget and bounded backing reuse

November 28, 2026. Implemented and native-tested; no gameplay result for this batch yet.

## Why these changes

The previous guard-on game test stopped at 344.34 MiB free physical RAM. Its final memory report showed 170 MiB live texture staging, down from 1452 MiB at pressure entry. Staging was not permanently stuck at 1.4 GiB. The report also showed 2123 MiB of window backings over 1199 MiB of guest address ranges. The 924 MiB overlap is an upper bound on duplicated address coverage, not proof that all of it can safely be removed. Strict view alignment, root/unsized ranges and in-flight ownership constrain sharing.

The existing optional-growth check consulted commit only, and new staging allocations passed zero bytes. The window holder lookup also deliberately ignored backings starting in an earlier 4 MiB cell, even when the request permitted any covering buffer.

## Allocation fix: enabled by default in the new build

- New 64 MiB staging blocks charge 64 MiB; individual fallback uploads charge their actual footprint size.
- Optional allocations leave at least 2 GiB physical free and 1 GiB commit headroom after their byte charge. Existing bake thresholds remain available; required/table-bound/bake upload paths retain their prior bypass of speculative growth admission.
- One lock shares charges against each 32 ms OS snapshot. Concurrent workers cannot each spend the entire same reported free allowance. A zero-byte ahead-upload preflight spends nothing; actual creation checks again with its size.
- Missing counters defer optional growth. A failed allocation conservatively retains its charge until a fresh sample. Existing allocation-failure backoff remains in force.
- Reuse of already committed pool ranges happens before the growth callback and remains usable during refusal/backoff. Deferred speculative work uses the existing retry mechanism.
- VICTORY_OPTIONAL_GROWTH_BUDGET=0 restores the legacy commit-only growth policy, including zero-byte staging checks, for a same-binary comparison.

This is a soft admission policy for new optional buffers, not a hard cap on the game's total memory. It cannot stop unrelated or required allocations, cancel driver allocations already running, or guarantee that OS/driver accounting has caught up at the next sample. Smaller optional growth can delay texture prefetch or reduce optional GPU mirrors, so gameplay stutter/quality must be checked.

## Backing reuse: opt-in, separate experiment

VICTORY_WINDOW_CROSS_CELL_REUSE=1 lets a request already allowed to use any holder reuse a fully containing existing backing from an earlier cell. Normal same-cell choices still win. The search examines at most 32 earlier keys, avoiding an unbounded table scan on recording threads. A miss falls back to the normal allocation path.

The original Shadow, buffer, refresh tracking and GPU address are retained. No live descriptors are rebound and no allocations are forcibly freed. Strict requests, unsized/root ranges, partial overlaps and requests with the switch off keep their previous behavior. New queries may keep an existing large backing referenced longer; reduced peak RAM is not assumed merely because a new allocation was avoided.

Default is off until a recorded same-binary gameplay comparison verifies it. It is not claimed to remove the full 924 MiB overlap or fix the whiteout.

## Diagnostics

Memory reports now include optional byte grants and refusal attempts since process start. These are cumulative activity counters, not live RAM. Cross-cell hit counts are lookup reuse events, not unique buffers or saved bytes. They must not be added to process/system memory counters.

## Validation completed

- 12 residency/growth tests, including true allocation sizes, both reserve thresholds, cache sampling, refusal/recovery and simultaneous claims.
- 11 pool tests, including reuse of committed ranges during refused growth/backoff.
- 14 window-policy tests, including bounded full-coverage lookup.
- 2 explicitly selected native D3D12 tests: allocation identity/offsets, byte-exact GPU readback after guest writes, and separate backing for control/strict/unsized/partial cases. These require a device and assert its presence; they do not silently skip without one.
- 7 existing allocation/concurrency/GPU-readback regression tests.
- 52 pipeline regression tests. One device/pipeline-library/PC-DXC integration test remains unexecuted.

98 distinct tests passed. The two new GPU tests are ignored in ordinary unit-test discovery but were explicitly run and passed, so do not count them as unexecuted. The test build overrides victory-gpu optimization only to reduce compiler memory. The optimized diagnostics application built successfully with normal diag settings and one Cargo job in 261.8 seconds. Minimum physical RAM available during the build was 5395.4 MiB. The staged executable passed --version, and the prior regular executable was restored and hash-verified. No game was launched for this batch.

## Next recorded trial

Keep save, scene/camera, output, upscaler, frame generation and other flags unchanged. First compare the SAME staged executable with allocation budget 0 versus 1, cross-cell reuse fixed at 0 and the earlier pipeline memory guard fixed at 1. Then test cross-cell reuse separately if memory/visual results justify it. Preserve and fully review the visual recording. Do not combine these into a claim of measured FPS/RAM improvement before a game trial.

The protected old executable remains the rollback reference; the new build also includes inherited WIP, so old-versus-new binaries are not a clean one-variable comparison. No game launch is authorized by these notes themselves. Local origin points to another checkout, not an identified public GitHub target; no publication is claimed.
