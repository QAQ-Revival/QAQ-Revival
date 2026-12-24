//! 3DMigoto importers the manager runs itself: `EFMRLoader.exe` starts the game and loads the `d3d11.dll` of the
//! importer's folder into it.
//!
//! The folder is the importer's root: `d3d11.dll`, `d3dx.ini` and `Core/` from the packages, next to the user's Mods,
//! `d3dx_user.ini` and the bridges in `qaqm/`. Only files of the packages are written. `d3dx.ini` comes from the
//! package once and is the user's from then on.

pub const RUNTIME: &str = "d3d11.dll";
pub const CONFIG: &str = "d3dx.ini";
pub const LOADER: &str = "EFMRLoader.exe";
