# Shared-buffer dependencies and offline pipeline preparation

November 29, 2026. Local candidate; gameplay improvement is not yet established.

## Latest run

The user closed the 23:49 Kyiv visible retry manually. The log records a window-close request at 22:03:09 UTC (00:03:09 Kyiv). Do not classify it using older supervisor-ended runs. The reported symptoms are buggy texture loading, changing skin colour and severe lag. This investigation has not visually reviewed that recording, so those are user reports rather than an independent visual finding.

The final summary reports 2.7 FPS / 375.1 ms per frame. Its recording-thread pipeline waits sum to 496.7 ms per frame across threads; that overlaps other work and must not be added to the frame time. The head blend-shape map was ready at its first dispatch. Texture rechecks also found changes after upload without a corresponding notification. These observations do not identify a single cause for all symptoms.

## Direct shared-buffer write tracking

An imported buffer's `Shadow::gpu_writes` returned before recording its GPU writes. Such a buffer needs neither a snapshot nor copyback, but a later CPU copy, scratch-upload fill or texture-staging fill can still read it before the GPU finishes. Address sharing does not establish completion.

The candidate records those declared ranges separately from mirrored-buffer writes. The ranges participate in flight dependencies and submission-joining checks, and the list retains the imported owner through retirement. Existing bounds clipping and declaration deduplication remain. They never enter snapshot, dirty-diff or copyback work. Reset drops the old ranges and owners.

This addresses the declared CPU copy/upload dependency only. It does not make arbitrary title CPU accesses observable, detect missing bindless write declarations, or invalidate every overlapping mirrored buffer and texture alias. It is a correctness candidate for the material-data investigation, not a demonstrated skin-colour or FPS fix. Additional correct waits may expose a cost that the old race concealed.

## Preparation before gameplay

`scripts/play.ps1 -PrepareOnly` translates source shaders as needed, prepares recorded pipelines, and exits before the title-execution command. Its default scope is `known`; normal play keeps the narrower `used` scope. `-WarmScope`, `-WarmLimit`, `-WarmJobs` and `-ShaderJobs` allow a bounded offline pass. A preparation failure is returned to the caller without launching the title.

On a host with at most 20 GiB physical RAM (or unknown RAM), offline preparation defaults to one pipeline process and two shader workers. Pipeline workers use batches of eight instead of forty. Before each new worker, the warm parent checks for at least 3 GiB free physical RAM and 4 GiB commit headroom. Unknown counters defer work. `VICTORY_WARM_FREE_MB` and `VICTORY_WARM_COMMIT_MB` can select reserves of 1-16 GiB.

Already-running batches finish; this is cooperative admission, not a hard memory cap or a reservation against other applications. Memory deferral never completes or quarantines a recipe. Successful results continue to use the existing version/driver-fingerprinted disk journal; they survive restart. Shader translations retain their existing versioned disk cache. No shader semantics changed, so this patch itself does not invalidate translations.

The inspected cache has 88,558 recorded recipes, 2,603 previously requested pipeline keys and 2,597 successful warm-journal entries. These counts describe different things and are not a count of ready GPU objects. Many recorded recipes may never be used in the next scene. A completion journal records a successful earlier compile, not a guarantee against later driver-cache eviction. A new scene may introduce new combinations. Runtime still must create live objects, and the NVIDIA static-sampler path deliberately limits cross-process library reuse for correctness. Prewarming is not a guarantee of zero in-game pipeline work.

Full in-memory priming remains optional. An earlier trial retained approximately 616 MiB for two pipelines, so retaining every recipe is not an appropriate default for 16 GiB RAM. The new prepare-only pass does not retain all those objects in the game process.

## Validation and evidence

The evidence directory is the sibling `coherence-prewarm-20261129`. It preserves this turn's input files, latest-run classification, exact test logs and the runtime build harness. The native imported-memory test explicitly requires a D3D12 device and was run separately; it checks dependency ranges, duplicate declarations, bounds clipping, joining, upload fills, unrelated reads, reset, absence of snapshot/copyback state, and byte-exact GPU writes with neighbouring bytes intact.

Fifteen warm-up tests and four preparation-script cases have passed. The script cases use a non-executable game fixture and verify known/used scope, worker arguments, limit arguments, shader failure and warm failure; none reaches title execution. A broad GPU test pass without debug information had 653 passes, 53 ignored tests and one symbolized wait-site assertion failure. The assertion also failed in isolation under that build, while the preserved earlier test binary passed it. The rerun with line-table debug information passed 654 tests, zero failed and 53 were ignored by default. The imported-memory test was then explicitly rerun on that final test binary and passed, so 52 optional tests remain unexecuted. This resolves the symbolized assertion in the validation configuration; no unrelated profiler code was changed.

The optimized diagnostics build passed with normal production optimization and one Cargo job in 276.8 seconds. Minimum available physical memory during that build was 3934.8 MiB. The staged executable passed its version check; the original regular executable was restored and hash-verified. Candidate SHA-256: `3845F115054B91427BDF6CEFF8C1A700BB23230A6AC70FDB1B3CE9612B97EEFB`.

The actual prepare-only pass confirmed the shader translations were already current. It attempted 256 recipes in 55 seconds: 255 produced host pipelines, one did not, and no worker crashed. The current-fingerprint success journal grew from 2,597 to 2,852 entries. Of the new successes, 0 were previously requested recipes; the others expand coverage of the recorded book without proving they are needed in the next scene.

The one failure is a previously requested compute recipe `5d494e16e8eaa906f2ff0dfd6a4e9be5`, shader `6871d6e4b3ac9a10`. A separate diagnostic reproduced the translation refusal: no wave32 lowering exists for that wave64 program. It is not recorded as successfully warmed. More cache scanning alone cannot repair that missing lowering. Its private container/disassembly are retained only in the local evidence and must not be published with source contributions.

The final fetch compared against the local origin HEAD: 1,057 commits ahead and zero behind. Origin remains the sibling source checkout, not an identified public GitHub default branch; no merge or publication occurred. No game launch or visual result is authorized by this note. Keep the old runtime and matching save/settings for any later recorded comparison. Existing WIP is preserved and publication is not implied.
