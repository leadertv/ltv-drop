param([switch]$OnlineTest)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
Set-Location -LiteralPath $root
$work=Join-Path $root '.build'
if (Test-Path -LiteralPath "$work/cargo/bin/cargo.exe"){
    $env:RUSTUP_HOME="$work\rustup"
    $env:CARGO_HOME="$work\cargo"
    $env:PATH="$work\cargo\bin;$work\mingw64\bin;$env:PATH"
}
function Invoke-LtvCommand([string]$Program,[string[]]$Arguments){
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0){throw "$Program failed with code $LASTEXITCODE"}
}
if(Test-Path -LiteralPath "$work/package/bin/npm-cli.js"){
    Invoke-LtvCommand 'node' @("$work/package/bin/npm-cli.js",'ci','--no-fund','--no-audit')
}else{
    Invoke-LtvCommand 'npm.cmd' @('ci','--no-fund','--no-audit')
}
& "$PSScriptRoot/tools.ps1"
# The title bar and the Windows executable share the same SVG.
Invoke-LtvCommand 'node' @('node_modules/@tauri-apps/cli/tauri.js','icon','public/mark.svg','-o',"$work/icons")
foreach($icon in 'icon.ico','icon.png'){
    Copy-Item -LiteralPath "$work/icons/$icon" -Destination "$root/src-tauri/icons/$icon" -Force
}
Invoke-LtvCommand 'node' @('node_modules/svelte-check/bin/svelte-check','--tsconfig','./tsconfig.json')
Invoke-LtvCommand 'node' @('--experimental-strip-types','--test','scripts/media.test.mjs')
Invoke-LtvCommand 'node' @('node_modules/vite/bin/vite.js','build')
$cargoArgs=@('--locked','--release','--features','custom-protocol','--manifest-path','src-tauri/Cargo.toml')
$testArgs=@('test')+$cargoArgs
if($OnlineTest){$testArgs+=@('--','--include-ignored','--skip','signed_package')}
Invoke-LtvCommand 'cargo' $testArgs
Invoke-LtvCommand 'cargo' (@('build')+$cargoArgs)
Invoke-LtvCommand 'node' @('scripts/check-manifest.mjs')
Invoke-LtvCommand 'node' @('node_modules/@tauri-apps/cli/tauri.js','bundle','--ci','--bundles','nsis')
& "$PSScriptRoot/package.ps1"
