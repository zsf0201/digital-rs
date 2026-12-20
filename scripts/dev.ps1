# Development helper for Digital-RS (Windows PowerShell).
# Dot-source it in your current shell:   . .\scripts\dev.ps1
# Then run cargo as usual, e.g.          cargo run -p digital-rs

$env:Path = "C:\Users\zhang\.cargo\bin;$env:Path"
if (Test-Path 'E:\') {
    $env:CARGO_TARGET_DIR = 'E:\digital-rs-target'
}
$env:RUST_BACKTRACE = if ($env:RUST_BACKTRACE) { $env:RUST_BACKTRACE } else { '1' }

Write-Host "dev env ready: target=$env:CARGO_TARGET_DIR"
