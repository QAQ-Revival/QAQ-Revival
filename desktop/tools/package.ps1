# Builds the release program and lays out a portable folder: the program, its resources and the loader packages.
# -Program names the folder containing qaqr.exe, mira-shortcut.exe and LICENSES.txt from build.ps1.
# -Assets names the checkout whose built helper programs and local-components are taken; the default is this one.
param(
    [string]$Output = (Join-Path $PSScriptRoot '..\..\build\Mira-portable'),
    [string]$Assets = (Join-Path $PSScriptRoot '..\..'),
    [switch]$SkipBuild,
    [string]$Program,
    [switch]$Legacy
)
$ErrorActionPreference = 'Stop'
$desktop = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$repository = (Resolve-Path (Join-Path $desktop '..')).Path
$Assets = (Resolve-Path $Assets).Path
$Output = [System.IO.Path]::GetFullPath($Output)

if ($Program) {
    $Program = (Resolve-Path $Program).Path
} else {
    & (Join-Path $PSScriptRoot 'build.ps1') -SkipBuild:$SkipBuild
    $Program = Join-Path $desktop 'target\release'
}

# A folder in use holds the user's data; never build into one.
foreach ($name in 'data', 'QAQM_DownloadCache', 'QAQR_DownloadCache') {
    if (Test-Path (Join-Path $Output $name)) { throw "$Output contains user data" }
}
if (Test-Path $Output) { Remove-Item -Recurse -Force $Output }
New-Item -ItemType Directory -Force (Join-Path $Output 'resources') | Out-Null

function Copy-Tree([string]$From, [string]$To, [string[]]$Except = @()) {
    if (-not (Test-Path $From)) { throw "Missing: $From" }
    robocopy $From $To /E /XJ /MT:16 /NFL /NDL /NJH /NJS /NP $(if ($Except) { @('/XF') + $Except + @('/XD') + $Except }) | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "Copying $From failed" }
    $global:LASTEXITCODE = 0
}

# Older updaters allow only QAQ-Revival.exe at the root. They get this build under that name
# and take the regular Mira package on their next update.
$entry = if ($Legacy) { 'QAQ-Revival.exe' } else { 'Mira.exe' }
Copy-Item (Join-Path $Program 'qaqr.exe') (Join-Path $Output $entry)
if (-not $Legacy) {
    Copy-Item (Join-Path $Program 'mira-shortcut.exe') (Join-Path $Output 'QAQ-Revival.exe')
}
Copy-Item (Join-Path $repository 'LICENSE') $Output
$resources = Join-Path $Output 'resources'
Copy-Tree (Join-Path $repository 'runtime-resources') $resources @('press_f10.ps1', 'press_f10.py', 'press_hotkey.ps1', 'press_hotkey.py', 'README.md')
# Where Electron managers have their helper programs: their updater accepts files in no other place, and shortcuts in
# Steam name the bridge there.
$helpers = Join-Path $resources 'app\resources'
foreach ($name in 'mega-worker', 'steam-bridge') { Copy-Tree (Join-Path $Assets "build\helpers\$name") (Join-Path $helpers $name) }
Copy-Item (Join-Path $Assets 'node_modules\7zip-bin\win\x64\7za.exe') $helpers
Copy-Item (Join-Path $Program 'LICENSES.txt') $helpers
Copy-Tree (Join-Path $Assets 'local-components') (Join-Path $Output 'local-components') @('arknights', 'arknights-cursor', 'xxmi-installer', 'd3d11-giml.dll', 'd3d11-xxmi.dll')

$version = (Select-String -Path (Join-Path $desktop 'Cargo.toml') -Pattern '^version = "([\d.]+)"').Matches[0].Groups[1].Value

# The productName and manifest product are identifiers used by existing updaters.
# Electron managers update to this release and installed Steam bridges start it only when they find the files of
# an Electron application. The updater of this program reads its version from the same package.json.
$app = Join-Path $resources 'app'
foreach ($name in 'main\index.js', 'preload\index.js', 'renderer\index.html') {
    New-Item -ItemType File -Force (Join-Path $app "out\$name") | Out-Null
}
[ordered]@{ name = 'qaq-revival'; productName = 'QAQ-Revival'; version = $version; main = './out/main/index.js' } |
    ConvertTo-Json | Set-Content -Encoding utf8 (Join-Path $app 'package.json')

Set-Content -Encoding utf8 (Join-Path $Output 'README.txt') @"
Mira v$version

Windows x64 portable edition
Extract the entire archive into a folder and run $entry.
The executable requests administrator consent when required.
User settings: %APPDATA%\QAQ-Revival
Close the application before replacing its files.
"@

$files = [ordered]@{}
foreach ($file in Get-ChildItem -Recurse $Output | Sort-Object FullName) {
    $name = $file.FullName.Substring($Output.Length + 1).Replace('\', '/')
    if ($file.PSIsContainer) { $files[$name] = [ordered]@{ directory = $true }; continue }
    $files[$name] = [ordered]@{ size = $file.Length; sha256 = (Get-FileHash -Algorithm SHA256 $file.FullName).Hash.ToLowerInvariant() }
}
[ordered]@{ product = 'QAQ-Revival'; version = $version; architecture = 'x64'; files = $files } |
    ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8 (Join-Path $Output 'release-manifest.json')
$size = [math]::Round((Get-ChildItem -Recurse -File $Output | Measure-Object Length -Sum).Sum / 1MB)
Write-Output "$Output ($size MB, version $version)"
