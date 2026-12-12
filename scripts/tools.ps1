# Download the official Windows programs, checking the archives before extraction.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$cache = Join-Path $root '.build'
$tools = Join-Path $root 'src-tauri/resources'
New-Item -ItemType Directory -Force -Path $cache,$tools | Out-Null

function Get-LtvReleaseFile([string]$Repo,[string]$Version,[string]$Asset,[string]$Hash) {
    $file = Join-Path $cache $Asset
    if ((Test-Path -LiteralPath $file) -and (Get-FileHash -LiteralPath $file).Hash -eq $Hash) { return $file }
    if ($Version -eq 'latest') {
        # The FFmpeg maintainers rotate their "latest" archive in place.
        $info = & curl.exe -fsSL --retry 3 "https://api.github.com/repos/$Repo/releases/latest"
        if ($LASTEXITCODE -ne 0) {throw "GitHub release metadata failed for $Repo"}
        $entry = ($info | Out-String | ConvertFrom-Json).assets | Where-Object name -eq $Asset
        if ($entry.digest -notmatch '^sha256:([a-f0-9]{64})$') {throw 'Expected SHA-256 from the official GitHub release'}
        $Hash=$Matches[1]
        $Version=($info | Out-String | ConvertFrom-Json).tag_name
        if ((Test-Path -LiteralPath $file) -and (Get-FileHash -LiteralPath $file).Hash -eq $Hash) { return $file }
    }
    & curl.exe -fsSL --retry 3 --connect-timeout 20 "https://github.com/$Repo/releases/download/$Version/$Asset" -o "$file.part"
    if ($LASTEXITCODE -ne 0 -or (Get-FileHash -LiteralPath "$file.part").Hash -ne $Hash) {throw "Download or checksum failed for $Asset"}
    Move-Item -Force -LiteralPath "$file.part" -Destination $file
    return $file
}
$yt = Get-LtvReleaseFile 'yt-dlp/yt-dlp' '2026.12.06' 'yt-dlp.exe' 'ac8abef21e2c2a6a341cff7969b05497aad40390b22beb5ab1bd1cdcf8792df5'
$deno = Get-LtvReleaseFile 'denoland/deno' 'v2.9.9' 'deno-x86_64-pc-windows-msvc.zip' 'efdeb5d780faba02b4af2dddaaae6b360c188f97f0e43774df56e0240b7aeade'
$ffmpeg = Get-LtvReleaseFile 'yt-dlp/FFmpeg-Builds' 'latest' 'ffmpeg-master-latest-win64-gpl-shared.zip' '9886852f3d5bff370bd01eb01dad23f357486f46ca0f30d9276b375c2ca8ab1b'
Copy-Item -LiteralPath $yt -Destination $tools -Force
& tar.exe -xf $deno -C $tools deno.exe
if ($LASTEXITCODE -ne 0) {throw 'Deno unzip failed'}
& tar.exe -xf $ffmpeg -C $cache
if ($LASTEXITCODE -ne 0) {throw 'FFmpeg unzip failed'}
$bin=Join-Path $cache 'ffmpeg-master-latest-win64-gpl-shared/bin'
Get-ChildItem -LiteralPath $bin -File | Where-Object {$_.Extension -eq '.dll' -or $_.Name -in 'ffmpeg.exe','ffprobe.exe'} | Copy-Item -Destination $tools -Force
foreach ($program in 'ffmpeg.exe','ffprobe.exe','yt-dlp.exe','deno.exe') {
    $flag=if ($program -like 'ff*') {'-version'} else {'--version'}
    & (Join-Path $tools $program) $flag | Select-Object -First 1
    if ($LASTEXITCODE -ne 0){throw "$program did not start"}
}
