# Isolated RTX 4060 buffer-placement comparison. Settings only by default.
# Keep runtime, starting saves, scene, output, DLSS and recording identical.
# -Launch requires explicit opt-in; record/review visual tests per AGENTS.md.
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Runtime,
    [ValidateSet('control','threshold','vram')][string]$Case = 'control',
    [switch]$Launch
)
$ErrorActionPreference = 'Stop'
# The 2026-11-28 trial exhausted physical RAM and regressed rendering.
# Keep settings inspection available; do not accidentally repeat that launch.
if ($Launch -and $Case -ne 'control') {
    throw 'Buffer-placement trials are suspended after RAM exhaustion and a visual regression. Use the control profile; see docs/rtx4060-buffer-trial-2026-11-28.md.'
}
foreach ($path in @($Exe, $Runtime)) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing file: $path" }
}
# The first comparison changes the minimum eligible buffer size only.
# The second changes the pool cap only. Preserve all other renderer settings.
$minimumKb, $poolMb = 16384, 256
if ($Case -in 'threshold','vram') { $minimumKb = 1024 }
if ($Case -eq 'vram') { $poolMb = 1024 }
$more = @{
    VICTORY_CARD_BUFFERS_MIN_KB = [string]$minimumKb
    VICTORY_CARD_BUFFERS_MB = [string]$poolMb
    VICTORY_CARD_FALLBACK_INPLACE = '0'
    VICTORY_LOOSE_ALLOC_OUTSIDE_LOCK = '0'
    VICTORY_TEXTURE_PASS_SINGLE = '0'
    VICTORY_REFRESH_COVERAGE = '0'
    VICTORY_JOIN_BARRIERS = '0'
    VICTORY_COMPACT_BARRIERS = '0'
    VICTORY_PREP_GRAIN = '1'
    VICTORY_MAPPED_BUFFER_INPLACE = '0'
    VICTORY_DEFERRED_REUSE = '0'
    VICTORY_GPU_PROFILE = '0'
}
# Do not define VICTORY_GPU_TIMING, even as 0: older control runtimes
# interpret its presence as serial timing. play.ps1 clears inherited values.
if ($Launch) {
    if (@(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -match '^victory(?:-|$)' }).Count) {
        throw 'A VIctory runtime is already running.'
    }
    # Leave room for the desktop/video. This is not a guarantee against OOM.
    $os = Get-CimInstance Win32_OperatingSystem
    if ($os.FreePhysicalMemory * 1KB -lt 4GB) {
        throw 'Buffer-placement trial needs at least 4 GiB free physical RAM before launch.'
    }
}
$options = @{
    Exe = $Exe; Runtime = $Runtime; Build = 'diag'
    Machine = '4060'; Console = 'series-s'; Dlss = 'balanced'
    Performance = 'current'; GpuBcpack = 'off'
    WarmPipelines = $true; PrimePipelines = $false
    More = $more; ShowSettings = (-not $Launch.IsPresent)
}
& (Join-Path $PSScriptRoot 'play.ps1') @options
exit $LASTEXITCODE
