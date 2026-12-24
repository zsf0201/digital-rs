# Smoke test for a staged/installed Digital RS build.
#   - CLI: runs `CLI test -circ examples\combinatorial\FullAdder.dig` and expects exit 0 + "passed".
#   - GUI (-Gui): launches the editor with FullAdder.dig, verifies the process stays alive
#     for a few seconds, then closes it. Requires an interactive desktop session.
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [string]$Examples = '',
    [string]$Lib = '',
    [switch]$Gui,
    [int]$GuiSeconds = 4,
    [switch]$RequireCli
)

$ErrorActionPreference = 'Stop'

if (-not (Test-Path -LiteralPath $Exe)) {
    throw "smoke: executable not found: $Exe"
}
$exePath = (Resolve-Path -LiteralPath $Exe).Path
$exeDir = Split-Path -Parent $exePath

if (-not $Examples) {
    $candidate = Join-Path $exeDir 'examples'
    if (Test-Path -LiteralPath $candidate) { $Examples = $candidate }
}
if (-not $Lib) {
    $candidate = Join-Path $exeDir 'lib'
    if (Test-Path -LiteralPath $candidate) { $Lib = $candidate }
}

$circ = ''
if ($Examples) {
    $candidate = Join-Path $Examples 'combinatorial\FullAdder.dig'
    if (Test-Path -LiteralPath $candidate) { $circ = $candidate }
}
if (-not $circ) {
    $ref = 'D:\digital-ref\Digital-v0.31\Digital\examples\combinatorial\FullAdder.dig'
    if (Test-Path -LiteralPath $ref) {
        $circ = $ref
        if (-not $Examples) { $Examples = Split-Path -Parent (Split-Path -Parent $ref) }
    }
}
if (-not $circ) {
    if ($RequireCli) { throw 'smoke: FullAdder.dig not found (pass -Examples)' }
    Write-Warning 'smoke: FullAdder.dig not found; skipping CLI smoke test'
    exit 0
}

$savedLib = $env:DIGITAL_RS_LIB
try {
    if ($Lib) { $env:DIGITAL_RS_LIB = $Lib }
    $output = & $exePath CLI test -circ $circ 2>&1 | Out-String
    $code = $LASTEXITCODE
} finally {
    if ($null -eq $savedLib) { Remove-Item Env:DIGITAL_RS_LIB -ErrorAction SilentlyContinue }
    else { $env:DIGITAL_RS_LIB = $savedLib }
}

if ($code -ne 0 -or $output -notmatch 'passed') {
    throw "smoke: CLI test failed (exit $code): $($output.Trim())"
}
Write-Host "smoke: CLI test passed ($([System.IO.Path]::GetFileName($circ)))"

if ($Gui) {
    $proc = Start-Process -FilePath $exePath -ArgumentList @($circ) -PassThru
    Start-Sleep -Seconds $GuiSeconds
    if ($proc.HasExited) {
        throw "smoke: GUI exited early with code $($proc.ExitCode)"
    }
    Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
    Write-Host "smoke: GUI stayed alive for ${GuiSeconds}s and was closed"
}

Write-Host 'smoke: ok'
