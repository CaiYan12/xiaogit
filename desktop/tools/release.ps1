# Stages the release asset and release notes from desktop\version.json, and
# prints (never runs) the `gh release create` command.
#
# Usage:
#   powershell -File desktop\tools\release.ps1
#
# Expects desktop\dist\xiaogit-desktop.exe to exist (run desktop\tools\build.ps1
# after changing version.json). Creates:
#   desktop\dist\xiaogit-desktop-v<display>.exe
#   desktop\dist\release-notes-v<display>.md
$ErrorActionPreference = 'Stop'

$desktopDir = Split-Path -Parent $PSScriptRoot
$repoRoot = Split-Path -Parent $desktopDir

$raw = Get-Content (Join-Path $desktopDir 'version.json') -Raw -Encoding UTF8
$json = $raw | ConvertFrom-Json
$upstream = [string]$json.upstream
$revision = [int]$json.revision

if ($upstream -notmatch '^\d+\.\d+\.\d+$') {
    Write-Error "version.json: `"upstream`" must be three numeric parts, got `"$upstream`""
    exit 1
}
if ($revision -lt 0 -or $revision -gt 65535) {
    Write-Error "version.json: `"revision`" must fit in 16 bits, got $revision"
    exit 1
}

$display = if ($revision -eq 0) { $upstream } else { "$upstream.$revision" }
$fileVersion = "$upstream.$revision"

$distDir = Join-Path $desktopDir 'dist'
$source = Join-Path $distDir 'xiaogit-desktop.exe'
if (-not (Test-Path $source)) {
    Write-Error "Missing $source — run powershell -File desktop\tools\build.ps1 first"
    exit 1
}

# The built exe must match version.json: --version and the Windows file version.
$reported = (& $source --version | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $reported -ne $display) {
    Write-Error "Built exe reports version `"$reported`", expected `"$display`" — rebuild with build.ps1"
    exit 1
}
$vi = (Get-Item $source).VersionInfo
$actualFileVersion = "$($vi.FileMajorPart).$($vi.FileMinorPart).$($vi.FileBuildPart).$($vi.FilePrivatePart)"
if ($actualFileVersion -ne $fileVersion) {
    Write-Error "Built exe file version is `"$actualFileVersion`", expected `"$fileVersion`" — rebuild with build.ps1"
    exit 1
}

$assetName = "xiaogit-desktop-v$display.exe"
$asset = Join-Path $distDir $assetName
Copy-Item -Force $source $asset

$upstreamCommit = (& git -C $repoRoot rev-parse --short main).Trim()
if ($LASTEXITCODE -ne 0) {
    Write-Error "Could not resolve upstream base commit from local main branch"
    exit 1
}
$upstreamSubject = (& git -C $repoRoot log -1 --format=%s main).Trim()

$notesPath = Join-Path $distDir "release-notes-v$display.md"
$notes = @(
    "小Git书桌面版 v$display"
    ""
    "- 上游基线：$upstreamCommit（$upstreamSubject）"
    "- 桌面修订号：$revision"
    "- Windows 文件版本：$fileVersion"
) -join "`n"
# Write UTF-8 without BOM (works in both Windows PowerShell 5.1 and PowerShell 7).
[System.IO.File]::WriteAllText($notesPath, $notes + "`n", [System.Text.UTF8Encoding]::new($false))

$assetRel = "desktop\dist\$assetName"
$notesRel = "desktop\dist\release-notes-v$display.md"
Write-Host "Asset: $asset"
Write-Host "Notes: $notesPath"
Write-Host ''
Write-Host 'Create the GitHub Release yourself (this script does not run gh).'
Write-Host "Run from $repoRoot :"
Write-Host "gh release create v$display -R CaiYan12/xiaogit `"$assetRel`" --title `"v$display`" --notes-file `"$notesRel`""
