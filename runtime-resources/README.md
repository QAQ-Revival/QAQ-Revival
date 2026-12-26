# Bundled runtime resources

Runtime files include text game catalogs, the in-game overlay, keyboard helpers and archive extraction. Game installation paths are configured by each user at runtime.

The MEGA worker is compiled from the pinned Git submodule. Game artwork is loaded from external URLs and is not redistributed here. Obsolete setup packages, built-in repair rules and standalone fixer executables are not distributed.

`texconv.exe` is Microsoft's texture converter from the DirectXTex `dec2026` release (file version 2026.12.15.2), MIT licensed, see `LICENSE-DirectXTex.txt`. The manager runs it only when its SHA-256 matches the value pinned in `desktop/crates/core/src/textures/texconv.rs`; replace both together when upgrading.
