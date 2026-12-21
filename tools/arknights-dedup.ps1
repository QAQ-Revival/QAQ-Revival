# Default is read-only. Labels are reviewed/applied before the final dedup audit.
# Use a new plan file for each audit. Archive must be a new external directory
# on the same volume. Neither the configuration nor the deployment is modified.
[CmdletBinding()]
param(
    [ValidateSet('Audit','Apply','Rollback','Sources')][string]$Mode = 'Audit',
    [Parameter(Mandatory)][string]$Plan,
    [string]$DataRoot,
    [string]$ProfileRoot,
    [string]$Library,
    [string]$Labels,
    [string]$Pixels,
    [string]$Pairs,
    [string]$Similar,
    [string]$Backup,
    [string]$Name,
    [string]$Key
)
$ErrorActionPreference = 'Stop'
if ($Mode -ne 'Sources' -and (!$DataRoot -or !$ProfileRoot)) { throw 'Supply -DataRoot and -ProfileRoot' }
if ($Mode -in 'Apply','Rollback' -and !$Backup) { throw 'Supply -Backup' }
$project = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$electron = Join-Path $project '.cache\electron-44.6.0-win32-x64\electron.exe'
$arguments = @('tools/arknights-dedup.cjs', $Mode.ToLowerInvariant())
if (($Pairs -or $Similar) -and !$Pixels) { throw 'Supply -Pixels with -Pairs or -Similar' }
if ($Pairs -and ($Mode -ne 'Audit' -or $Similar)) { throw 'Supply -Pairs only for candidate discovery' }
foreach ($option in @(@('--pixels',$Pixels),@('--pairs',$Pairs),@('--similar',$Similar))) {
    if ($option[1]) { $arguments += $option[0], ('"' + $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($option[1]) + '"') }
}
foreach ($pair in @(@('--plan',$Plan),@('--data',$DataRoot),@('--profile',$ProfileRoot),@('--library',$Library),@('--labels',$Labels),@('--backup',$Backup),@('--name',$Name),@('--key',$Key))) {
    if (!$pair[1]) { continue }
    $value = $pair[1]
    if ($pair[0] -notin '--name','--key') { $value = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($value).TrimEnd('\') }
    if ($value.Contains('"')) { throw 'Invalid argument' }
    $arguments += $pair[0], ('"' + $value + '"')
}
$base = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).Path.TrimEnd('\')
$work = Join-Path $base ('ark-dedup-' + [guid]::NewGuid().ToString('N'))
$old = @($env:ELECTRON_RUN_AS_NODE, $env:QAQR_USER_DATA, $env:QAQR_DATA_DIR)
try {
    $env:ELECTRON_RUN_AS_NODE = '1'
    $env:QAQR_USER_DATA = Join-Path $work 'profile'
    $env:QAQR_DATA_DIR = Join-Path $work 'data'
    New-Item -ItemType Directory -Path $env:QAQR_USER_DATA,$env:QAQR_DATA_DIR | Out-Null
    $out = Join-Path $work 'stdout'
    $err = Join-Path $work 'stderr'
    $process = Start-Process -FilePath $electron -WorkingDirectory $project -ArgumentList $arguments -PassThru -Wait -WindowStyle Hidden -RedirectStandardOutput $out -RedirectStandardError $err
    Get-Content -LiteralPath $out -Encoding UTF8 | Out-String
    if ($process.ExitCode) { throw ((Get-Content -LiteralPath $err -Encoding UTF8 | Out-String) + " Exit $($process.ExitCode)") }
} finally {
    $env:ELECTRON_RUN_AS_NODE, $env:QAQR_USER_DATA, $env:QAQR_DATA_DIR = $old
    if ((Test-Path -LiteralPath $work) -and (Resolve-Path -LiteralPath $work).Path -eq $work -and
        (Split-Path $work -Parent) -eq $base -and (Split-Path $work -Leaf) -match '^ark-dedup-[a-f0-9]{32}$') {
        Remove-Item -LiteralPath $work -Recurse -Force
    }
}
