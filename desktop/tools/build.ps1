# Builds xiaogit-desktop (release) and copies the exe to desktop\dist\xiaogit-desktop.exe.
# Intermediate artifacts stay outside the repo: %LOCALAPPDATA%\xiaogit-desktop\cargo-target.
#
# Usage: powershell -File desktop\tools\build.ps1
$ErrorActionPreference = 'Stop'

$desktopDir = Split-Path -Parent $PSScriptRoot
$targetDir = Join-Path $env:LOCALAPPDATA 'xiaogit-desktop\cargo-target'
$env:CARGO_TARGET_DIR = $targetDir

& cargo build --release --manifest-path (Join-Path $desktopDir 'Cargo.toml')
if ($LASTEXITCODE -ne 0) {
    Write-Error "cargo build failed with exit code $LASTEXITCODE"
    exit $LASTEXITCODE
}

$exe = Join-Path $targetDir 'release\xiaogit-desktop.exe'
$distDir = Join-Path $desktopDir 'dist'
New-Item -ItemType Directory -Force -Path $distDir | Out-Null
$out = Join-Path $distDir 'xiaogit-desktop.exe'
Copy-Item -Force -Path $exe -Destination $out
Write-Host "Built $out"
