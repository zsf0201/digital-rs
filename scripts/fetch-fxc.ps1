# Fetches fxc.exe and d3dcompiler_47.dll (needed by gpui_renderer_d3d11's HLSL
# build step) from Microsoft's Windows SDK NuGet package into .tools/fxc.
# Only needed on Windows machines without Visual Studio / Windows SDK installed.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dest = Join-Path $root '.tools\fxc'
$pkgVersion = '10.0.26100.9457'
$url = "https://api.nuget.org/v3-flatcontainer/microsoft.windows.sdk.cpp/$pkgVersion/microsoft.windows.sdk.cpp.$pkgVersion.nupkg"
$tmp = Join-Path $root '.tools\winsdk-cpp.nupkg'

New-Item -ItemType Directory -Force -Path $dest, (Split-Path $tmp) | Out-Null
if (-not (Test-Path $tmp)) {
    Write-Host "Downloading $url ..."
    Invoke-WebRequest -Uri $url -OutFile $tmp -UseBasicParsing
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::OpenRead($tmp)
try {
    $want = @{
        'fxc.exe'            = '^c/bin/[^/]+/x64/fxc\.exe$'
        'd3dcompiler_47.dll' = '^c/Redist/D3D/x64/d3dcompiler_47\.dll$'
    }
    foreach ($name in $want.Keys) {
        $entry = $zip.Entries | Where-Object { $_.FullName -match $want[$name] } | Select-Object -First 1
        if (-not $entry) { throw "Entry for $name not found in package" }
        $out = Join-Path $dest $name
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $out, $true)
        Write-Host "extracted $($entry.FullName) -> $out"
    }
} finally {
    $zip.Dispose()
}
Write-Host 'Done. .cargo/config.toml points GPUI_FXC_PATH at .tools/fxc/fxc.exe.'
