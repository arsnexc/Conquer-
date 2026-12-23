# Download the official Stockfish 19 Windows x86-64 build and place
# stockfish.exe inside $DestinationDir (next to Conquer.exe).
#
# Usage:  ./scripts/download-stockfish.ps1 -DestinationDir ./dist
#
# Stockfish is released as prebuilt zips on GitHub:
#   https://github.com/official-stockfish/Stockfish/releases/tag/sf_19
# The release archive is large (~80 MB) and contains a nested folder; this
# script finds stockfish.exe wherever it landed and copies it out.
# If the sf_19 tag is unavailable it falls back to the latest release.
# Pass -Token (e.g. $env:GH_TOKEN in CI) to avoid anonymous API rate limits.

param(
    [Parameter(Mandatory = $true)]
    [string]$DestinationDir,

    [string]$Tag = "sf_19",

    [string]$Token = $env:GH_TOKEN
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$headers = @{}
if ($Token) {
    $headers["Authorization"] = "Bearer $Token"
    $headers["Accept"] = "application/vnd.github+json"
    $headers["X-GitHub-Api-Version"] = "2022-11-28"
}

function Get-StockfishAssetUrl([string]$tag) {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/official-stockfish/Stockfish/releases/tags/$tag" -Headers $headers
    $asset = $release.assets |
        Where-Object { $_.name -like "stockfish-windows-x86-64-universal.zip" } |
        Select-Object -First 1
    if (-not $asset) {
        throw "No stockfish-windows-x86-64-universal.zip asset in release '$tag'"
    }
    return $asset.browser_download_url
}

try {
    $url = Get-StockfishAssetUrl $Tag
} catch {
    Write-Warning "Could not fetch release '$Tag' ($($_.Exception.Message)); falling back to the latest Stockfish release."
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/official-stockfish/Stockfish/releases/latest" -Headers $headers
    $asset = $release.assets |
        Where-Object { $_.name -like "stockfish-windows-x86-64-universal.zip" } |
        Select-Object -First 1
    if (-not $asset) { throw "No Windows x86-64 asset in the latest Stockfish release." }
    $url = $asset.browser_download_url
}

Write-Host "Downloading Stockfish from $url"
$zipPath = Join-Path $env:TEMP "stockfish-windows-x86-64-universal.zip"
# curl.exe is more reliable than Invoke-WebRequest for large files on runners.
& curl.exe -L --fail --retry 3 -o $zipPath $url
if ($LASTEXITCODE -ne 0) {
    throw "curl.exe failed to download Stockfish (exit code $LASTEXITCODE)"
}

$extractDir = Join-Path $env:TEMP "stockfish-extract"
if (Test-Path $extractDir) { Remove-Item -Recurse -Force $extractDir }
New-Item -ItemType Directory -Force -Path $extractDir | Out-Null
Expand-Archive -Path $zipPath -DestinationPath $extractDir -Force

# Stockfish universal builds have shipped the binary under a few different
# names (stockfish.exe, stockfish-*-win-x86-64-*.exe, ...). Prefer anything
# whose name contains "stockfish", fall back to the only .exe in the archive.
Write-Host "Extracted files:"
Get-ChildItem -Path $extractDir -Recurse -File | ForEach-Object { Write-Host "  $($_.FullName) ($($_.Length) bytes)" }
$engine = Get-ChildItem -Path $extractDir -Recurse -File -Filter "*.exe" |
    Where-Object { $_.Name -like "*stockfish*" } |
    Select-Object -First 1
if (-not $engine) {
    $allExes = Get-ChildItem -Path $extractDir -Recurse -File -Filter "*.exe"
    if ($allExes.Count -eq 1) { $engine = $allExes[0] }
}
if (-not $engine) { throw "No stockfish .exe found inside the downloaded archive." }

New-Item -ItemType Directory -Force -Path $DestinationDir | Out-Null
$dest = Join-Path $DestinationDir "stockfish.exe"
Copy-Item -Path $engine.FullName -Destination $dest -Force
Write-Host "Stockfish installed: $dest ($((Get-Item $dest).Length) bytes)"
