# Mid-tier roadmap, Track 0 and Track 1: results, November 29, 2026

RTX 4060 8 GB, Ryzen 5 5600, 16 GB RAM, Series S profile, 1080p output, DLSS Balanced, frame
generation off. Candidate `victory-sampler-texture.exe` SHA-256
`AEE67798244C7602CB75614B0B9B346F124776A53EB5EFE0A6C9225A97A37C7C` (built in
`work\midtier-track0-20261129-172157`). Run: `run-20261129-172855` in the same folder (recording
starts about 1.5 minutes after launch: a monitor path error, startup screens only;
`launch-info.json` of that run names the old runtime, the process path confirmed the new one).

## What was changed

- `crates/victory-gpu/src/pipeline.rs`: the `shader translated` log line carries `name=` (the
  title's own program name, first stage-prefixed identifier in the container; unit test added).
- `crates/victory-gpu/src/host.rs` (diagnostics builds): a `stutter:` line when a second holds a
  frame over twice its median or over 500 ms.
- `scripts/play.ps1`: `VICTORY_FILL_TITLE=2` in the `-Machine 4060` profile, not under `-Safe`.
  Opt out: `-More @{VICTORY_FILL_TITLE='0'}`.

## Track 1 outcome

| Item | Result |
|---|---|
| 1.1 `VICTORY_FILL_TITLE=2` as the profile default | Standing, A/B in the run: 219.8-224.4 ms on against 235.6-244.9 ms off (about -7 %), the same gain as before. Only item with an FPS effect |
| 1.2 write marking from the shader side | Deferred. In a typical second the CPU waited about 144 ms on flights but the frame is GPU-bound (GPU 140-220 ms, CPU preparing 40-60 ms); all waits together are worth at most 25-40 ms of a 225 ms frame, and the snapshot work 1.2 removes costs 18.6 ms on the CPU side, overlapped by the GPU. Not worth a 1,000-line translator change and a shader-cache rewarm now |
| 1.3 lists in the air | No change needed: `VICTORY_LATE_WAIT_LISTS` is already 256 |
| 1.4 descriptor-slot waits | No cost: `7169 tables asked, 0 refused, 0.0 ms` waiting for flights |

Estimate corrected: Track 1 as executed leaves the standing frame at about 225 ms (about 4.4 FPS),
not the 185-205 ms estimated before; that figure assumed 1.2.

## Memory (from the existing `copystat` lines of the confirm run)

15,983 MB private, 5,144 MB of it resident. The host's own parts: copies of title memory 1,915 MB,
host textures 2,046 MB, snapshots 31 MB, staging 53 MB, list scratch 87 MB: about 4-5 GB. The rest
is the title's own console memory (57,249 title textures without a host copy cover 19,113 MB of
title memory). So "private under 14 GiB" is not reachable by trimming host copies; the useful
targets are the resident hot set (capped at 5,197 MB) and hard faults.

## GPU time by pass (sampled every 8th submission, 527 sampled submissions over 1 ms)

Names resolved for 2,228 of 2,790 translated shaders (80 %), but 45 % of sampled GPU time sits in
shaders whose container carries no name (including `8f9eb68d0c6dd5cf` 9.7 %, `82a2ad6d07417d36`
8.9 %). Named, by share of sampled GPU time:

| Pass | Share |
|---|---|
| `CS_GenerateShadowMasks_Checkerboard_NoHair` | 5.6 % |
| `CS_ScreenProbes_EvaluateRayRequests_RayBinning` | 4.9 % (ray tracing is off) |
| `CS_Primary_GatherCopy` | 2.8 % |
| `VS_Blit` | 1.9 % |
| `CS_Primary_RegisterAllocationRequests` | 1.8 % |
| `CS_ScreenProbes_GenerateShaderBins` | 1.3 % |
| `CS_GenerateShadowMasks_HairOnly` | 1.0 % |
| `CS_ScreenProbes_TraceRays_RayBinning_BVH_Mixed_...` | 0.9 % |
| `CS_RaytraceVBuffer_RayBinning_...` | 0.6 % |

Ray-related named passes total 8.7 % of sampled GPU time while the ray-tracing builder is off. The
layer already leaves out `CS_RaytracingResolve` and `CS_ScreenProbes_ActivateRays` without BVH;
the ray-binning passes were still running. Opt-in trial: `VICTORY_RT_BINNING_SKIP=1`
(`crates/victory-gpu/src/pipeline/make.rs`, built in `work\midtier-track2a-...`).

## Stutter line

68 `stutter:` lines in the run, mostly "4 frames in the last second, one frame about twice the
median (535 ms against 267 ms)". Cause not yet identified (could be a present-interval alignment or
the profile's own sampling); not investigated further.

## Visual review

Contact sheets every 4 s of the whole recording (after the late start): no new defect from
`FILL_TITLE` as the default. The dark and orange-glowing hair, dark faces in profile and the
earlier defects remain.

## Limits

One scene, one run; walking phases not compared (draws/frame moved more than 5 %).
