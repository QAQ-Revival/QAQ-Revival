//! Files a package into the library: its resources are cut by part, and each part becomes one
//! version in the folder of that part.

/// What a version remembers in the database: the part it is of, the item it belongs to, the
/// folder it is (so that a renamed or moved folder is known again) and the package it came with.
pub const PART: &str = "arknights-part";
pub const ITEM: &str = "arknights-item";
pub const FOLDER: &str = "arknights-folder";
pub const ORIGIN: &str = "arknights-split";
/// The parts a package of the older layout had switched on.
pub const SELECTION: &str = "arknights-bundles";
