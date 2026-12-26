# Replaces the program files of an installation that differ from those of a package from package.ps1. The old ones are
# moved to -Backup. What belongs to the user stays: data, downloads and the repair programs in resources\fix.
# A manager that is running goes on with its old files; the next start is the new version.
param(
    [Parameter(Mandatory)][string]$Installation,
    [string]$Package = (Join-Path $PSScriptRoot '..\..\build\Mira-portable'),
    [Parameter(Mandatory)][string]$Backup
)
$ErrorActionPreference = 'Stop'
$Installation = (Resolve-Path $Installation).Path
$Package = (Resolve-Path $Package).Path
$Backup = [System.IO.Path]::GetFullPath($Backup)
if (-not ((Test-Path -LiteralPath (Join-Path $Installation 'Mira.exe') -PathType Leaf) -or
          (Test-Path -LiteralPath (Join-Path $Installation 'QAQ-Revival.exe') -PathType Leaf))) {
    throw "$Installation is not an installation"
}
if (-not (Test-Path (Join-Path $Package 'release-manifest.json'))) { throw "$Package is not a package" }
if (Test-Path $Backup) { throw "$Backup exists" }
if ((Split-Path -Qualifier $Backup) -ne (Split-Path -Qualifier $Installation)) { throw 'The backup has to be on the same drive' }

# Only what the package lists is copied: it may have been tried and hold data or copies of the program.
$files = (Get-Content -Raw (Join-Path $Package 'release-manifest.json') | ConvertFrom-Json -AsHashtable).files
$names = @($files.Keys | Where-Object { -not $files[$_].directory }) + 'release-manifest.json'
foreach ($name in $names) {
    if (-not (Test-Path -LiteralPath (Join-Path $Package $name))) { throw "The package lacks $name" }
}

# Files that stay the same are not touched, because programs that run may have them open. What the installed version
# has and this one has not is moved away too. Everything else in the folder is not ours.
function Test-Same([string]$Name) {
    $file = Get-Item -Force -LiteralPath (Join-Path $Installation $Name) -ErrorAction SilentlyContinue
    $file -and $file.Length -eq $files[$Name].size -and
        (Get-FileHash -Algorithm SHA256 -LiteralPath $file.FullName).Hash -eq $files[$Name].sha256
}
$changed = @($names | Where-Object { $_ -eq 'release-manifest.json' -or -not (Test-Same $_) })
$installed = Join-Path $Installation 'release-manifest.json'
$before = if (Test-Path $installed) { (Get-Content -Raw $installed | ConvertFrom-Json -AsHashtable).files } else { @{} }
$obsolete = @($before.Keys | Where-Object { -not $before[$_].directory -and $_ -notin $names })
$old = @($changed) + $obsolete | Where-Object { Test-Path -LiteralPath (Join-Path $Installation $_) }

$moved = [System.Collections.Generic.List[string]]::new()
$copied = [System.Collections.Generic.List[string]]::new()
New-Item -ItemType Directory $Backup | Out-Null
try {
    foreach ($name in $old) {
        $target = Join-Path $Backup $name
        New-Item -ItemType Directory -Force (Split-Path $target) | Out-Null
        Move-Item -LiteralPath (Join-Path $Installation $name) $target
        $moved.Add($name)
    }
    foreach ($name in $changed) {
        $target = Join-Path $Installation $name
        New-Item -ItemType Directory -Force (Split-Path $target) | Out-Null
        $copied.Add($name)
        Copy-Item -LiteralPath (Join-Path $Package $name) $target
        if ($name -ne 'release-manifest.json' -and -not (Test-Same $name)) { throw "$name was not copied correctly" }
    }
} catch {
    foreach ($name in $copied) { Remove-Item -Force -LiteralPath (Join-Path $Installation $name) -ErrorAction SilentlyContinue }
    foreach ($name in $moved) { Move-Item -LiteralPath (Join-Path $Backup $name) (Join-Path $Installation $name) }
    throw
}
Write-Output "$($copied.Count) files replaced in $Installation, $($moved.Count) old ones in $Backup"
