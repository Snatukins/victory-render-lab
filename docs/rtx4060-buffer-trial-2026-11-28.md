# RTX 4060 buffer-placement trial — November 28, 2026

## Result: rejected after test

The 21:35 Kyiv trial was stopped by the RAM supervisor at 21:36:38 on
November 28, 2026. Only 5.30 MiB physical RAM remained; the last process
sample showed 15.94 GiB private memory. The captured log contains no GPU
removal or CPU exception before the supervisor stop. The recording's 173
frames (86.5 seconds at 2 fps) were reviewed: the brief 3D transition shows
severe whiteout and ghosted facial detail, consistent with the user's report.
It is not a same-scene visual comparison against the old control.

This configuration is rejected. `-Launch` for `threshold` and `vram` is
suspended in the wrapper; settings-only inspection remains available.
The normal launcher and 16 MiB / 256 MiB control policy remain unchanged.
No game is relaunched as part of retirement.

The change did reduce the reported CPU write-scan volume, but CPU backing
memory still grew and hundreds of pipelines remained in creation. Neither
the visual failure nor memory growth is attributed solely to one setting
from this short, incomplete startup/world-load run. The earlier sections
below document the original hypothesis, not an active recommendation.

The runtime explicitly logged `card memory the CPU maps supported=false`.
The configured mapped-VRAM window path was therefore unavailable; the
shared-memory fallback still mattered. This result does not establish the
OS/driver/firmware reason for the missing capability.

## Larger performance hypothesis

The 4060 profile inherits the small-memory laptop buffer limits. In the
preserved control run the runtime reported a minimum GPU-local title-buffer
size of 16 MiB and a 256 MiB pool. The final memory report showed 4,247 MiB
local usage against a 7,189 MiB local budget and 3,994 MiB nonlocal/shared
usage. CPU-side shader-write checks frequently covered about 100–175 MiB
per frame. These are different counters, not additive frame-time costs.

This supports an isolated placement experiment: admit buffers from 1 MiB
and allow a 1 GiB pool. The goal is less shader traffic through CPU-backed
memory and less CPU-side write scanning. It uses existing renderer paths;
no new backend, driver API or shader approximation has been added.

The reported budget headroom is not all freely spendable. Render targets,
texture reservations, CPU RAM and system commit also affect admission.
The threshold changes the preference between a GPU-local copy and an
in-place opening, so a failed GPU allocation can increase CPU staging
memory. More buffer residency can also leave less room for textures.
Neither a frame-rate gain nor a visual improvement is established yet.

## Evidence from the sampled GPU profile

11,418 recorded intervals were analyzed. Two recurring compute programs
were associated with long after-marker intervals:

| Shader | Samples | Median sampled interval | Maximum |
|---|---:|---:|---:|
| `8f9eb68d0c6dd5cf` | 11 | 8.757 ms | 18.046 ms |
| `82a2ad6d07417d36` | 6 | 12.330 ms | 19.478 ms |

These include intervening helper/state work. They are not isolated shader
execution times, exhaustive sampling, execution-weighted costs or full-frame
totals. They must not be summed or converted into a predicted FPS gain.

Those two programs and `dd24ff46af3ae6ee` / `cb6adcc6da2613ff` were extracted
from the local pipeline book. All four have native Wave32 programs and
passed offline DXIL translation/validation. No D3D12 pipelines were created
and no GPU execution was performed. More Wave64 coverage alone therefore
cannot explain the costs of these particular programs.

The raw graphics-heap import is a separate path and stays unchanged by this
trial. Bindless write coherence is another separate question: `picked.rs`
documents writes by `82a2ad6d07417d36` through dynamically selected views.
Do not assume that admitting more GPU buffers fixes lighting or textures.

## Prepared controlled cases

`scripts/buffer-trial.ps1` is **settings-only by default**. It requires an
explicit executable/runtime and `-Launch` to start anything. For example,
with cache/data/DLSS paths already configured:

```powershell
.\scripts\buffer-trial.ps1 -Exe $GameExe -Runtime $PinnedRuntime -Case vram
```

The comparison cases change one setting at each step:

| Case | Minimum buffer size | Pool cap |
|---|---:|---:|
| control | 16 MiB | 256 MiB |
| threshold | 1 MiB | 256 MiB |
| vram | 1 MiB | 1,024 MiB |

Series S, 1080p output, DLSS Balanced, worker counts, disk pipeline warm-up
and working-set ceiling are unchanged. In-process pipeline priming, sampled
GPU profiling, GPU BCPack, the failed refresh experiment and all other addon
switches remain off. The deferred-vector reuse candidate is also off.

The wrapper deliberately does not define `VICTORY_GPU_TIMING`, even as `0`:
older control runtimes interpret its presence as serial timing. `play.ps1`
clears inherited values before launching. GPU timing is not mixed into the
performance comparison.

All three cases passed settings-only validation, including checks that
adjacent cases differ by exactly one resolved setting. The prepared local
cases pin the same pre-addon runtime by SHA-256 and have independent copies
of the same 11 starting save files with matching hashes. These are existing
comparison saves, not a new-game reset. No default launcher setting or main
runtime executable was changed.

A launch preflight refuses a second running runtime and requires at least
4 GiB free physical RAM for this optional trial. This is not an OOM guarantee.
The trial remains unlaunched while the user needs RAM for video playback.

## Remaining gate

Record every visual comparison from start to finish and review the entire
recording per AGENTS.md. Hold the starting save, scene, camera, resolution,
DLSS and frame generation fixed. Separate startup/warm-up from the scene
measurement. Measure CPU preparation, reset/descriptor costs, actual rendered
frame times/stutters, card-buffer placement/refusals, CPU write-scan bytes,
private/resident RAM, system commit and local/nonlocal GPU usage. Watch for
missing textures, new temporal artifacts, device removal and failed uploads.
System-wide paging counters do not by themselves attribute faults to the game.

Retain a setting only after a repeatable benefit without a material rendering,
stability or memory regression. If the trial fails, the next investigation
is the specific hot buffers' allocation/refusal and write-coherence paths;
increasing every budget together would conceal that information.

Detailed evidence is in the batch referenced by `work/active-gpu-hotspots.txt`.
Extracted game shader containers are private local evidence outside the source
checkout and must not be included in a public source patch.
