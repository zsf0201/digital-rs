# Renders the HTML design mockups to PNG files with headless Chrome/Edge.
# Usage: powershell -ExecutionPolicy Bypass -File scripts/render-mockups.ps1 [-Themes inkline,graphite] [-Screens editor,waveform]
param(
    [string[]]$Themes = @('inkline', 'graphite', 'blueprint', 'phosphor'),
    [string[]]$Screens = @('editor', 'waveform', 'fsm', 'tests', 'palette', 'tokens')
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$page = (Resolve-Path (Join-Path $root 'docs\design\mockups\index.html')).Path -replace '\\', '/'
$outDir = Join-Path $root 'docs\design\mockups\shots'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

$browser = @(
    "$env:ProgramFiles\Google\Chrome\Application\chrome.exe",
    "${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe",
    "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe",
    "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $browser) { throw 'No Chrome/Edge installation found.' }

$profileDir = Join-Path $env:TEMP 'dr-mockup-chrome-profile'
foreach ($theme in $Themes) {
    foreach ($screen in $Screens) {
        $out = Join-Path $outDir "$theme-$screen.png"
        $url = "file:///$page`?theme=$theme&screen=$screen"
        $args = @(
            '--headless=new', '--disable-gpu', '--hide-scrollbars', '--no-first-run', '--no-default-browser-check',
            '--force-device-scale-factor=1', '--window-size=1440,900', '--virtual-time-budget=2500',
            "--user-data-dir=$profileDir", "--screenshot=$out", $url
        )
        $proc = Start-Process -FilePath $browser -ArgumentList $args -PassThru -Wait -WindowStyle Hidden
        if (Test-Path $out) {
            Write-Host ("ok  {0,-10} {1,-9} {2} KB" -f $theme, $screen, [math]::Round((Get-Item $out).Length / 1KB, 0))
        } else {
            Write-Warning ("FAILED {0} {1} (exit {2})" -f $theme, $screen, $proc.ExitCode)
        }
    }
}
