# Release helper for Digital RS (PLAT-07).
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/release.ps1 -Version 0.1.0
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/release.ps1 -Version 0.1.0 -Tag -Push
#   $env:GITHUB_TOKEN = '...'; powershell -NoProfile -ExecutionPolicy Bypass -File scripts/release.ps1 -Version 0.1.0 -GitHubRelease
#
# Steps: verify CHANGELOG entry -> build release -> package (installer + portable zip)
#        -> create annotated git tag -> optionally push -> optionally create a GitHub Release
#        with the portable zip and installer attached.
param(
    [string]$Version = '',
    [string]$Repo = 'zsf0201/digital-rs',
    [switch]$SkipBuild,
    [switch]$SkipPackage,
    [switch]$Tag,
    [switch]$Push,
    [switch]$GitHubRelease
)

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$DistDir = Join-Path $Root 'dist'

function Write-Step([string]$Message) {
    Write-Host "==> $Message" -ForegroundColor Cyan
}

if (-not $Version) {
    $cargoToml = Get-Content -LiteralPath (Join-Path $Root 'Cargo.toml') -Raw -Encoding UTF8
    $m = [regex]::Match($cargoToml, '(?ms)\[workspace\.package\].*?^\s*version\s*=\s*"([^"]+)"')
    if (-not $m.Success) { throw 'cannot read [workspace.package] version from Cargo.toml' }
    $Version = $m.Groups[1].Value
}
if ($Version -notmatch '^\d+\.\d+\.\d+([.-][0-9A-Za-z.-]+)?$') {
    throw "invalid version '$Version' (expected SemVer like 0.1.0)"
}
$tag = "v$Version"
Write-Host "Digital RS release: version=$Version tag=$tag repo=$Repo"

# --- changelog check ---------------------------------------------------------
$changelog = Join-Path $Root 'CHANGELOG.md'
if (-not (Test-Path -LiteralPath $changelog -PathType Leaf)) {
    throw "missing CHANGELOG.md"
}
$changelogText = Get-Content -LiteralPath $changelog -Raw -Encoding UTF8
if ($changelogText -notmatch [regex]::Escape("[$Version]")) {
    throw "CHANGELOG.md has no [$Version] section; add release notes before tagging"
}

# --- build -------------------------------------------------------------------
if (-not $SkipBuild) {
    Write-Step 'Building release binary (cargo build -p digital-rs --release --locked)'
    Push-Location $Root
    try {
        & cargo build -p digital-rs --release --locked
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
    } finally {
        Pop-Location
    }
}

# --- package -----------------------------------------------------------------
if (-not $SkipPackage) {
    Write-Step 'Packaging (installer + portable zip)'
    & (Join-Path $PSScriptRoot 'package.ps1') -Version $Version -RequireInstaller
    if ($LASTEXITCODE -ne 0) { throw "package.ps1 failed with exit code $LASTEXITCODE" }
}

$portableZip = Join-Path $DistDir "Digital-RS-$Version-portable-win64.zip"
$setupExe = Join-Path $DistDir "Digital-RS-$Version-setup.exe"
$assets = @()
foreach ($f in @($portableZip, $setupExe)) {
    if (Test-Path -LiteralPath $f -PathType Leaf) { $assets += $f }
}
if ($assets.Count -eq 0) {
    Write-Warning "no package artifacts found in $DistDir (run without -SkipPackage)"
}

# --- git tag -----------------------------------------------------------------
if ($Tag) {
    $existing = & git -C $Root tag --list $tag
    if ($existing) {
        Write-Host "    tag $tag already exists"
    } else {
        Write-Step "Creating annotated tag $tag"
        & git -C $Root tag -a $tag -m "Digital-RS $Version"
        if ($LASTEXITCODE -ne 0) { throw "git tag failed with exit code $LASTEXITCODE" }
    }
}

if ($Push) {
    Write-Step 'Pushing main and tags'
    & git -C $Root push origin main
    if ($LASTEXITCODE -ne 0) { throw "git push origin main failed with exit code $LASTEXITCODE" }
    if ($Tag) {
        & git -C $Root push origin $tag
        if ($LASTEXITCODE -ne 0) { throw "git push origin $tag failed with exit code $LASTEXITCODE" }
    }
}

# --- GitHub release ----------------------------------------------------------
if ($GitHubRelease) {
    $token = $env:GITHUB_TOKEN
    if (-not $token) { throw 'GITHUB_TOKEN is required for -GitHubRelease' }
    $notesFile = Join-Path $Root 'RELEASE_NOTES.md'
    $body = if (Test-Path -LiteralPath $notesFile -PathType Leaf) {
        Get-Content -LiteralPath $notesFile -Raw -Encoding UTF8
    } else {
        "Digital-RS $Version"
    }
    $headers = @{
        Authorization          = "Bearer $token"
        Accept                 = 'application/vnd.github+json'
        'X-GitHub-Api-Version' = '2022-11-28'
        'User-Agent'           = 'digital-rs-release-script'
    }
    Write-Step "Creating GitHub Release $tag on $Repo"
    $payload = @{
        tag_name   = $tag
        name       = "Digital-RS $Version"
        body       = $body
        draft      = $false
        prerelease = $false
    } | ConvertTo-Json -Depth 4
    $release = Invoke-RestMethod -Method Post -Uri "https://api.github.com/repos/$Repo/releases" -Headers $headers -Body $payload -ContentType 'application/json; charset=utf-8'
    foreach ($asset in $assets) {
        $name = Split-Path -Leaf $asset
        Write-Step "Uploading $name"
        $uploadUri = "https://uploads.github.com/repos/$Repo/releases/$($release.id)/assets?name=$([uri]::EscapeDataString($name))"
        $bytes = [System.IO.File]::ReadAllBytes($asset)
        Invoke-RestMethod -Method Post -Uri $uploadUri -Headers $headers -Body $bytes -ContentType 'application/octet-stream' | Out-Null
    }
    Write-Host "    release: $($release.html_url)"
}

Write-Step 'Release complete'
foreach ($f in $assets) {
    $item = Get-Item -LiteralPath $f
    Write-Host ("    {0}  ({1:N2} MB)" -f $item.FullName, ($item.Length / 1MB))
}
exit 0
