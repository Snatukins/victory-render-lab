# Asynchronous GPU profiling and texture residency: November 28, 2026

Target: RTX 4060 8 GB, Ryzen 5 5600, 16 GB RAM. This batch adds diagnostics
for identifying a large frame-time cost. It does not establish a gameplay
FPS gain, a rendering fix or a crash fix. The game stayed closed throughout
the batch. The native tests submit offscreen copies and queries only.

## Changes

`crates/victory-gpu/src/host/gpu_profile.rs` implements an optional sampled
timestamp profiler. Unlike the legacy `VICTORY_GPU_TIMING` mode, it does not
split submissions into individual lists, disable asynchronous submission,
insert a new queue signal, or wait for a GPU event. It reads query results
only after the existing fence covering the latest execution has completed.

The default sample selects one in 32 command-list recordings, with at most
128 marker intervals per selected recording. These are recordings, not
frames: a closed list can execute repeatedly. Marker labels identify draws,
dispatches, copies and indirect argument clamps. Labels are generated only
when required by a selected marker or another enabled diagnostic.

The profiler owns at most 64 live query contexts. Its output channel is
bounded to 64 samples, and JSONL output stops at 64 MiB per process while
text summaries continue. Collection uses the existing submission mutex and
the latest queued fence. Every new execution invalidates prior readiness
before the native queue call, including submission error paths. Repeated
executions before collection are coalesced and counted. This prevents reading
a buffer while another execution overwrites it. Formatting and disk output
run on a background worker outside that mutex.

The batch also corrects a timing flag bug: merely defining
`VICTORY_GPU_TIMING=0` previously disabled asynchronous submission. Diagnostics
builds now check whether timing is actually enabled. Builds without the
diagnostics feature ignore this unsupported diagnostic setting when choosing
their asynchronous submission policy.

## Settings

Normal launcher profiles leave the new profiler off. To prepare settings for
a later diagnostic run, use the diagnostics executable and `-ShowSettings`:

```powershell
.\scripts\play.ps1 -Exe 'D:\your-game\game.exe' -Machine 4060 `
    -Build diag -Performance addons -GpuProfile -ShowSettings
```

`-ShowSettings` exits before shader warm-up, pipeline warm-up and game launch.
The `current` and `addons` performance choices retain their existing meaning.

| Launcher parameter | Environment setting | Default and bounds |
| --- | --- | --- |
| `-GpuProfile` | `VICTORY_GPU_PROFILE` | Off unless requested |
| `-GpuProfileEvery` | `VICTORY_GPU_PROFILE_EVERY` | 32; 1–4096 recordings |
| `-GpuProfileCommands` | `VICTORY_GPU_PROFILE_COMMANDS` | 128; 16–512 intervals |
| `-GpuProfileSkip` | `VICTORY_GPU_PROFILE_SKIP` | 0; skip 0–8192 leading markers |
| `-GpuProfileDir` | `VICTORY_GPU_PROFILE_DIR` | Checkout's `work/gpu-profiles` |

The runtime can report to the text log without an output directory. The
launcher supplies one for JSONL. It rejects enabled sampled and legacy timing
together, and rejects sampled profiling with `-Build release`, including
settings supplied through `-More`. `-More` applies last.

Larger sample windows cost more. Begin with the defaults and use the skip
offset to inspect later markers if a recording is clipped. Clipped and
skipped marker counts are retained in the JSON metadata. Query allocation or
output-queue exhaustion skips diagnostic samples rather than delaying the
rendering queue.

## Reading the output

Rows of type `gpu_intervals` contain a recording identifier, covering fence,
marker counts, coalesced execution count and intervals in milliseconds. Each
interval is named `after_marker`: it includes work between adjacent marker
timestamps, potentially including helper commands, resource transitions and
state changes. It is not a measurement of an isolated shader instruction
sequence. The final bounded interval ends before the first omitted marker's
command, so a clipped recording does not attribute its entire tail to one
draw.

The worker logs the eight longest intervals in each collected batch. Samples
are not exhaustive or weighted by every execution. Do not sum them into a
frame time or compare them as rendered FPS. Sampling itself has overhead and
needs a matched unprofiled control for any performance claim. CPU submission
preparation still requires its own measurements.

Rows of type `snapshot_planning` identify the title address, allocation size
and requested unique snapshot coverage for large buffers. This counter runs
at the existing snapshot-planning site in `Shadow::writing`, without taking
an extra snapshot. It includes buffers at least 1 MiB long, retains at most
128 keys in each of 16 shards, and reports the 16 largest totals each second.
These are planned bytes, not CPU copy durations or necessarily bytes copied:
kept snapshots can suppress subsequent work. Address reuse and bounded
sampling also limit interpretation.

## Texture-streaming audit

The 4060 launcher already enables `VICTORY_LEVELS_ON_DEMAND=1`.
`tiles.rs` uses reserved textures for eligible placed 2D resources and maps
their VRAM mip by mip according to title residency. The path checks for
tiled-resource tier 2 or later and retains the ordinary allocation path when
it is unsupported or a texture is ineligible. This is not a claim that every
texture in the game uses sparse residency.

`resource.rs::held_only()` defaults on and follows the first mip shown by the
title's resource views. The tiled path can reclaim more detailed standard
mips after they remain unheld for three seconds, excluding levels still
held, claimed, GPU-written or reachable by the current view. Freed tiles are
retired safely before reuse. These mechanisms were already present; this
batch does not claim credit for implementing them.

No new camera-distance texture discard or geometry culling was added. A
distant resource may still be read by a reflection, shadow, history or other
pass. Changing title residency without tracking those uses can create black
textures or missing geometry. The next investigation should distinguish
requested-but-not-resident textures from failed uploads, missing shader
outputs and frame-time stalls before changing streaming policy.

## Validation and evidence

Evidence is in the sibling `async-profile-20261128-185647` directory.

- Final diagnostics GPU suites: **631 passed, zero failures, 50 ignored**,
  separately under current and addon switches. Optional ignored benchmarks
  and specialist tests were not silently counted as passes.
- Five focused profiler tests passed. Native WARP and RTX 4060 tests cover
  bounded markers, copied output, incomplete/device-removal fence refusal,
  repeated command-list execution and reporting an execution only once.
- A subprocess test enables sampled profiling alongside legacy timing `0`
  and DRED faults-only mode. It verifies both real synchronous and
  asynchronous host submission hooks and background JSONL delivery, while
  DRED command-note capture stays off.
- The asynchronous timing-policy regression test passed.
- `cargo check -p victory-gpu --profile diag --no-default-features` passed.
- Eight launcher cases and the prepared diagnostic wrapper's settings-only
  run passed. Two PowerShell files parsed successfully. Eleven starting save
  files were copied to a separate diagnostic directory and their SHA-256
  hashes matched the preserved comparison source.

`diagnose-async.ps1` in that evidence directory defaults to a settings-only
dry run. It keeps GPU BCPack and the unvalidated mapped-buffer import prototype
disabled, in-process priming off, disk pipeline warm-up on, the same existing
disk shader cache, and Series S/DLSS Balanced comparison settings. It requires
an explicit `-Launch` for a later run. Follow `AGENTS.md` by recording and
reviewing any visual verification from start to finish. No new gameplay
recording or visual improvement is claimed here.

No shader translation semantics changed, so this batch does not invalidate or
request rebuilding the existing translated shader cache. Binary hashes and
the application build result are recorded in the evidence validation manifest.

The final fetch still reports the integration branch 1,057 commits ahead of
and zero behind the local origin HEAD. Origin is another detached local
checkout, not an identified public GitHub default branch. Existing WIP remains
preserved and uncommitted. Public comparison, a PR and publication remain
pending identification of the intended public remote; no push occurred.
