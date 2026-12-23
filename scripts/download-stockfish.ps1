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

param(
    [Parameter(Mandatory = $true)]
    [string]$DestinationDir,

    [string]$Tag = "sf_19"
)

$ErrorActionPreference = "Stop"

function Get-StockfishAssetUrl([string]$tag) {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/official-stockfish/Stockfish/releases/tags/$tag"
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
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/official-stockfish/Stockfish/releases/latest"
    $asset = $release.assets |
        Where-Object { $_.name -like "stockfish-windows-x86-64-universal.zip" } |
        Select-Object -First 1
    if (-not $asset) { throw "No Windows x86-64 asset in the latest Stockfish release." }
    $url = $asset.browser_download_url
}

Write-Host "Downloading Stockfish from $url"
$zipPath = Join-Path $env:TEMP "stockfish-windows-x86-64-universal.zip"
Invoke-WebRequest -Uri $url -OutFile $zipPath

$extractDir = Join-Path $env:TEMP "stockfish-extract"
if (Test-Path $extractDir) { Remove-Item -Recurse -Force $extractDir }
New-Item -ItemType Directory -Force -Path $extractDir | Out-Null
Expand-Archive -Path $zipPath -DestinationPath $extractDir -Force

$engine = Get-ChildItem -Path $extractDir -Recurse -Filter "stockfish.exe" |
    Select-Object -First 1
if (-not $engine) { throw "stockfish.exe not found inside the downloaded archive." }

New-Item -ItemType Directory -Force -Path $DestinationDir | Out-Null
$dest = Join-Path $DestinationDir "stockfish.exe"
Copy-Item -Path $engine.FullName -Destination $dest -Force
Write-Host "Stockfish installed: $dest ($((Get-Item $dest).Length) bytes)"
