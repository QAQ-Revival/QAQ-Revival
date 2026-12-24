# Lists the libraries inside the program with their licences and appends the licence texts, each text once.
param([Parameter(Mandatory)][string]$Output)
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $json = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed' }
} finally { Pop-Location }
$metadata = $json | Out-String | ConvertFrom-Json -AsHashtable
$packages = @{}
foreach ($package in $metadata.packages) { $packages[$package.id] = $package }
$nodes = @{}
foreach ($node in $metadata.resolve.nodes) { $nodes[$node.id] = $node }

# Only what is linked into the program: not what builds or tests it.
$seen = [System.Collections.Generic.HashSet[string]]::new()
$waiting = [System.Collections.Generic.Stack[string]]::new()
$waiting.Push(($metadata.packages | Where-Object name -EQ 'qaqr').id)
while ($waiting.Count) {
    $id = $waiting.Pop()
    if (-not $seen.Add($id)) { continue }
    foreach ($dependency in $nodes[$id].deps) {
        if ($dependency.dep_kinds | Where-Object { $null -eq $_.kind }) { $waiting.Push($dependency.pkg) }
    }
}

$lines = [System.Collections.Generic.List[string]]::new()
$lines.Add('QAQ-Revival contains these libraries. Their sources are at the addresses named here and at https://crates.io.')
$lines.Add('')
$texts = [ordered]@{}
foreach ($package in $seen | ForEach-Object { $packages[$_] } | Where-Object { $_.name -notlike 'qaqr*' } | Sort-Object name, version) {
    $title = "$($package.name) $($package.version)"
    $lines.Add("$title - $($package.license) - $($package.repository ?? "https://crates.io/crates/$($package.name)")")
    $folder = Split-Path $package.manifest_path
    foreach ($file in Get-ChildItem -File $folder | Where-Object Name -Match '^(LICEN[CS]E|COPYING|NOTICE|UNLICENSE)') {
        $text = (Get-Content -Raw $file.FullName).Replace("`r`n", "`n").Trim()
        if (-not $texts.Contains($text)) { $texts[$text] = [System.Collections.Generic.List[string]]::new() }
        if (-not $texts[$text].Contains($title)) { $texts[$text].Add($title) }
    }
}
foreach ($text in $texts.Keys) {
    $lines.Add("`n$('=' * 100)`n$($texts[$text] -join ', ')`n$('=' * 100)`n`n$text")
}
New-Item -ItemType Directory -Force (Split-Path $Output) | Out-Null
[System.IO.File]::WriteAllText($Output, ($lines -join "`n") + "`n")
Write-Output "$($seen.Count) libraries, $($texts.Count) licence texts"
