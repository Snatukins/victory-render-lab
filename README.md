<div align="center">

<img src="docs/progress/banner.svg" alt="VIctory Render Lab: Xbox Series rendering for PCs with older CPUs and modest NVIDIA GPUs" width="840">

![World visible](https://img.shields.io/badge/world-visible-brightgreen)
![Performance experimental](https://img.shields.io/badge/performance-experimental-orange)
![Windows D3D12](https://img.shields.io/badge/Windows-Direct3D%2012-blue)
![GPLv3](https://img.shields.io/badge/license-GPLv3-purple)

[Why this exists](#why-this-exists) · [Progress](#progress) · [Roadmap](#roadmap) · [Setup](#getting-started) · [Credits](#credits)

</div>

## Why this exists

When an Xbox game runs through VIctory on a PC, the compatibility layer translates the game's graphics instructions into work Windows and the graphics card can run. Vice-Tay gave us a renderer that could already draw the opening, with a major benchmark on an RTX 4090. We used that foundation to tackle a different problem: getting a visible, responsive game on PCs with less room to spare.

**Our first test target is the RTX 4060. Our broader goal is to make the renderer practical on older CPUs and more modest NVIDIA hardware.** A slower CPU has less time to prepare each frame. A smaller graphics card has less memory for textures and buffers. When the renderer copies those assets back and forth or prepares shaders during a scene, the result can be long pauses, missing visuals, and audio that continues while the picture barely moves.

This branch matters because a renderer that works on high-end hardware is only the starting point for those players. Our local milestone is a lit story scene with characters and scenery visible. The next milestone is keeping that image intact while making each frame substantially cheaper.

## Progress

<p align="center"><img src="docs/progress/frame-time.svg" alt="Standing frame time by change" width="640"></p>

| Check | Progress | Evidence |
| :--- | :--- | :--- |
| **Opening milestones** | ![Opening milestones, 80%](docs/progress/opening.svg) | Boot, title cards, a visible character and a lit scene observed in every recorded run. Repeatable completion at the performance target is open. |
| **World speed** | ![World speed, 31.8% of target](docs/progress/world-speed.svg) | Standing in the cell: **about 105 ms median = 9.5 FPS** against a **30 FPS** target (9.53 / 30 = 31.8 %). The first build on this PC reached 1.1 FPS (3.7 %). |
| **Full story and feature coverage** | ![Unmeasured](https://img.shields.io/badge/coverage-unmeasured-lightgrey) | No mission-by-mission or feature-by-feature audit has been done. |
| **Shader coverage** | ![Unmeasured](https://img.shields.io/badge/coverage-unmeasured-lightgrey) | The integrated revision still needs a fresh shader census. |

**How the numbers are made.** FPS = 1000 / median frame ms. Progress = FPS / 30. Each gain below is
the mean of matched A/B phases inside one run (same scene, settings and draw counts within 5 %):

| Change | Standing median | FPS | Gain | Status |
| :--- | ---: | ---: | ---: | :--- |
| Start of mid-tier work (`VICTORY_FILL_TITLE=0`) | 239.5 ms | 4.18 | n/a | reference |
| `VICTORY_FILL_TITLE=2`, 9 of 9 pairs over 3 runs | 221.6 ms | 4.51 | **-7.5 %** | default on the 4060 profile |
| Ray-binning skip `VICTORY_RT_BINNING_SKIP=1` | 214.6 ms | 4.66 | about -4 % more | opt-in, one run, near noise |
| Idle ray passes left out `VICTORY_SKIP_IDLE_RT=1` (a later run: 228.8 ms with nothing left out, 4.37 FPS) | 214.3 ms | 4.67 | **-6.3 %** | opt-in `-Fast`, clean in 3 phases |
| Shadow-mask pass also left out (same run) | 197.1 ms | 5.07 | -13.9 % with the row above | **not shipped**: the GPU reset once |
| DLSS Performance instead of Balanced | -9 % | n/a | -9 % | opt-in, costs sharpness |
| Title buffers from 4 MB in card memory, 768 MB pool (same-day control with the 16 MB / 256 MB policy: 229.4 ms, 4.36 FPS) | 157.7 ms | 6.34 | **-31 %** | default on the 4060 profile; one run per side, GPU time 158 to 91 ms |
| The frame's blocking 20 KB copy done on the card, in order, and imports refreshed over what it wrote no longer wait (`VICTORY_FILL_TITLE_FILLS`, `VICTORY_INPLACE_GPU_READS(_ALIASED)`, `VICTORY_INPLACE_GPU_COPY_DESTS`, `VICTORY_CARD_COPY_MIRRORS`; same-day control 121 ms; less blinking) | 104.9 ms | 9.53 | **-13 %** | default on the 4060 profile |
| Translator: the console's legacy multiply in about half the operations (`VICTORY_LEGACY_SHORT`, same results; same-session control 123.6 ms) | 117.1 ms | 8.54 | **-5 %** | default on the 4060 profile |
| In-place argument clamps in batches instead of one pass per draw, `VICTORY_FILL_TITLE` off (matched phases: a clamp per draw 152-156 ms) | about 124 ms | 8.1 | **-21 %** | default on the 4060 profile; `-Fast` adds `FILL_TITLE` back: about 107 ms, 9.3 FPS, but papers on the walls blink |

Frame generation is off in every run, so these are rendered frames. **Why it is slow, and what the biggest
fix was.** The console has one pool of fast memory; a PC with 8 GB of card memory and 16 GB of system RAM has two,
and the translated title treats card buffers as shared system memory by default. Shaders then read and write them
over the PCIe link, which is far slower than card memory. Our profile inherited a laptop policy that allowed only
buffers of 16 MB and up (256 MB in all) on the card, so 11 buffers (272 MB) were there and the rest crossed PCIe.
Allowing buffers from 4 MB up (768 MB in all) puts 45 buffers (498 MB) on the card, which cut GPU time in the cell
from 158 to 91 ms. It costs about 370 MB of card memory (4.7 of 7.2 GB in use; steady-state free RAM unchanged).
Builds that run faster than this one mostly have more card memory and RAM to keep everything local, or a faster
CPU and card; closing that gap on 8 GB and 16 GB is the work here. The GPU is still the limit (about 91 of 158 ms).

**What was measured and ruled out** (one write-up each in [docs](docs/)): [texture lag](docs/texture-look-250-2026-11-29.md)
follows the title's own streaming speed, not the look interval; [memory](docs/midtier-track3-memory-2026-11-29.md)
does not page while standing and does not explain the 450-580 ms hitches; [Track 1 waits](docs/midtier-track1-2026-11-29.md)
are worth at most 25-40 ms; [GPU time by pass](docs/midtier-track1-2026-11-29.md) is led by shadow masks (5.6 %).
Later the same day ([write-up](docs/gpu-pass-switches-2026-11-29.md)): removing every barrier wait is worth only
4-5 % (and resets the GPU), nine lowered game quality keys about 5.5 %, moving the 174 MB title heap off the
system-memory path made frames 10-20 % worse, and leaving out the ray passes that find nothing without BVH is worth
about 6-7 % (opt-in `-Fast`). The shadow-mask pass is worth about 7 % but is not safe to leave out (one GPU reset).
The largest gains so far: placing title buffers of 4 MB and up in card memory, 229.4 to 157.7 ms
([write-up](docs/card-buffers-2026-11-30.md)), and clamping the title's 3,867 in-place indirect arguments a frame in
batches instead of one pass with a full wait each, a further -21 % ([write-up](docs/batched-clamps-2026-11-30.md),
which also has the flicker count from recordings and the per-record check used to find why a faster mode blinked). Lowest settings with no 4K interface plane, a bigger pool alone, and turning the panel and
crash tracing off were within the 5 % run-to-run noise. DLSS Ultra Performance exists (`-Dlss ultra`) but is too soft
to use.
Still open: the glowing white/violet eyes in close-ups (intermittent, [capture](docs/midtier-track5-capture-2026-11-29.md)),
dark characters from the missing ray-traced light ([ambient 1.0](docs/ambient-1-0-2026-11-29.md)), flat textures at scene starts.

**Local run configuration.** RTX 4060 8 GB, Ryzen 5 5600, 16 GB RAM, Series S profile, 1920×1080 output,
DLSS Balanced, frame generation off, `VICTORY_AMBIENT=1.0`. Launch options live in
[docs/launch-options-4060.md](docs/launch-options-4060.md).

## What this repo adds

- **A local RTX 4060 renderer integration.** Combined the local compatibility work with the Vice-Tay renderer baseline and added a lower-memory launch profile. The visible scene is the outcome of the combined build. The run did not isolate a single change as its cause.
- **Memory allocation and streaming.** The RTX 4060 profile limits memory pressure as the world loads. The renderer reuses existing host-side buffer copies when they cover the requested range, refreshes tracked memory where pages changed, and reclaims unused copies as streamed data changes. Reserved descriptor slots also give shaders a safe fallback when the GPU cannot mirror the full console heap. These changes help smaller PCs stay within their RAM and VRAM budgets, and memory-heavy scenes still need more tuning.
- **Frame-rate options.** `-Fast` (DLSS Performance, idle ray passes left out), `-Graphics low|lowest` (the title's own quality keys), live `VICTORY_AB` switches for passes, and a 4060 default that keeps 498 MB of title buffers in card memory. Details and measured costs: [launch options](docs/launch-options-4060.md).
- **Pipeline warm-up in the Windows launcher.** The RTX 4060 profile records and warms pipelines used in previous runs. Optional priming prepares those pipelines on the title's own D3D12 device before startup, trading startup time and retained memory for readiness during play.
- **Shader and descriptor compatibility work.** The local work included bounds checks for smaller descriptor heaps and fixes to DXIL metadata for graphics UAVs and compute derivatives.
- **Diagnostics that pinpointed the black frame.** Local render-target captures showed world geometry behind a black presented image. Offline D3D12 probes confirmed that specific compute pipelines requested 64-lane waves on the 32-lane GPU. These checks separated shader acceptance, pipeline creation, and what finally reached the screen.

## Roadmap

| Priority | What we want to achieve |
| --- | --- |
| **Make the picture reliable** | Keep characters, lighting, and backgrounds visible across the opening and verify progress through repeatable runs. |
| **Give older CPUs less work** | Prepare frequently used pipelines ahead of time and reduce repeated memory copies and CPU waits during gameplay. |
| **Fit smaller GPUs** | Keep frequently reused graphics data in video memory where it helps, within a budget that leaves room for streaming. |
| **Try DLSS Frame Generation** | On supported NVIDIA hardware, test DLSS Frame Generation as the preferred path and phase out FSR frame generation from this project's default NVIDIA profile once the replacement is verified. Report rendered FPS and generated presentation FPS separately. |

Our goal is to outperform other VIctory builds **on comparable lower-spec hardware**, using the same scene and settings. DLSS Frame Generation is planned. The first performance milestone is a steadier base frame rate from the renderer itself.

## Getting started

Use Windows x64, an AVX2-capable CPU, a D3D12 GPU with Shader Model 6.6 and mesh shader support, Rust, and MSVC build tools with a Windows SDK.

```powershell
git clone https://github.com/Snatukins/victory-render-lab.git
Set-Location victory-render-lab
Copy-Item .\victory.example.toml .\victory.toml
cargo build --locked --profile diag -p victory --features diagnostics
.\scripts\play.ps1 -Exe 'D:\path\to\your\title.exe' -Machine 4060 -Console series-s
```

Set `game_dir` in `victory.toml` to your title directory. See [local test procedures](docs/tests.md), [architecture](docs/architecture.md), and [the asset policy](docs/asset-policy.md). Bring your own title files and keep captures, recordings, and derived caches outside the repository.

## Credits

- **[Snatukins](https://github.com/Snatukins)** leads VIctory Render Lab, including the RTX 4060 renderer integration, launcher and pipeline-cache work, and local graphics and performance testing.
- **Marvisak and the VIctory contributors** built the compatibility layer. **Taynan Piza / TaynanGT and the Vice-Tay contributors** developed the imported renderer baseline. **Maxime Cambou** contributed NVIDIA profile tuning and reduced CPU waits for compatible fills.
- **Codex** (OpenAI's coding agent) authored 20 commits in this history (`git log --author=Codex`), part of the local RTX 4060 integration and diagnostics work. GitHub's contributor list cannot show it, because those commits carry no email tied to a GitHub account.
- **Claude** (Anthropic's AI assistant) co-authored the measurement, analysis and documentation work in the mid-tier commits (see their `Co-Authored-By` lines).
- Original authorship and imported commits are preserved. See the [full upstream contributor credits](docs/credits.md) and [GPL-3.0-or-later license](LICENSE).

[VIctory upstream](https://github.com/Marvisak/VIctory) · [Vice-Tay upstream](https://github.com/TaynanGT/Vice-Tay)
