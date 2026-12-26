# One-click Windows packaging for Digital RS.
#
#   cargo build -p digital-rs --release --locked
#   -> rcedit (icon + version resources)
#   -> NSIS installer (per-user, no admin)
#   -> portable zip
#   -> smoke test
#   -> dist/
#
# Tool lookup (override with parameters or environment variables):
#   rcedit : -RceditPath | RCEDIT_PATH | E:\digital-rs-target\packaging\rcedit-x64.exe
#            | packaging\tools\rcedit-x64.exe | PATH
#   NSIS   : -NsisDir | NSIS_DIR | E:\digital-rs-target\packaging\nsis-3.10
#            | C:\Program Files (x86)\NSIS | PATH
#
# Missing rcedit/NSIS degrades gracefully with a warning unless -RequireInstaller
# is given (CI uses -RequireInstaller).
param(
    [string]$Version = '',
    [string]$ExePath = '',
    [string]$ExamplesDir = '',
    [string]$LibDir = '',
    [string]$DocuDir = '',
    [string]$OutDir = '',
    [string]$RceditPath = '',
    [string]$NsisDir = '',
    [switch]$SkipBuild,
    [switch]$SkipInstaller,
    [switch]$SkipPortable,
    [switch]$SkipSmoke,
    [switch]$RequireInstaller,
    [switch]$GuiSmoke
)

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$PackagingDir = Join-Path $Root 'packaging'
$IconPath = Join-Path $PackagingDir 'assets\digital-rs.ico'
$ReadmeTemplate = Join-Path $PackagingDir 'README.txt'
$NsiPath = Join-Path $PackagingDir 'installer.nsi'

function Write-Step([string]$Message) {
    Write-Host "==> $Message" -ForegroundColor Cyan
}

function Resolve-FullPath([string]$Path) {
    if ([System.IO.Path]::IsPathRooted($Path)) {
        return [System.IO.Path]::GetFullPath($Path)
    }
    return [System.IO.Path]::GetFullPath((Join-Path $Root $Path))
}

function Resolve-Tool([string]$Explicit, [string]$EnvName, [string[]]$Candidates, [string]$ExeName) {
    if ($Explicit) {
        if (Test-Path -LiteralPath $Explicit -PathType Leaf) { return (Resolve-Path -LiteralPath $Explicit).Path }
        $joined = Join-Path $Explicit $ExeName
        if (Test-Path -LiteralPath $joined -PathType Leaf) { return (Resolve-Path -LiteralPath $joined).Path }
        throw "configured tool not found: $Explicit"
    }
    if ($EnvName) {
        $envValue = [Environment]::GetEnvironmentVariable($EnvName)
        if ($envValue) {
            if (Test-Path -LiteralPath $envValue -PathType Leaf) { return (Resolve-Path -LiteralPath $envValue).Path }
            $joined = Join-Path $envValue $ExeName
            if (Test-Path -LiteralPath $joined -PathType Leaf) { return (Resolve-Path -LiteralPath $joined).Path }
        }
    }
    foreach ($candidate in $Candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
            return (Resolve-Path -LiteralPath $candidate).Path
        }
    }
    $cmd = Get-Command $ExeName -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    return $null
}

function Resolve-BundleDir([string]$Explicit, [string]$EnvName, [string]$Reference, [string]$Local) {
    if ($Explicit) {
        if (-not (Test-Path -LiteralPath $Explicit -PathType Container)) {
            throw "bundle directory not found: $Explicit"
        }
        return (Resolve-Path -LiteralPath $Explicit).Path
    }
    if ($EnvName) {
        $envValue = [Environment]::GetEnvironmentVariable($EnvName)
        if ($envValue -and (Test-Path -LiteralPath $envValue -PathType Container)) {
            return (Resolve-Path -LiteralPath $envValue).Path
        }
    }
    if ($Reference -and (Test-Path -LiteralPath $Reference -PathType Container)) {
        return (Resolve-Path -LiteralPath $Reference).Path
    }
    if ($Local -and (Test-Path -LiteralPath $Local -PathType Container)) {
        return (Resolve-Path -LiteralPath $Local).Path
    }
    return $null
}

function Copy-BundleDir([string]$Source, [string]$Destination) {
    New-Item -ItemType Directory -Force -Path $Destination | Out-Null
    Copy-Item -Path (Join-Path $Source '*') -Destination $Destination -Recurse -Force
    $count = (Get-ChildItem -LiteralPath $Destination -Recurse -File | Measure-Object).Count
    return $count
}

function Format-Size([long]$Bytes) {
    if ($Bytes -ge 1MB) { return ('{0:N2} MB' -f ($Bytes / 1MB)) }
    if ($Bytes -ge 1KB) { return ('{0:N1} KB' -f ($Bytes / 1KB)) }
    return "$Bytes B"
}

# --- cargo on PATH -----------------------------------------------------------
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if (Test-Path -LiteralPath (Join-Path $cargoBin 'cargo.exe')) {
        $env:Path = "$cargoBin;$env:Path"
    } else {
        throw 'cargo not found on PATH (install Rust or add %USERPROFILE%\.cargo\bin)'
    }
}

# --- version -----------------------------------------------------------------
if (-not $Version) {
    $cargoToml = Get-Content -LiteralPath (Join-Path $Root 'Cargo.toml') -Raw -Encoding UTF8
    $m = [regex]::Match($cargoToml, '(?ms)\[workspace\.package\].*?^\s*version\s*=\s*"([^"]+)"')
    if (-not $m.Success) { throw 'cannot read [workspace.package] version from Cargo.toml' }
    $Version = $m.Groups[1].Value
}
if ($Version -notmatch '^\d+\.\d+\.\d+([.-][0-9A-Za-z.-]+)?$') {
    throw "invalid version '$Version' (expected SemVer like 0.1.0)"
}
$numeric = ($Version -split '[.-]')[0..2] -join '.'
$Version4 = "$numeric.0"

if (-not $OutDir) { $OutDir = Join-Path $Root 'dist' }
$OutDir = Resolve-FullPath $OutDir
$StageDir = Join-Path $OutDir 'stage'
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

Write-Host "Digital RS packaging: version=$Version root=$Root out=$OutDir"

# --- build -------------------------------------------------------------------
$exe = ''
if ($ExePath) {
    $exe = Resolve-FullPath $ExePath
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw "exe not found: $exe" }
    Write-Step "Using existing executable $exe"
} elseif ($SkipBuild) {
    if ($env:CARGO_TARGET_DIR) {
        $exe = Join-Path $env:CARGO_TARGET_DIR 'release\digital-rs.exe'
    } else {
        $exe = Join-Path $Root 'target\release\digital-rs.exe'
    }
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw "release exe not found: $exe" }
    Write-Step "Skipping build; using $exe"
} else {
    Write-Step 'Building release binary (cargo build -p digital-rs --release --locked)'
    Push-Location $Root
    try {
        & cargo build -p digital-rs --release --locked
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
    } finally {
        Pop-Location
    }
    if ($env:CARGO_TARGET_DIR) {
        $exe = Join-Path $env:CARGO_TARGET_DIR 'release\digital-rs.exe'
    } else {
        $exe = Join-Path $Root 'target\release\digital-rs.exe'
    }
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw "release exe not found after build: $exe" }
}

# --- stage -------------------------------------------------------------------
Write-Step "Staging into $StageDir"
if (Test-Path -LiteralPath $StageDir) { Remove-Item -LiteralPath $StageDir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null

$stagedExe = Join-Path $StageDir 'digital-rs.exe'
Copy-Item -LiteralPath $exe -Destination $stagedExe -Force
foreach ($name in @('LICENSE', 'NOTICE')) {
    $src = Join-Path $Root $name
    if (-not (Test-Path -LiteralPath $src -PathType Leaf)) { throw "missing $name in repository root" }
    Copy-Item -LiteralPath $src -Destination (Join-Path $StageDir $name) -Force
}
$readmeText = [System.IO.File]::ReadAllText($ReadmeTemplate, [System.Text.Encoding]::UTF8)
$readmeText = $readmeText.Replace('{{VERSION}}', $Version)
[System.IO.File]::WriteAllText((Join-Path $StageDir 'README.txt'), $readmeText, (New-Object System.Text.UTF8Encoding($false)))

$examplesSrc = Resolve-BundleDir $ExamplesDir 'DIGITAL_RS_EXAMPLES' 'D:\digital-ref\Digital-v0.31\Digital\examples' (Join-Path $Root 'examples')
$libSrc = Resolve-BundleDir $LibDir 'DIGITAL_RS_LIB_DIR' 'D:\digital-ref\Digital-v0.31\Digital\lib' (Join-Path $Root 'lib')
$docuSrc = Resolve-BundleDir $DocuDir 'DIGITAL_RS_DOCU_DIR' 'D:\digital-ref\Digital-v0.31\Digital\docu' (Join-Path $Root 'docu')

$haveExamples = $false
$haveLib = $false
$haveDocu = $false
if ($examplesSrc) {
    $n = Copy-BundleDir $examplesSrc (Join-Path $StageDir 'examples')
    $haveExamples = $n -gt 0
    Write-Host "    examples: $examplesSrc ($n files)"
} else {
    Write-Warning 'examples directory not found; package will not include examples/'
}
if ($libSrc) {
    $n = Copy-BundleDir $libSrc (Join-Path $StageDir 'lib')
    $haveLib = $n -gt 0
    Write-Host "    lib: $libSrc ($n files)"
} else {
    Write-Warning 'lib directory not found; package will not include lib/'
}
if ($docuSrc) {
    $n = Copy-BundleDir $docuSrc (Join-Path $StageDir 'docu')
    $haveDocu = $n -gt 0
    Write-Host "    docu: $docuSrc ($n files)"
} else {
    Write-Warning 'docu directory not found; package will not include docu/'
}

# --- rcedit ------------------------------------------------------------------
$rcedit = Resolve-Tool $RceditPath 'RCEDIT_PATH' @(
    'E:\digital-rs-target\packaging\rcedit-x64.exe',
    (Join-Path $PackagingDir 'tools\rcedit-x64.exe')
) 'rcedit-x64.exe'
if ($rcedit) {
    Write-Step "Writing icon and version resources with $rcedit"
    $rceditArgs = @(
        $stagedExe,
        '--set-icon', $IconPath,
        '--set-version-string', 'FileDescription', 'Digital RS',
        '--set-version-string', 'ProductName', 'Digital RS',
        '--set-version-string', 'CompanyName', 'zsf0201',
        '--set-version-string', 'LegalCopyright', 'GPL-3.0-or-later; based on Digital by Helmut Neemann',
        '--set-version-string', 'OriginalFilename', 'digital-rs.exe',
        '--set-version-string', 'InternalName', 'digital-rs',
        '--set-file-version', $Version4,
        '--set-product-version', $Version4
    )
    & $rcedit @rceditArgs
    if ($LASTEXITCODE -ne 0) { throw "rcedit failed with exit code $LASTEXITCODE" }
} else {
    Write-Warning 'rcedit not found; skipping icon/version resource stamping (set RCEDIT_PATH or -RceditPath)'
}

# --- portable zip ------------------------------------------------------------
$portableZip = Join-Path $OutDir "Digital-RS-$Version-portable-win64.zip"
if (-not $SkipPortable) {
    Write-Step "Creating portable zip $portableZip"
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $portableRoot = Join-Path $OutDir 'portable'
    $portableDir = Join-Path $portableRoot "Digital-RS-$Version"
    if (Test-Path -LiteralPath $portableRoot) { Remove-Item -LiteralPath $portableRoot -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $portableDir | Out-Null
    Copy-Item -Path (Join-Path $StageDir '*') -Destination $portableDir -Recurse -Force
    if (Test-Path -LiteralPath $portableZip) { Remove-Item -LiteralPath $portableZip -Force }
    [System.IO.Compression.ZipFile]::CreateFromDirectory(
        $portableDir,
        $portableZip,
        [System.IO.Compression.CompressionLevel]::Optimal,
        $true
    )
    Remove-Item -LiteralPath $portableRoot -Recurse -Force
}

# --- NSIS installer ----------------------------------------------------------
$setupExe = Join-Path $OutDir "Digital-RS-$Version-setup.exe"
if (-not $SkipInstaller) {
    $makensis = Resolve-Tool $NsisDir 'NSIS_DIR' @(
        'E:\digital-rs-target\packaging\nsis-3.10\makensis.exe',
        'C:\Program Files (x86)\NSIS\makensis.exe',
        'C:\Program Files\NSIS\makensis.exe'
    ) 'makensis.exe'
    if (-not $makensis) {
        if ($RequireInstaller) {
            throw 'makensis.exe not found (set NSIS_DIR or -NsisDir)'
        }
        Write-Warning 'makensis.exe not found; skipping NSIS installer (set NSIS_DIR or -NsisDir)'
    } else {
        Write-Step "Building NSIS installer with $makensis"
        $totalBytes = (Get-ChildItem -LiteralPath $StageDir -Recurse -File | Measure-Object -Property Length -Sum).Sum
        $sizeKb = [int][math]::Ceiling($totalBytes / 1024)
        $defs = @(
            "/DAPP_VERSION=$Version",
            "/DAPP_VERSION_4=$Version4",
            "/DSTAGE_DIR=$StageDir",
            "/DOUT_FILE=$setupExe",
            "/DICON_FILE=$IconPath",
            "/DESTIMATED_SIZE_KB=$sizeKb"
        )
        if ($haveLib) { $defs += '/DHAVE_LIB=1' }
        if ($haveExamples) { $defs += '/DHAVE_EXAMPLES=1' }
        if ($haveDocu) { $defs += '/DHAVE_DOCU=1' }
        if (Test-Path -LiteralPath $setupExe) { Remove-Item -LiteralPath $setupExe -Force }
        & $makensis /V2 @defs $NsiPath
        if ($LASTEXITCODE -ne 0) { throw "makensis failed with exit code $LASTEXITCODE" }
        if (-not (Test-Path -LiteralPath $setupExe -PathType Leaf)) { throw "installer was not created: $setupExe" }
    }
}

# --- smoke -------------------------------------------------------------------
if (-not $SkipSmoke) {
    if ($haveExamples) {
        Write-Step 'Running smoke test'
        $smokeArgs = @{
            Exe      = $stagedExe
            Examples = (Join-Path $StageDir 'examples')
            RequireCli = $true
        }
        if ($haveLib) { $smokeArgs.Lib = Join-Path $StageDir 'lib' }
        if ($GuiSmoke) { $smokeArgs.Gui = $true }
        & (Join-Path $PackagingDir 'smoke.ps1') @smokeArgs
        if ($LASTEXITCODE -ne 0) { throw "smoke test failed with exit code $LASTEXITCODE" }
    } else {
        Write-Warning 'examples not staged; skipping CLI smoke test'
    }
}

# --- summary -----------------------------------------------------------------
Write-Step 'Packaging complete'
$outputs = @()
if (Test-Path -LiteralPath $setupExe) { $outputs += $setupExe }
if (Test-Path -LiteralPath $portableZip) { $outputs += $portableZip }
foreach ($f in $outputs) {
    $item = Get-Item -LiteralPath $f
    Write-Host ("    {0}  ({1})" -f $item.FullName, (Format-Size $item.Length))
}
if ($outputs.Count -eq 0) {
    Write-Warning 'no package artifacts were produced'
}
exit 0
