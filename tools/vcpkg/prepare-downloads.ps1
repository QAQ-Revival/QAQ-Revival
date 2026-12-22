# PCRE2's JIT port reads the SLJIT gitlink from the GitHub API. Seed its
# pinned response so shared runners can build without an anonymous API call.
# vcpkg still verifies the port's SHA-512 for both the metadata and source.
$ErrorActionPreference = 'Stop'
$env:VCPKG_DOWNLOADS = Join-Path $env:RUNNER_TEMP 'qaqr-vcpkg-downloads'
[void][IO.Directory]::CreateDirectory($env:VCPKG_DOWNLOADS)
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'pcre2-pcre2-10.49-sljit-gitlink.json') -Destination $env:VCPKG_DOWNLOADS -Force
