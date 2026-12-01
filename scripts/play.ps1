# Starts the title with the settings this fork is played with (README.md, "Getting started").
#   scripts\play.ps1 -Exe <path of your own copy's executable>
# -Safe         without the newer, faster ways (the first thing to try when something is wrong)
# -Performance  current (control) or addons (bounded memory placement and allocation changes)
# -GpuBcpack    off (default), verify (CPU/GPU byte comparison), on (experimental BC4/BC5)
# -GpuProfile   sample GPU intervals without serializing submissions (diagnostics build)
# -GpuProfileEvery / -GpuProfileCommands / -GpuProfileSkip bound the sample window
# -GpuProfileDir optional JSONL output directory (64 MiB cap per run)
# -ShowSettings print resolved settings and exit without warming caches or launching
# -Runtime      optional preserved runtime executable for a matched binary comparison
# -RayTracing   the title's own ray-traced indirect light: lit interiors, about a third slower
# -Windowed     a window instead of the whole screen (full screen is the default)
# -NoPanel      without the performance panel (on by default, F3 hides it while playing)
# -SkipShaders  start even when the shader cache is cold (otherwise every shader is translated first)
# -WarmPipelines compile previously used pipelines before launching and record new ones (on for 4060)
# -PrepareOnly translate shaders and prepare recorded pipelines, then exit without launching
# -WarmScope    used (default for play) or known (default for -PrepareOnly)
# -WarmLimit    cap selected pipelines in this pass (0: all eligible); progress persists on disk
# -WarmJobs / -ShaderJobs offline compiler workers (0: RAM-sized default)
# -PrimePipelines create warmed pipelines in the game process before its loading threads start
# -Console      series-x (the default) or series-s: the console the title takes this PC for
# -FrameGen     AMD frame generation
# -Fsr / -Dlss  PC upscaling in Series S (quality, balanced or performance)
# -Fsr4K        PC FidelityFX at 3840x2160 (quality, balanced or performance)
# -Dlss4K       NVIDIA DLSS at 3840x2160 (quality, balanced or performance); FSR if it cannot start
# -Build        target\diag (the default, the build all measurements are of) or target\release
# -Machine      auto (the default: by GPU vendor; on NVIDIA, worker counts sized to the CPU and,
#               for a card of 10 to 19 GB, title buffers in the card's memory),
#               7900xtx, 4070, 4070tisuper, 4090, 4060, 3060 or laptop
#               (4060: six-core NVIDIA desktop with an 8 GB card and 16 GB of RAM;
#               defaults to Series S with DLSS Quality when its DLL is configured)
#               (3060: a six-core NVIDIA desktop with 16 GB of RAM and a 12 GB card, docs/rtx3060-16gb.md;
#               laptop: an NVIDIA PC with 16 GB of RAM and a 6-8 GB card, docs/laptop-16gb.md)
# -More         other settings: -More @{VICTORY_PANEL='1'} or -More @{VICTORY_AMBIENT='1.0'}
# On a smaller NVIDIA PC, compare the same Series S scene after a fresh start
# with one override at a time, e.g. -More @{VICTORY_LAND_THREADS='3'} for
# copy-back work, or -More @{VICTORY_THIN_THREADS='6'} for list translation.
# Run it from a normal window, not as administrator: the driver then keeps its shader cache elsewhere.
param(
    [Parameter(Mandatory)][string]$Exe,
    [switch]$Safe,
    [switch]$ShowSettings,
    [switch]$GpuProfile,
    [ValidateRange(1, 4096)][int]$GpuProfileEvery = 32,
    [ValidateRange(16, 512)][int]$GpuProfileCommands = 128,
    [ValidateRange(0, 8192)][int]$GpuProfileSkip = 0,
    [string]$GpuProfileDir,
    [string]$Runtime,
    [ValidateSet('current', 'addons')][string]$Performance = 'current',
    [ValidateSet('off', 'verify', 'on')][string]$GpuBcpack = 'off',
    [switch]$RayTracing,
    [switch]$Windowed,
    [switch]$NoPanel,
    [switch]$SkipShaders,
    [switch]$WarmPipelines,
    [switch]$PrepareOnly,
    [ValidateSet('used', 'known')][string]$WarmScope = 'used',
    [ValidateRange(0, 1000000)][int]$WarmLimit = 0,
    [ValidateRange(0, 64)][int]$WarmJobs = 0,
    [ValidateRange(0, 64)][int]$ShaderJobs = 0,
    [switch]$PrimePipelines,
    [ValidateRange(1, 2048)][int]$PrimeLimit = 256,
    [ValidateSet('series-x', 'series-s')][string]$Console = 'series-x',
    [switch]$FrameGen,
    [ValidateSet('quality', 'balanced', 'performance', 'ultra')][string]$Fsr,
    [ValidateSet('quality', 'balanced', 'performance', 'ultra')][string]$Dlss,
    [ValidateSet('quality', 'balanced', 'performance')][string]$Fsr4K,
    [ValidateSet('quality', 'balanced', 'performance')][string]$Dlss4K,
    [ValidateSet('diag', 'release')][string]$Build = 'diag',
    [ValidateSet('auto', '7900xtx', '4070', '4070tisuper', '4090', '4060', '3060', 'laptop')][string]$Machine = 'auto',
    # -Graphics low: the title's own quality keys (settings.xml) lowered; default restores the original.
    [ValidateSet('default', 'low', 'lowest')][string]$Graphics = 'default',
    # -Fast: more frames, lower image quality: DLSS Performance, -Graphics low, ray-binning passes left out.
    [switch]$Fast,
    [hashtable]$More = @{}
)
if ($Safe -and $Performance -eq 'addons') { throw 'Use either -Safe or -Performance addons.' }
$settings = @{
    VICTORY_CARD_FALLBACK_INPLACE = '0'; VICTORY_LOOSE_ALLOC_OUTSIDE_LOCK = '0'
    VICTORY_BCPACK_GPU = '0'; VICTORY_TEXTURE_PASS_SINGLE = '0'; VICTORY_GPU_PROFILE = '0'
    VICTORY_REFRESH_COVERAGE = '0'; VICTORY_JOIN_BARRIERS = '0'; VICTORY_COMPACT_BARRIERS = '0'; VICTORY_PREP_GRAIN = '1'
    VICTORY_MAPPED_BUFFER_INPLACE = '0'; VICTORY_MAPPED_BUFFER_MB = '128'
    VICTORY_TEXTURE_NO_WAIT = '1'; VICTORY_RELAY = '2'; VICTORY_WIDE_BACK = '1'; VICTORY_CARD_REHASH_RUNS = '1'
    VICTORY_JOIN_COPIES = '1'; VICTORY_INDIRECT_WINDOW = '1'; VICTORY_RELAY_COPY = '1'; VICTORY_CARD_STEPS = '2'
    VICTORY_TITLE_PRIORITIES = '0'
    VICTORY_SHOW_AFTER = '1'; VICTORY_AMBIENT = '0.8'; VICTORY_D3D12_DRED = 'faults'
}
$ram = (Get-CimInstance Win32_ComputerSystem -ErrorAction SilentlyContinue).TotalPhysicalMemory
# Offline compilers run before the title, with short-lived batches and bounded CPU use.
if ($WarmJobs -eq 0) { $WarmJobs = if (-not $ram -or $ram -le 20GB) { 1 } else { 3 } }
if ($ShaderJobs -eq 0) { $ShaderJobs = if (-not $ram -or $ram -le 20GB) { 2 } else { 4 } }
if ($PrepareOnly) {
    $WarmPipelines = $true
    if (-not $PSBoundParameters.ContainsKey('WarmScope')) { $WarmScope = 'known' }
}
$controllers = @(if ($Machine -in 'auto', '7900xtx') {
    Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue
})
$nvidiaControllers = @($controllers | Where-Object { $_.PNPDeviceID -match 'VEN_10DE' })
$hasNvidia = $nvidiaControllers.Count -gt 0
$autoNvidia = $Machine -eq 'auto' -and $hasNvidia
$cardGb = 0
$autoAdds = @{}
if ($Machine -eq 'auto') {
    # Keep the vendor defaults for rendering. The measured machine profiles are explicit.
    $Machine = if ($hasNvidia) { '4090' } else { '7900xtx' }
    # Read the driver key for the detected NVIDIA adapter. Old driver entries and
    # ambiguous adapter selections must not determine the automatic memory profile.
    if ($autoNvidia -and -not $Safe -and $nvidiaControllers.Count -eq 1 -and
        -not $More.ContainsKey('VICTORY_D3D12_ADAPTER') -and
        (Get-Command Get-PnpDeviceProperty -ErrorAction SilentlyContinue)) {
        $driverKey = (Get-PnpDeviceProperty -InstanceId $nvidiaControllers[0].PNPDeviceID -KeyName 'DEVPKEY_Device_Driver' -ErrorAction SilentlyContinue).Data
        if ($driverKey -match '^\{4d36e968-e325-11ce-bfc1-08002be10318\}\\\d+$') {
            $entry = Get-ItemProperty -LiteralPath "HKLM:\SYSTEM\CurrentControlSet\Control\Class\$driverKey" -Name 'HardwareInformation.qwMemorySize' -ErrorAction SilentlyContinue
            $cardBytes = $entry.'HardwareInformation.qwMemorySize' -as [uint64]
            $cardGb = [int][math]::Round($cardBytes / 1GB)
        }
    }
}

# What -Machine auto adds to the NVIDIA defaults for a card of $CardGb GB and a CPU of $Cores cores.
# - 10 to 19 GB: the memory settings of -Machine 4070 (and, from 15 GB, of -Machine 4070tisuper).
#   Under a 20 GiB budget the defaults leave title buffers under 4 MiB in the PC's memory, where
#   every access a shader makes crosses the bus: 16 fps against 29 on an RTX 5080
#   (docs/rtx5080-16gb.md), 7.4 against 14.7 on an RTX 3080 10 GB (docs/rtx4070-performance.md).
#   Not under -Safe, as in those presets. Smaller cards keep the defaults: the laptop preset
#   that fits them trades other things (docs/laptop-16gb.md).
# - Up to eight cores: those presets' three pipeline workers. The default ten, next to the
#   page-mapping threads, left 125 pipelines unmade at the start of the world on eight cores.
function Get-AutoNvidiaSettings([int]$CardGb, [int]$Cores, [bool]$Safe) {
    $adds = [ordered]@{}
    if ($Cores -le 8) { $adds.VICTORY_PIPELINE_WORKERS = '3' }
    if (-not $Safe -and $CardGb -ge 10 -and $CardGb -lt 20) {
        $adds.VICTORY_CARD_RESERVE_BUDGETS = '1'
        $adds.VICTORY_CARD_BUFFERS_MIN_KB = '64'; $adds.VICTORY_CARD_BUFFERS_MB = '1536'
        $adds.VICTORY_CARD_WINDOWS_MB = '1024'
        if ($CardGb -ge 15) { $adds.VICTORY_WINDOWS_BAR_MB = '4096' }
    }
    $adds
}
if ($Machine -eq '7900xtx') {
    # i9-12900K, RX 7900 XTX, 64 GB: the page-mapping lock was fastest with one
    # thread, and the AMD driver lowers its clocks between submissions.
    $settings.VICTORY_MAP_THREADS = '1'; $settings.VICTORY_CARD_AWAKE = '1'

    # Issue #138: these driver and adapter combinations can reset at world load.
    if (-not $hasNvidia -and -not $More.ContainsKey('VICTORY_RELAY')) {
        $os = Get-CimInstance Win32_OperatingSystem -ErrorAction SilentlyContinue
        if (($os.BuildNumber -as [int]) -ge 22000) {
            $ltsc = $os.Caption -match '\bLTSC\b'
            $affected = $controllers | Where-Object {
                $_.PNPDeviceID -match 'VEN_1002' -and (
                    ($ltsc -and $_.Name -match '\bRX\s+6700\s+XT\b' -and
                        $_.DriverVersion -in '32.0.21045.26001', '32.0.32029.2010') -or
                    ($_.Name -match '\bRX\s+6900\s+XT\b' -and $_.DriverVersion -eq '32.0.21045.29003')
                )
            } | Select-Object -First 1
            if ($affected) {
                $settings.VICTORY_RELAY = '0'
                Write-Host "Using relay mode 0 for $($affected.Name) on $($os.Caption) (driver $($affected.DriverVersion), issue #138)."
            }
        }
    }
} else {
    # RTX 4090, Ryzen 9 9950X3D (16 cores of one kind, two caches), 48 GB.
    # NVIDIA sets its clocks by the driver's power mode: no spinner on the compute queue.
    $record, $update, $land = 12, 8, 6
    if ($autoNvidia) {
        $coreCount = (Get-CimInstance Win32_Processor -ErrorAction SilentlyContinue |
            Measure-Object -Property NumberOfCores -Sum).Sum
        if (-not $coreCount) {
            # The physical topology is unknown. Use the smaller desktop defaults.
            $coreCount = [math]::Min(8, [Environment]::ProcessorCount)
        }
        $coreCount = [math]::Min($coreCount, [Environment]::ProcessorCount)
        if ($coreCount -le 6) {
            $record, $update, $land = $coreCount, [math]::Min(4, $coreCount), [math]::Min(3, $coreCount)
        } elseif ($coreCount -lt 16) {
            $record, $update, $land = [math]::Min(8, $coreCount), 6, 4
        }
    }
    $settings.VICTORY_THIN_THREADS = [string]$record
    $settings.VICTORY_UNDER_THREADS = [string]$update
    $settings.VICTORY_LAND_THREADS = [string]$land
    if (-not $Safe) {
        # Pages are mapped by several threads only while the title streams
        # (not the default: one run behind it).
        $settings.VICTORY_MAP_THREADS = 'auto'
        # A fill of the constant-buffer ring that a small copy at its place writes
        # into refused the whole submission to the card steps; in list order it is
        # taken (submit thread 104.7 -> 50.9 ms a frame, 12.1 -> 14.3 fps here).
        $settings.VICTORY_PLACED_ORDER = '1'
        # A fill behind a copy at its place reads the copy's source on the card. Without
        # it, a submission whose CPU-side fill depends on such a copy waits for the
        # flights: in play on an RTX 5080, 0.7 submissions a frame refused and waited
        # against 0.13, and frames 1.7 ms shorter (docs/rtx5080-16gb.md).
        $settings.VICTORY_PLACED_FILL_REDIRECT = '1'
    }
    if ($autoNvidia) {
        $autoAdds = Get-AutoNvidiaSettings $cardGb $coreCount ([bool]$Safe)
        foreach ($k in $autoAdds.Keys) { $settings[$k] = $autoAdds[$k] }
    }
}
if ($Machine -in '4070', '3060') {
    # Ryzen 7 7800X3D: eight physical cores, versus the 4090 test PC's sixteen.
    # Keep the same rendering profile; spend VRAM on
    # shader buffers before textures consume it. No approximate shader modes.
    $settings.VICTORY_THIN_THREADS = '8'; $settings.VICTORY_UNDER_THREADS = '6'; $settings.VICTORY_LAND_THREADS = '4'
    $settings.VICTORY_MAP_THREADS = '1'; $settings.VICTORY_PIPELINE_WORKERS = '3'
    if (-not $Safe) {
        $settings.VICTORY_CARD_RESERVE_BUDGETS = '1'
        $settings.VICTORY_CARD_BUFFERS_MIN_KB = '64'; $settings.VICTORY_CARD_BUFFERS_MB = '1536'
        $settings.VICTORY_CARD_WINDOWS_MB = '1024'
    }
}
if ($Machine -eq '3060') {
    # i5-12400F (six cores, twelve threads), RTX 3060 12 GB, 16 GB (docs/rtx3060-16gb.md); asked for
    # explicitly, the measurements cover that one machine. The 4070 settings above, with fewer
    # threads for six cores, pages mapped by several threads while the title streams, and up to
    # 3 GB of windows in the card's memory (Resizable BAR) instead of the RAM 16 GB doesn't have.
    $settings.VICTORY_THIN_THREADS = '6'; $settings.VICTORY_UNDER_THREADS = '4'; $settings.VICTORY_LAND_THREADS = '3'
    $settings.VICTORY_WINDOWS_BAR_MB = '3072'
    if (-not $Safe) { $settings.VICTORY_MAP_THREADS = 'auto' }
}
if ($Machine -eq '4070tisuper') {
    # RTX 4070 Ti SUPER (16 GB, DXGI budget about 15.3 GB), Ryzen 7 9850X3D (eight cores), 32 GB.
    # The 4070 profile's threads and card budgets: doubling them (3 GB of buffer copies, 4 GB of
    # windows) took the card from 6.8 to 9.3 GB in the prison walk with the same frames (median
    # 30, p10 27.5) and 2.5 GB more private memory, since a card copy keeps its CPU side in RAM.
    # What the 16 GB card can take instead is the windows themselves, with no CPU side:
    # up to 4 GB of them in card memory the CPU maps. That needs Resizable BAR (the GPU upload
    # heap); without it the setting does nothing and windows stay as on the 4070 profile.
    $settings.VICTORY_THIN_THREADS = '8'; $settings.VICTORY_UNDER_THREADS = '6'; $settings.VICTORY_LAND_THREADS = '4'
    $settings.VICTORY_MAP_THREADS = '1'; $settings.VICTORY_PIPELINE_WORKERS = '3'
    if (-not $Safe) {
        $settings.VICTORY_CARD_RESERVE_BUDGETS = '1'
        $settings.VICTORY_CARD_BUFFERS_MIN_KB = '64'; $settings.VICTORY_CARD_BUFFERS_MB = '1536'
        $settings.VICTORY_CARD_WINDOWS_MB = '1024'; $settings.VICTORY_WINDOWS_BAR_MB = '4096'
    }
}
if ($Machine -in 'laptop', '4060') {
    # i7-13700H, RTX 3050 6 GB Laptop GPU, 16 GB (docs/laptop-16gb.md); asked for explicitly,
    # the measurements cover that one machine. On top of the NVIDIA settings above, which the
    # measured runs had: what makes the world load fit in 16 GB. These stay under -Safe too,
    # since without them the world load runs out of RAM.
    # Game files read past Windows' file cache, title buffers in its private memory used in
    # place, windows outside buffers cut on 64 KiB with their tails, and up to 3 GB of them in
    # the card's memory (Resizable BAR) instead of RAM. The card's own copies of title buffers
    # get 256 MB, which leaves the card room for those windows.
    $settings.VICTORY_DSTORAGE_IO = 'direct'; $settings.VICTORY_INPLACE = '2'
    $settings.VICTORY_WINDOW_KB = '64'; $settings.VICTORY_WINDOW_TAILS = '1'
    $settings.VICTORY_WINDOWS_BAR_MB = '3072'; $settings.VICTORY_CARD_BUFFERS_MB = '256'
    $settings.VICTORY_LEVELS_ON_DEMAND = '1'
    # A ceiling on the game's working set: past it Windows trims the game's own pages, not the
    # rest of the PC's (16 GB: 4,500 MB, which leaves about 11.6 GB for Windows, the memory the
    # card shares and the desktop; with no ceiling free RAM ran out before the world loaded).
    if ($ram) {
        $settings.VICTORY_WORKING_SET_MB = [string][math]::Max(3072, [int64]($ram / 1MB) - 11624)
    }
    # A 1080p output drawn at half size by the title's own upscaler: the card stays at about
    # 4.2 GB of a 5.2 GB budget.
    $settings.VICTORY_OUTPUT = '1920x1080'; $settings.VICTORY_UPSCALER = '6'; $settings.VICTORY_RENDER_SCALE = '0.5'
    # No RAM throttle and no change to the title's watchdog here: the world load fits with the
    # settings above (docs/laptop-16gb.md); for longer sessions see #96 and #126 there.
}
if ($Machine -eq '4060') {
    # Use the small-memory paths with worker counts sized for the Ryzen 5 5600.
    $settings.VICTORY_THIN_THREADS = '6'; $settings.VICTORY_UNDER_THREADS = '4'
    $settings.VICTORY_LAND_THREADS = '3'; $settings.VICTORY_PIPELINE_WORKERS = '3'
    if (-not $Safe) {
        $settings.VICTORY_PORT_CONSTANTS = '1'
        # Measured helper-path improvements on the RTX 4060; preserve ordering and draw bounds.
        $settings.VICTORY_INDIRECT_SINGLE_THREAD = '1'
        $settings.VICTORY_INDIRECT_POST_WAIT = '0'
        # Small fills of upload memory and title buffer copies do not wait for flights when no shader
        # wrote that page in the last 600 frames. RTX 4060, standing and walking, A/B in one run:
        # 5-10 % lower frame time in 9 of 9 comparable pairs (docs/fill-title-confirm-2026-11-29.md).
        # Risk: a constant a shader writes later is read as it was. Off: -More @{VICTORY_FILL_TITLE='0'}.
        # Off since November 30: with the batched clamps below its race shows (papers on the cell walls blink
        # while walking, 3.9-4.7 against 0.7-1.1 pixels a frame); -Fast turns it back on.
        $settings.VICTORY_FILL_TITLE = '0'
        # Stand-in for the ray-traced indirect light: 1.0 lights characters more than 0.8 at no frame cost
        # (docs/ambient-1-0-2026-11-29.md, docs/ambient-corridor-2026-11-29.md). Off: -More @{VICTORY_AMBIENT='0.8'}.
        $settings.VICTORY_AMBIENT = '1.0'
        # Title buffers from 4 MB up get a copy in the card's own memory (768 MB at most) instead of
        # being read over PCIe: 229.4 -> 157.7 ms median standing in the cell, GPU 158 -> 91 ms
        # (RTX 4060, DLSS Balanced; 45 copies, 498 MB; card 4.7 of 7.2 GB; RAM at steady state the same).
        # Off: -More @{VICTORY_CARD_BUFFERS_MIN_KB='16384'; VICTORY_CARD_BUFFERS_MB='256'}.
        $settings.VICTORY_CARD_BUFFERS_MIN_KB = '4096'; $settings.VICTORY_CARD_BUFFERS_MB = '768'
        # In-place indirect arguments clamped in batches, with one full wait (no clamp pass) before each
        # such execution: 154 -> 141 ms in matched A/B phases standing in the cell (3,867 such executions a
        # frame). Without the wait (105 ms) papers on the cell walls blink while walking: the batched draws
        # miss the wait each clamp of its own had (docs/batched-clamps-2026-11-30.md). Blinking counted from
        # the recording while walking: 0.2 pixels a frame, as with a clamp per execution.
        # Off: -More @{VICTORY_PORT_CONSTANTS_ORDER_ALONE='1'}.
        $settings.VICTORY_PORT_CONSTANTS_ORDER_ALONE = '0'
        # No wait before each: what blinked without it was VICTORY_FILL_TITLE=2 (off above). Matched phases standing:
        # FILL_TITLE 0 without the wait 119-125 ms, FILL_TITLE 2 with it 144-146 ms.
        $settings.VICTORY_PORT_CONSTANTS_BATCH_WAIT = '0'
        # The console's legacy multiplies (7-15 % of the hot programs' instructions) in about half the DXIL
        # operations, same results: 123.6 -> 117.1 ms standing in the cell at 4,300-4,500 draws (RTX 4060, one run
        # each, same session). The first launch after it translates the shaders again (several minutes).
        $settings.VICTORY_LEGACY_SHORT = '1'
        # The frame's long wait for flights (a 20 KB copy in the title's heap, then a refresh of the bytes it
        # wrote): the copy goes on the card, in order, writing title memory itself, and an import refreshed over
        # those bytes no longer waits. Standing in the cell 121 -> 104.9 ms, blinking 1.3 -> 0.2 px/frame.
        $settings.VICTORY_FILL_TITLE_FILLS = '1'
        $settings.VICTORY_INPLACE_GPU_READS = '1'
        $settings.VICTORY_INPLACE_GPU_READS_ALIASED = '1'
        $settings.VICTORY_INPLACE_GPU_COPY_DESTS = '1'
        $settings.VICTORY_CARD_COPY_MIRRORS = '1'
    }
    if (-not $PSBoundParameters.ContainsKey('Console')) { $Console = 'series-s' }
    if (-not $PSBoundParameters.ContainsKey('WarmPipelines')) { $WarmPipelines = $true }
    # In-process priming remains opt-in: the first 16 GB trial retained
    # 616 MiB for two pipelines, so it is not a measured low-memory default.
    # Keep the scene texture queue moving, but bound the pass so a 16 GB host
    # does not trade missing surfaces for paging. The pass itself still obeys
    # residency and commit-pressure cutoffs.
    $settings.VICTORY_EARLY_TEXTURES_MS = '20'
    # Leave VICTORY_TEXTURE_STAGE_MB unset: an explicit byte override bypasses
    # the renderer's pressure-dependent prefetch ceiling on small-RAM PCs.
    if ($Console -eq 'series-s' -and -not ($Dlss -or $Fsr) -and $env:VICTORY_DLSS_DIR) {
        $dlssDll = Join-Path $env:VICTORY_DLSS_DIR 'nvngx_dlss.dll'
        if (Test-Path -LiteralPath $dlssDll -PathType Leaf) { $Dlss = 'quality' }
    }
}
# -Safe leaves out every way still on trial, and the newest faster ones.
if ($Safe) {
    $settings.VICTORY_UNDER_WIDE = '0'; $settings.VICTORY_LAND_ECHO = '0'
} else {
    $settings.VICTORY_THIN = '1'; $settings.VICTORY_JOIN_PARTS = '8'; $settings.VICTORY_UPLOAD_AHEAD = '1'
    # A dispatch does not end a batch of argument clamps before the title waits
    # for it: off by default, as other ways the title may wait are not known.
    $settings.VICTORY_INDIRECT_BATCH = '2'
}
if ($RayTracing) { $settings.VICTORY_BVH_BUILDER = '1' }
# The whole screen, with no frame, as on the console.
if (-not $Windowed) { $settings.VICTORY_FULLSCREEN = '1' }
# The performance panel (FPS, frame times, GPU, CPU, VRAM, RAM) in the upper left
# corner, so clips and screenshots show what the build runs at and on what PC.
if (-not $NoPanel) { $settings.VICTORY_PANEL = '1' }
if ($FrameGen) { $settings.VICTORY_FRAMEGEN = '1' }
if ($WarmPipelines) { $settings.VICTORY_PIPELINE_BOOK = '1' }
if ($PrimePipelines) {
    $settings.VICTORY_PRIME_PIPELINES = '1'
    $settings.VICTORY_PRIME_LIMIT = [string]$PrimeLimit
}
# Measured on the RTX 4060 (docs/dlss-performance-2026-11-29.md, docs/rt-binning-skip-2026-11-29.md,
# docs/low-settings-2026-11-29.md): DLSS Performance -9 %, ray-binning passes left out -3 to -5 %,
# the title's lower quality keys about -5 %. Costs image sharpness and some shadow/detail quality.
if ($Fast) {
    if (-not $Fsr) { $Dlss = 'performance' }
    $settings.VICTORY_RT_BINNING_SKIP = '1'
    # The other ray passes that find nothing without BVH (docs/gpu-pass-switches-2026-11-29.md): about -6 %.
    # VICTORY_SKIP_SHADOW_MASK stays off: -7 % but the GPU reset once in three phases with it on.
    $settings.VICTORY_SKIP_IDLE_RT = '1'
    # Small fills that do not wait for flights (VICTORY_FILL_TITLE=2): 119-125 -> 105-111 ms standing in the
    # cell (matched phases), but papers on the walls blink now and then while walking.
    if ($Machine -eq '4060' -and -not $Safe) { $settings.VICTORY_FILL_TITLE = '2' }
    if (-not $PSBoundParameters.ContainsKey('Graphics')) { $Graphics = 'low' }
}
if ($Fsr -or $Dlss) { $settings.Remove('VICTORY_UPSCALER') }
if ($Fsr) { $settings.VICTORY_FSR = $Fsr.ToLowerInvariant() }
if ($Dlss) { $settings.VICTORY_DLSS = $Dlss.ToLowerInvariant() }
if ($Fsr4K) { $settings.VICTORY_FSR_4K = $Fsr4K.ToLowerInvariant() }
if ($Dlss4K) { $settings.VICTORY_DLSS_4K = $Dlss4K.ToLowerInvariant() }
# Separate, reversible candidate bundle; no shader approximations or larger RAM budgets.
if ($Performance -eq 'addons') {
    $settings.VICTORY_CARD_FALLBACK_INPLACE = '1'
    $settings.VICTORY_LOOSE_ALLOC_OUTSIDE_LOCK = '1'
    $settings.VICTORY_TEXTURE_PASS_SINGLE = '1'
    $settings.VICTORY_REFRESH_COVERAGE = '1'
    $settings.VICTORY_JOIN_BARRIERS = '1'; $settings.VICTORY_COMPACT_BARRIERS = '1'
    $settings.VICTORY_PREP_GRAIN = '4'
    # Mapped-view imports stay a separate experiment: overlapping mirrored
    # views and aliases introduced after import still need coherence testing.
    if ($Machine -eq '4060') { $settings.VICTORY_CARD_BUFFERS_MIN_KB = '64' }
}
if ($GpuBcpack -eq 'verify') { $settings.VICTORY_BCPACK_GPU = 'verify' }
elseif ($GpuBcpack -eq 'on') { $settings.VICTORY_BCPACK_GPU = '1' }
if ($GpuProfile) {
    if ($Build -ne 'diag') { throw '-GpuProfile requires the diagnostics build (-Build diag).' }
    $settings.VICTORY_GPU_PROFILE = '1'
    $settings.VICTORY_GPU_PROFILE_EVERY = [string]$GpuProfileEvery
    $settings.VICTORY_GPU_PROFILE_COMMANDS = [string]$GpuProfileCommands
    $settings.VICTORY_GPU_PROFILE_SKIP = [string]$GpuProfileSkip
    $settings.VICTORY_GPU_PROFILE_DIR = if ($GpuProfileDir) { $GpuProfileDir } else { Join-Path $PSScriptRoot '..\work\gpu-profiles' }
}
foreach ($k in $More.Keys) { $settings[$k] = $More[$k] }
# The title's own quality keys live in <data>\<id>\storage\settings\settings.xml. `low` is written from
# the saved original (settings.xml.bak, made once) so it never stacks; `default` puts the original back.
if ($Graphics -ne 'default') {
    $low = [ordered]@{
        rtDynamicShadows = 'false'; shadowParticleShadows = 'false'; motionBlur = 'false'
        waterReflectionSSR = 'false'; ssroSampleCount = '1'; grassLod = '0.400000'
        lodScale = '0.800000'; smallCullThreshold = '2.000000'; damageModelsEnabled = 'false'
    }
    # `lowest`: `low` plus shorter draw distance, no grass or sharpening, smaller reflections and flares.
    if ($Graphics -eq 'lowest') {
        $low.lodScale = '0.500000'; $low.grassLod = '0.000000'; $low.smallCullThreshold = '4.000000'
        $low.decorationResolutionShift = '2'; $low.sharpenEnabled = 'false'; $low.lensFlaresScreenResDivExponent = '3'
        $low.waterReflectionResX = '256'; $low.waterReflectionResY = '128'
    }
    $dataRoot = $env:VICTORY_DATA_DIR
    $xml = if ($dataRoot -and (Test-Path -LiteralPath $dataRoot)) {
        Get-ChildItem -LiteralPath $dataRoot -Recurse -Filter settings.xml -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match '\\storage\\settings\\' } | Select-Object -First 1
    }
    if (-not $xml) {
        Write-Warning '-Graphics: no settings.xml under VICTORY_DATA_DIR (start the game once, then retry); left as it is.'
    } else {
        $bak = "$($xml.FullName).bak"
        if (-not (Test-Path -LiteralPath $bak)) { Copy-Item -LiteralPath $xml.FullName -Destination $bak }
        $text = [IO.File]::ReadAllText($bak)
        foreach ($k in $low.Keys) {
            $text = [regex]::Replace($text, ('(<' + $k + ' value=")[^"]*(")'), ('${1}' + $low[$k] + '${2}'))
        }
        [IO.File]::WriteAllText($xml.FullName, $text, (New-Object Text.UTF8Encoding($false)))
    }
}
elseif ($PSBoundParameters.ContainsKey('Graphics') -and $env:VICTORY_DATA_DIR) {
    $bak = Get-ChildItem -LiteralPath $env:VICTORY_DATA_DIR -Recurse -Filter settings.xml.bak -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($bak) { Copy-Item -LiteralPath $bak.FullName -Destination ($bak.FullName -replace '\.bak$', '') -Force }
}
if ($settings.VICTORY_GPU_PROFILE -ne '0' -and $Build -ne 'diag') {
    throw 'Sampled GPU profiling requires the diagnostics build (-Build diag).'
}
if ($settings.VICTORY_GPU_PROFILE -ne '0' -and $settings.ContainsKey('VICTORY_GPU_TIMING') -and $settings.VICTORY_GPU_TIMING -ne '0') {
    throw 'Choose sampled -GpuProfile or legacy VICTORY_GPU_TIMING, not both.'
}

$victory = if ($Runtime) { $Runtime } else { Join-Path $PSScriptRoot "..\target\$Build\victory.exe" }
if ($ShowSettings) {
    [ordered]@{
        Machine=$Machine; Performance=$Performance; Console=$Console; Dlss=$Dlss
        Runtime=$victory; WarmPipelines=[bool]$WarmPipelines; PrimePipelines=[bool]$PrimePipelines
        PrepareOnly=[bool]$PrepareOnly; WarmScope=$WarmScope; WarmLimit=$WarmLimit
        WarmJobs=$WarmJobs; ShaderJobs=$ShaderJobs
        Settings=$settings
    } | ConvertTo-Json -Depth 4
    exit 0
}
$profile = if ($autoNvidia) { 'automatic NVIDIA profile' } else { $Machine }
Write-Host "Settings for the $profile$(if ($Safe) { ', safe' })$(if ($RayTracing) { ', with ray tracing' })."
Write-Host "Performance bundle: $Performance; GPU BCPack: $GpuBcpack (experimental BC4/BC5 only)."
if ($autoAdds.Contains('VICTORY_CARD_BUFFERS_MIN_KB')) {
    $preset = if ($cardGb -ge 15) { '4070tisuper' } else { '4070' }
    Write-Host ("This NVIDIA card has $cardGb GB: title buffers go to the card's memory, with the memory settings of " +
        "-Machine $preset (docs/rtx5080-16gb.md). -Machine 4090 keeps the buffers under 4 MiB in the PC's memory.")
}
if ($Console -eq 'series-s' -and $Machine -ne '7900xtx') {
    Write-Host ("Series S requests {0} list translation threads, {1} for memory updates, and {2} for landing." -f
        $settings.VICTORY_THIN_THREADS, $settings.VICTORY_UNDER_THREADS, $settings.VICTORY_LAND_THREADS)
}
if ($ram -and $ram -lt 60GB) {
    Write-Host ("Windows reports {0:N1} GiB of physical RAM. Keep a system-managed page file. See docs/measurements.md for measured Series S memory use." -f ($ram / 1GB))
}

if (-not (Test-Path -LiteralPath $victory -PathType Leaf)) { Write-Host "No $victory. Build it first (README.md)."; exit 1 }
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) { Write-Host "No $Exe."; exit 1 }
$victory = (Resolve-Path -LiteralPath $victory).Path
Write-Host "Vice-Tay executable $victory"
try {
    $checksum = Get-FileHash -LiteralPath $victory -Algorithm SHA256 -ErrorAction Stop
    Write-Host "Vice-Tay SHA-256 $($checksum.Hash)"
} catch {
    Write-Warning "Could not read the Vice-Tay executable checksum: $($_.Exception.Message)"
}
# (Other settings left over in this window go; where your files are stays.)
$paths = 'VICTORY_CONFIG', 'VICTORY_GAME_DIR', 'VICTORY_CACHE_DIR', 'VICTORY_DATA_DIR', 'VICTORY_FIDELITYFX_DIR', 'VICTORY_FFX_FG_DIR', 'VICTORY_DLSS_DIR', 'VICTORY_BCPACK_TABLES'
$inherited = @(Get-ChildItem Env:VICTORY_* | Where-Object { $_.Name -notin $paths })
foreach ($entry in $inherited) { Remove-Item "Env:$($entry.Name)" }
foreach ($k in $settings.Keys) { Set-Item "Env:$k" $settings[$k] }
$discarded = $inherited | Where-Object {
    $_.Name -notin $More.Keys -and -not $_.Value.Equals([Environment]::GetEnvironmentVariable($_.Name))
} | Sort-Object Name
if ($discarded) {
    Write-Host "Discarded inherited values for $($discarded.Name -join ', '). Use -More to pass them explicitly."
}
if ($hasNvidia -or $Machine -ne '7900xtx') {
    $waveWideActive = $settings['VICTORY_WAVE_WIDE'] -eq '1' -and [string]::IsNullOrEmpty([string]$settings['VICTORY_WAVE_WIDE_ONLY'])
    $inheritedWaveWide = $inherited | Where-Object { $_.Name -eq 'VICTORY_WAVE_WIDE' } | Select-Object -First 1
    $inheritedWaveWideOnly = $inherited | Where-Object { $_.Name -eq 'VICTORY_WAVE_WIDE_ONLY' } | Select-Object -First 1
    $waveWideInherited = -not $More.ContainsKey('VICTORY_WAVE_WIDE') -and
        $inheritedWaveWide -and $inheritedWaveWide.Value -eq '1' -and
        (-not $inheritedWaveWideOnly -or [string]::IsNullOrEmpty($inheritedWaveWideOnly.Value))
    if ($waveWideActive) {
        Write-Warning "VICTORY_WAVE_WIDE=1 without VICTORY_WAVE_WIDE_ONLY enables unrestricted wave-wide barriers across all wave64 compute shaders on NVIDIA, which can cause TDR (0x887A0006) hangs. Since PR #161, the 4 safe shaders are enabled by default; unset VICTORY_WAVE_WIDE or pass VICTORY_WAVE_WIDE_ONLY."
    } elseif ($waveWideInherited) {
        Write-Warning "Inherited VICTORY_WAVE_WIDE=1 without VICTORY_WAVE_WIDE_ONLY was discarded for this launch. Since PR #161, the 4 safe shaders are enabled by default; VICTORY_WAVE_WIDE=1 alone enables unrestricted wave-wide barriers across all wave64 compute shaders on NVIDIA (which can cause TDR 0x887A0006 hangs). Unset VICTORY_WAVE_WIDE or pass VICTORY_WAVE_WIDE_ONLY."
    }
}
$Exe = (Resolve-Path -LiteralPath $Exe).Path
Push-Location -LiteralPath (Join-Path $PSScriptRoot '..')   # victory.toml is looked for here
try {
    if (-not $SkipShaders) {
        $config = & $victory config
        if ($LASTEXITCODE -eq 0) {
            $cache = $config | Select-String '^cache_dir\s*:\s*(.+)$' | Select-Object -First 1
            if ($cache) {
                $source = Split-Path -LiteralPath $Exe
                $game = $config | Select-String '^game_dir\s*:\s*(.+)$' | Select-Object -First 1
                if ($game -and (Test-Path -LiteralPath $game.Matches[0].Groups[1].Value -PathType Container)) {
                    $source = $game.Matches[0].Groups[1].Value
                }
                & $victory shaders --if-needed --jobs $ShaderJobs $source
                if ($LASTEXITCODE -ne 0) {
                    if ($PrepareOnly) { exit $LASTEXITCODE }
                    Write-Host "victory shaders ended with exit code $LASTEXITCODE; starting anyway."
                }
            }
        }
    }
    if ($WarmPipelines) {
        $warmArgs = @('warm', '--jobs', [string]$WarmJobs, '--batch-size', '8')
        if ($WarmScope -eq 'used') { $warmArgs += '--used' }
        if ($WarmLimit -gt 0) { $warmArgs += @('--limit', [string]$WarmLimit) }
        & $victory @warmArgs
        if ($LASTEXITCODE -ne 0) {
            if ($PrepareOnly) { exit $LASTEXITCODE }
            Write-Warning "Pipeline warm-up exited with code $LASTEXITCODE. Starting the game with the current cache."
        }
    }
    if ($PrepareOnly) {
        Write-Host 'Cache preparation pass ended. The title was not launched; deferred work remains resumable.'
        exit 0
    }
    & $victory run $Exe --console $Console --execute
    $runtimeExitCode = $LASTEXITCODE
} finally { Pop-Location }
exit $runtimeExitCode
