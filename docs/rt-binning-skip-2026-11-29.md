# Ray-binning skip trial (`VICTORY_RT_BINNING_SKIP=1`), November 29, 2026

RTX 4060 8 GB, Ryzen 5 5600, 16 GB RAM, Series S profile, 1080p, DLSS Balanced, frame generation
off, `VICTORY_AMBIENT=0.8`, ray-tracing builder off. Candidate `victory-sampler-texture.exe` SHA-256
`BB1167B89FA1F8049C20861C334F433500F0CDFABFE21FC28071A0941F7A99EE`
(`work\midtier-track2a-20261129-173801`; 681 tests passed; control hash preserved). Run:
`run-20261129-174349` in that folder, recorded from game start (10 files, full session). Baseline:
`work\midtier-track0-20261129-172157\run-20261129-172855` (same settings, switch off).

## Change

`crates/victory-gpu/src/pipeline/make.rs`: with the builder off and `VICTORY_RT_BINNING_SKIP=1`, the
three ray-binning programs (`CS_ScreenProbes_EvaluateRayRequests_RayBinning`,
`CS_ScreenProbes_TraceRays_RayBinning`, `CS_RaytraceVBuffer_RayBinning`) are left out, found by the
name in their container. Opt-in, default off. Not in `scripts/play.ps1`.

## Result

| Standing phases (same scene, draws within 1 % of baseline) | Skip run | Baseline run |
|---|---|---|
| FILL_TITLE off, median ms (p8, p10) | 231.4, 231.1 | 244.9, 238.7 |
| FILL_TITLE on, median ms (p9, p11) | 213.4, 215.7 | 224.4, 222.2 |

About 3-5 % lower with both settings of the A/B switch. Profile: ray-binning passes were 6.2 % of
sampled GPU time in the baseline and 0.1 % with the skip. One run each, so the gain is of the order
of run-to-run variation (about 2-3 %): treated as small and unconfirmed. Later phases (walking, draws
per frame moved more than 5 %) not compared. Private memory unchanged (15.5-16.2 GiB).

## Visual review (contact sheets every 6 s of the whole recording)

Opening cards, title art, prologue and cell scene all lit; no black interiors, no new defect against
the baseline. Orange-golden hair at the window and the dark profile faces are still there (they were
before). Coarse sampling: a short flicker would not show.

## Trade-off

Cost: none visible, the passes only fed ray-traced light, which is already absent without the
builder. Gain: small. Not promoted to the profile; needs one more matched run.
