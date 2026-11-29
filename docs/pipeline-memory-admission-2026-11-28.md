# Memory admission for speculative pipeline compilation

November 28, 2026. The guard-on gameplay trial still reached the low-RAM safeguard. No memory/FPS or visual improvement is established.

## Evidence and scope

The latest SSD retest was closed by its supervisor at 301.53 MiB available physical RAM, not by a recorded title exception. The existing residency policy entered pressure earlier at 3064 MiB physical free. Regular pipeline workers continued consuming the early/slow queues without consulting that policy. Startup priming had separate limits, which did not cover this path.

The last frame summary had 483 pending pipelines and 3580 MB of shared/nonlocal GPU memory in the last DXGI sample. Pending pipelines do not mean 483 active compilers. These counters overlap with process/system memory; do not add them. Driver compilation is an avoidable contributor, not a proven explanation for all memory growth.

## Change

- Use the existing residency hysteresis for NEW speculative claims: pause at physical free <=3 GiB OR commit headroom <=4 GiB; resume at physical free >=5 GiB AND commit headroom >=6 GiB.
- Share one memory sample across general workers for 250 ms. If Windows counters cannot be read, pause optional compilation.
- Preserve requested and screen work, protected head-map priority, and confirmed scene-input preparation. A deferred job stays EARLY and is not recorded as failed or completed. Demand promotion remains immediate and does not duplicate a claim.
- Timed condition-variable waits recheck memory even without another frame, new pipeline, or recovery notification. Idle workers without deferred work still sleep normally.
- Already-running driver calls finish normally. The guard neither cancels them nor frees already-created PSOs. It does not enforce a hard process-memory cap.
- Default on in the candidate; VICTORY_PIPELINE_MEMORY_GUARD=0 restores unrestricted background claiming for a controlled comparison.

Texture data, allocation ownership, shader semantics and game saves are unchanged by this patch. Shader coverage and rendering quality are not claimed to improve. Shared/nonlocal GPU backing still needs separate attribution if this does not sufficiently reduce pressure. Trade-off: a previously unused pipeline may reach its first draw before it is compiled under pressure, causing first-use delay; protected producers and normal demand promotion remain active.

## Validation

Native Windows victory-gpu pipeline tests: 52 passed, 1 ignored (the D3D12-device/pipeline-library/PC-DXC integration test); residency tests: 5 passed. The 22 make/admission tests are included in the 52, not additional tests. The test build used opt-level=0 ONLY for victory-gpu to reduce compiler memory; this is not a performance-test runtime. See the evidence directory for exact compiler arguments and the ignored test identity.

The optimized diagnostics runtime built successfully with the normal diag optimization settings and one Cargo job (266.8 seconds, minimum 6580.6 MiB physical RAM available during the build). The staged executable passed its --version smoke check. The regular executable was restored and its original SHA-256 verified. The build-validation stage did not launch the game. A later recorded trial is documented below and did not establish a fix for the RAM stop or a visual/FPS improvement.

The new binary also contains inherited source WIP; it is not a one-change binary relative to the older preserved executable. For a causal test, compare THIS SAME staged binary with VICTORY_PIPELINE_MEMORY_GUARD=0 versus =1, holding save, scene, camera, resolution, upscaler, frame generation and all other settings fixed. Keep the older preserved executable as the rollback/reference. Record and review the full visual verification before claiming quality or FPS results.

## Files

- crates/victory-gpu/src/pipeline/make.rs: queue admission, waiting and queue/concurrency tests.
- crates/victory-gpu/src/pipeline/make/admission.rs: shared timed memory gate and failure/recovery tests.
- crates/victory-gpu/src/residency.rs: visibility-only change to reuse the existing pressure thresholds.

Existing WIP was retained. This correction is local and has not been published.

## Recorded trial result — November 28, 22:39 Kyiv

The optimized guard-on candidate was tested from an independent copy of the prior checkpoint. The guard engaged (3040 MiB physical free, 6391 MiB commit headroom; 841 early and 641 slow entries). Despite this, physical memory continued falling, and the supervisor closed the run at 344.34 MiB free, about 96.8 seconds after launch. Peak private allocation was approximately 13.31 GiB. No native exception or GPU fault matched the log scan. This is a failed sufficiency test, not a verified fix for the observed stop.

All 179 recorded frames (89.5 seconds) were reviewed. Loading artwork was followed by a brief blown-out character/interior transition around 84.5 seconds and severe whiteout from about 85 seconds to the recording end. The two late frame reports were 0.3 and 1.2 FPS. No same-binary guard-off control was performed, so there is no causal FPS or memory comparison.

The pressure transition reported 1452 MiB live texture staging. This does not prove a leak or identify all RAM ownership; inspect live/in-flight versus idle staging and system/nonlocal GPU backing next. The old runtime remains preserved; do not automatically repeat the run or promote this as a crash fix.
