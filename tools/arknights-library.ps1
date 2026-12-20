# Run from the checkout. Audit uses a private copy of the manager database and WAL.
# .\tools\arknights-library.ps1 -Mode Audit -DataRoot D:\QAQ-Revival\data -Plan D:\Records\ark.json
# Use the same paths with Apply or Rollback. The default backup is D:\Records\ark.recovery.sqlite.
[CmdletBinding()]
param(
    [ValidateSet('Audit', 'Apply', 'Rollback')][string]$Mode = 'Audit',
    [Parameter(Mandatory)][string]$DataRoot,
    [Parameter(Mandatory)][string]$Plan,
    [string]$Library,
    [string]$Backup,
    [switch]$MetadataOnly
)
$ErrorActionPreference = 'Stop'
$project = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$electron = Join-Path $project '.cache\electron-44.6.0-win32-x64\electron.exe'
$tool = if ($MetadataOnly) { 'tools/arknights-metadata.cjs' } else { 'tools/arknights-library.cjs' }
$arguments = @($tool, $Mode.ToLowerInvariant())
if (!$Backup) {
    $extension = if ($MetadataOnly) { 'recovery.json' } else { 'recovery.sqlite' }
    $Backup = [IO.Path]::ChangeExtension($Plan, $extension)
}
foreach ($pair in @(@('--data',$DataRoot), @('--plan',$Plan), @('--library',$Library), @('--backup',$Backup))) {
    if (!$pair[1]) { continue }
    $full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($pair[1])
    if ($full.Contains('"')) { throw 'Invalid path' }
    $arguments += $pair[0], ('"' + $full.TrimEnd('\') + '"')
}
$work = Join-Path ([IO.Path]::GetTempPath()) ('ark-audit-' + [guid]::NewGuid().ToString('N'))
$before = @($env:ELECTRON_RUN_AS_NODE, $env:QAQR_USER_DATA, $env:QAQR_DATA_DIR)
try {
    $env:ELECTRON_RUN_AS_NODE = '1'
    $env:QAQR_USER_DATA = Join-Path $work 'profile'
    $env:QAQR_DATA_DIR = Join-Path $work 'data'
    New-Item -ItemType Directory -Path $env:QAQR_USER_DATA,$env:QAQR_DATA_DIR | Out-Null
    $output = Join-Path $work 'stdout'
    $errors = Join-Path $work 'stderr'
    $process = Start-Process -FilePath $electron -WorkingDirectory $project -ArgumentList $arguments -PassThru -Wait -WindowStyle Hidden -RedirectStandardOutput $output -RedirectStandardError $errors
    Get-Content -LiteralPath $output -Encoding UTF8 | Out-String
    if ($process.ExitCode) { throw ((Get-Content -LiteralPath $errors -Encoding UTF8 | Out-String) + " Exit $($process.ExitCode)") }
} finally {
    $env:ELECTRON_RUN_AS_NODE, $env:QAQR_USER_DATA, $env:QAQR_DATA_DIR = $before
    if ((Test-Path -LiteralPath $work) -and (Resolve-Path -LiteralPath $work).Path -eq $work -and (Split-Path $work -Leaf) -match '^ark-audit-[a-f0-9]{32}$') {
        Remove-Item -LiteralPath $work -Recurse -Force
    }
}
