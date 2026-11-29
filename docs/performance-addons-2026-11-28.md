# Opt-in performance addons: November 28, 2026

Target: RTX 4060 8 GB, Ryzen 5 5600, 16 GB RAM. No gameplay launch was
performed to validate this package. The control executable and original saves
are retained outside the checkout in `../memory-fallback-batch-20261128-172442`.
Existing uncommitted work was preserved before these changes.

## Switchable package

`scripts/play.ps1 -Performance current` is the default. `-Performance addons`
enables the candidates below. `-More` applies last, so each can be disabled
independently. Direct execution also keeps the new allocation paths off unless
explicitly requested. Neither profile changes the title shader translator.

| Setting | current | addons | Purpose |
| --- | --- | --- | --- |
| `VICTORY_CARD_FALLBACK_INPLACE` | 0 | 1 | Retry eligible title memory in place after a GPU-local allocation is refused. |
| `VICTORY_LOOSE_ALLOC_OUTSIDE_LOCK` | 0 | 1 | Keep independent fallback resource allocation outside the global window-table write lock. |
| `VICTORY_TEXTURE_PASS_SINGLE` | 0 | 1 | Enable the existing optional coalescing of speculative texture passes. |
| `VICTORY_CARD_BUFFERS_MIN_KB` (4060) | existing automatic threshold | 64 | Consider smaller buffers for the existing bounded GPU-local buffer budget. |
| `VICTORY_BCPACK_GPU` | 0 | 0 | CPU decoding remains the performance default. |

The 4060 title-buffer budget remains 256 MiB. The smaller-buffer threshold is
an unmeasured placement candidate, not evidence of faster gameplay. Compare it
independently if the complete bundle regresses. The existing render resolution,
DLSS quality, frame generation and scene must match in both profiles.

The memory fallback retains renderer-port priority, successful GPU-local
allocations, normal small-buffer placement, and explicit forced-copy behavior.
A reservation guard now releases a GPU allocation and its charged budget when
subsequent CPU staging allocation fails. This error-path correction is active
in both profiles.

The allocation change preserves the locked imported-memory transaction. If
opening title memory fails, independent backing uses the existing per-key
creation ticket and publish-time recheck. Parallel requests for one key reuse
the winner; different keys can proceed while an allocation waits on the driver.
Tests cover both imported-memory and ordinary fallback paths.

## Experimental GPU BCPack

The new compute backend handles bounded BC4 and BC5 streams only: integer rANS
lanes, fragments/resets, dictionary/history references and BC block output.
BC1, BC3, BC6 and BC7 retain the CPU path. Input is limited to 64 KiB and output
to 16 KiB per request. Unsupported, busy, rejected or failed work falls back to
CPU; unsuccessful compute work never publishes partial caller output. A timed
out context is disabled and its in-flight resources retained.

- `-GpuBcpack off`: default; uses CPU.
- `-GpuBcpack verify`: compute plus a byte-for-byte CPU comparison before output
  is published. A mismatch disables that compute context.
- `-GpuBcpack on`: explicitly selects the experimental backend for eligible
  requests. This is **not recommended for performance on the tested 4060**.

WARP and RTX 4060 offline comparisons passed, including dictionary/history
boundaries, short/long reset fragments, truncated valid streams and garbage.
The shader compiles with warnings treated as errors. The current reference
backend uses one compute thread per request and requires upload plus CPU
readback. It is a correctness foundation, not a demonstrated fast decoder.

RTX 4060 medians of eleven interleaved trials, 512 BC blocks per request:

| Format | CPU decode | GPU including upload, dispatch and readback |
| --- | ---: | ---: |
| BC4 | 0.048 ms | 2.354 ms |
| BC5 | 0.085 ms | 4.443 ms |

Enabling this implementation would add cost in that benchmark. A faster design
needs batched independent requests and/or a GPU-resident consumer path to avoid
serial work and readback; enabling a GPU label alone is not an optimization.

The hardware audit reported an RTX 4060 with 32-lane waves, non-UMA memory and
`GPUUploadHeapSupported=false`. No unsupported GPU-upload heap is forced and
no driver or firmware setting was changed.

## Preparing a fair later comparison

`-ShowSettings` prints resolved settings and exits before cache warmup or game
execution. `-Runtime <path>` can select the preserved control binary without
replacing the new executable. Both options are independent of the bundle.

```powershell
.\scripts\play.ps1 -Exe $game -Machine 4060 -Console series-s -Dlss balanced -Performance current -ShowSettings
.\scripts\play.ps1 -Exe $game -Machine 4060 -Console series-s -Dlss balanced -Performance addons -ShowSettings
```

For later gameplay, use the same warmed disk cache, restore the same starting
save into independent data directories, record both runs, and match scene,
camera, resolution, DLSS mode and frame generation. Test one addon at a time
if the bundle changes frame times or image quality. Do not use `VICTORY_GPU_TIMING=1`
in only one side: that diagnostics option changes asynchronous submission.
In-process pipeline priming remains opt-in because its retained-memory cost
was not justified on this 16 GB host. Do not delete the existing shader cache.

## Evidence and limits

Evidence directory: `../memory-fallback-batch-20261128-172442`.
`victory-before.exe` has SHA-256
`D3F6CA6F3A2F2BBCAF37606C05B6EBDF2370AC12584B9A6D5A138887471863A9`.

The prior 180-second diagnostic recording contains 304 captured frames. All
frames were reviewed through four contact sheets. Approximate visible changes:
0-11.5 s loading/scene transitions; 11.5-57.5 s the interior cutscene;
57.5-65 s a white transition and prologue overlay; 65-179.5 s the interior
character/camera sequence. This is pre-change evidence, not an addon comparison.
The user closed that run; exit code 0 is not crash evidence.

Windows refused the WPR CPU/hard-fault recording policy. The fallback process
fault counter combines soft and hard faults; system page-input counters cannot
attribute disk paging specifically to this process. Command-level GPU timing
was also incomplete because DRED faults-only mode omitted command notes.
These measurements do not establish an in-game FPS gain or identify one cause
for every stall. No gameplay or new visual verification is claimed here.

The configured origin is another local checkout with detached HEAD, not the
user's public GitHub repository. Fetch completed; public default-branch sync,
a reviewable PR and publication remain pending identification of that remote.

## Offline validation

- Complete diagnostics GPU suite with the addon allocation and texture-pass
  flags enabled: **611 passed, 0 failed, 48 ignored**.
- Formats suite, including existing independent CPU decoder oracle tests:
  **51 passed, 0 failed, 7 ignored**.
- DirectStorage filtered suite: **19 passed, 0 failed, 1 ignored**.
- RTX 4060 BC4/BC5 correctness/transfer benchmark and hardware memory audit:
  both passed separately (they remain ignored in routine full-suite runs).
- The first optimized GPU-suite build failed the diagnostic stack-name
  assertion. A test-only `#[inline(never)]` keeps its asserted frame visible;
  the complete suite then passed. Wait ordering assertions were retained.
- Both launcher profiles pass dry-run comparison with exactly the four
  intentional setting differences above; GPU BCPack stays off in both.
- The evidence folder contains `compare-current.ps1` and `compare-addons.ps1`,
  independent byte-identical starting saves and preserved binary paths. Both
  scripts default to printing settings. They do not launch unless explicitly
  called with `-Launch`. No game was launched while preparing them.

The diagnostics app build succeeded. Both preserved binaries pass `--version`.
The new binary SHA-256 is
`CDF662AB79E2715A88EA679745AA413C0D57C8EFD633C648D1DD5BEA3894AC58`. The old binary hash was rechecked unchanged.
The final fetch of the local origin HEAD showed this integration branch ahead
by 1,057 commits and behind by zero; this is not a comparison with a public
GitHub default branch. Working changes remain uncommitted and no push occurred.

## Subsequent extension

The newer trial profile and binary extend this initial package with recording
range coverage, barrier batching/compaction and preparation scheduling. See
`coherency-addons-2026-11-28.md` for the new checks and limitations. The binary
and hashes above describe this first package; its evidence remains preserved.
