# Replaces the program files of an installation by those of a package from package.ps1. The old ones are moved to
# -Backup. What belongs to the user stays: data, downloads and the repair programs in resources\fix.
# A manager that is running goes on with its old files; the next start is the new version.
param(
    [Parameter(Mandatory)][string]$Installation,
    [string]$Package = (Join-Path $PSScriptRoot '..\..\build\QAQ-Revival-portable'),
    [Parameter(Mandatory)][string]$Backup
)
$ErrorActionPreference = 'Stop'
$Installation = (Resolve-Path $Installation).Path
$Package = (Resolve-Path $Package).Path
$Backup = [System.IO.Path]::GetFullPath($Backup)
if (-not (Test-Path (Join-Path $Installation 'QAQ-Revival.exe'))) { throw "$Installation is not an installation" }
if (-not (Test-Path (Join-Path $Package 'release-manifest.json'))) { throw "$Package is not a package" }
if (Test-Path $Backup) { throw "$Backup exists" }
if ((Split-Path -Qualifier $Backup) -ne (Split-Path -Qualifier $Installation)) { throw 'The backup has to be on the same drive' }

# Only what the package lists is copied: it may have been tried and hold data or copies of the program.
$files = (Get-Content -Raw (Join-Path $Package 'release-manifest.json') | ConvertFrom-Json -AsHashtable).files
$names = @($files.Keys | Where-Object { -not $files[$_].directory }) + 'release-manifest.json'
foreach ($name in $names) {
    if (-not (Test-Path -LiteralPath (Join-Path $Package $name))) { throw "The package lacks $name" }
}

$keep = 'data', 'QAQM_DownloadCache', 'QAQR_DownloadCache', 'resources', 'resources\fix'
$old = @(Get-ChildItem -Force $Installation) + @(Get-ChildItem -Force (Join-Path $Installation 'resources')) |
    ForEach-Object { $_.FullName.Substring($Installation.Length).TrimStart('\') } | Where-Object { $_ -notin $keep }
$moved = [System.Collections.Generic.List[string]]::new()
$copied = [System.Collections.Generic.List[string]]::new()
New-Item -ItemType Directory -Force (Join-Path $Backup 'resources') | Out-Null
try {
    foreach ($name in $old) {
        Move-Item -LiteralPath (Join-Path $Installation $name) (Join-Path $Backup $name)
        $moved.Add($name)
    }
    foreach ($name in $names) {
        $target = Join-Path $Installation $name
        New-Item -ItemType Directory -Force (Split-Path $target) | Out-Null
        $copied.Add($name)
        Copy-Item -LiteralPath (Join-Path $Package $name) $target
    }
    foreach ($name in $names | Where-Object { $_ -ne 'release-manifest.json' }) {
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $Installation $name)).Hash
        if ($hash -ne $files[$name].sha256) { throw "$name was not copied correctly" }
    }
} catch {
    foreach ($name in $copied) { Remove-Item -Force -LiteralPath (Join-Path $Installation $name) -ErrorAction SilentlyContinue }
    foreach ($name in $moved) {
        $target = Join-Path $Installation $name
        # Folders the copy has made are empty by now.
        if (Test-Path -LiteralPath $target -PathType Container) { Remove-Item -Recurse -Force -LiteralPath $target }
        Move-Item -LiteralPath (Join-Path $Backup $name) $target
    }
    throw
}
Write-Output "$($copied.Count) files in $Installation, $($moved.Count) old entries in $Backup"
