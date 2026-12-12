param([switch]$PortableOnly)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
$version=(Get-Content -LiteralPath (Join-Path $root 'src-tauri/tauri.conf.json') -Raw | ConvertFrom-Json).version
if ($version -notmatch '^\d+\.\d+\.\d+(?:-beta\.\d+)?$') {throw 'Expected a semantic version'}
$target=Join-Path $root 'src-tauri/target/release'
& node (Join-Path $PSScriptRoot 'check-manifest.mjs') (Join-Path $target 'ltv-drop.exe')
if ($LASTEXITCODE -ne 0) {throw 'Application manifest check failed'}
$release=Join-Path $root 'release'
$name="LTV-Drop-$version-win64"
$folder=Join-Path $release "$name-portable"
New-Item -ItemType Directory -Force -Path $folder | Out-Null
Copy-Item -LiteralPath (Join-Path $target 'ltv-drop.exe') -Destination (Join-Path $folder 'LTV Drop.exe') -Force
$loader=Join-Path $target 'WebView2Loader.dll'
if(Test-Path -LiteralPath $loader){Copy-Item -LiteralPath $loader -Destination $folder -Force}
foreach($entry in 'resources','notices'){
    $dest=Join-Path $folder $entry
    New-Item -ItemType Directory -Force -Path $dest | Out-Null
    $source=if ($entry -eq 'resources'){Join-Path $root 'src-tauri/resources'} else {Join-Path $root 'notices'}
    if(Get-ChildItem -LiteralPath $source -File | Where-Object { $_.Name -match 'cookies|\.dpapi$' }){
        throw "Unexpected session data in $entry. Check the package contents."
    }
    Get-ChildItem -LiteralPath $source -File | Copy-Item -Destination $dest -Force
}
Copy-Item -LiteralPath (Join-Path $root 'START.txt') -Destination $folder -Force
$zip=Join-Path $release "$name-portable.zip"
# Explicitly select only application files. Never package user downloads or logs.
$files=@('LTV Drop.exe','START.txt')
if(Test-Path -LiteralPath $loader){$files+='WebView2Loader.dll'}
$files+=@(Get-ChildItem -LiteralPath (Join-Path $root 'src-tauri/resources') -File | ForEach-Object {"resources/$($_.Name)"})
$files+=@(Get-ChildItem -LiteralPath (Join-Path $root 'notices') -File | ForEach-Object {"notices/$($_.Name)"})
$base=Split-Path $folder -Leaf
$relative=$files | ForEach-Object {"$base/$_"}
& tar.exe -a -cf $zip -C $release @relative
if ($LASTEXITCODE -ne 0){throw 'ZIP failed'}
$artifacts=@($zip)
if(!$PortableOnly){
    $setup=Join-Path $release "$name-setup.exe"
    Copy-Item -LiteralPath (Join-Path $target "bundle/nsis/LTV Drop_$($version)_x64-setup.exe") -Destination $setup -Force
    $artifacts+=$setup
}
$checksum=if($version.Contains('-')){"$name-SHA256SUMS.txt"}else{'SHA256SUMS.txt'}
$artifacts | ForEach-Object { "$((Get-FileHash -LiteralPath $_).Hash.ToLowerInvariant())  $(Split-Path $_ -Leaf)" } | Set-Content -LiteralPath (Join-Path $release $checksum) -Encoding ascii
Get-Item -LiteralPath $artifacts | Select-Object Name,Length
