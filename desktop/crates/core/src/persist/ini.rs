//! What the scripts of a Mod declare as persistent.

use crate::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub variable_name: String,
    /// In lower case, as the loader compares names.
    pub normalized_name: String,
    pub default_value: String,
}

/// The file older managers kept a script's values in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeDescriptor {
    pub hash: String,
    pub canonical_relative_path: String,
    pub state_file_name: String,
    pub namespace: String,
}

/// The path without `DISABLED_` in any of its folders, with backslashes.
pub fn normalize_relative_path(_path: &str) -> String {
    todo!()
}

/// The `global persist $name = value` lines of a script.
pub fn parse_declarations(_script: &str) -> Vec<Declaration> {
    todo!()
}

pub fn parse_namespace(_script: &str) -> Option<String> {
    todo!()
}

pub fn bridge_descriptor(_mods_root: &Path, _ini: &Path) -> BridgeDescriptor {
    todo!()
}
