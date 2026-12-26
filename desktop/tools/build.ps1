# Build the manager, shortcut launcher and licences on the same machine, where Cargo has the locked library sources.
param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$desktop = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $SkipBuild) {
    Push-Location $desktop
    try {
        cargo build --locked --release -p qaqr --features installed
        if ($LASTEXITCODE -ne 0) { throw 'The build failed' }
    } finally { Pop-Location }
}
& (Join-Path $PSScriptRoot 'licenses.ps1') -Output (Join-Path $desktop 'target\release\LICENSES.txt')
