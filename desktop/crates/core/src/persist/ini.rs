//! What the scripts of a Mod declare as persistent.

use std::{collections::HashSet, sync::LazyLock};

use regex::Regex;
use sha1::{Digest as _, Sha1};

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

fn without_prefix(folder: &str) -> &str {
    const PREFIX: &str = "DISABLED_";
    match folder.get(..PREFIX.len()) {
        Some(start) if start.eq_ignore_ascii_case(PREFIX) => &folder[PREFIX.len()..],
        _ => folder,
    }
}

/// The path without `DISABLED_` in any of its folders, with backslashes.
pub fn normalize_relative_path(path: &str) -> String {
    let folders: Vec<&str> = path.split(['/', '\\']).filter(|part| !part.is_empty()).map(without_prefix).collect();
    folders.join("\\")
}

/// The `global persist $name = value` lines of a script.
pub fn parse_declarations(script: &str) -> Vec<Declaration> {
    static DECLARATION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^\s*global\s+persist\s+\$([A-Za-z_][A-Za-z0-9_]*)\s*(?:=\s*([^;]*?))?\s*(?:;.*)?$").expect("valid pattern")
    });
    let mut seen = HashSet::new();
    script
        .split('\n')
        .filter_map(|line| DECLARATION.captures(line.strip_suffix('\r').unwrap_or(line)))
        .filter_map(|found| {
            let normalized_name = found[1].to_lowercase();
            let default_value = found.get(2).map_or("", |value| value.as_str());
            seen.insert(normalized_name.clone()).then(|| Declaration {
                variable_name: found[1].to_owned(),
                normalized_name,
                default_value: if default_value.is_empty() { "0" } else { default_value }.to_owned(),
            })
        })
        .collect()
}

pub fn parse_namespace(script: &str) -> Option<String> {
    script.lines().find_map(|line| {
        let (field, value) = line.split_once('=')?;
        let value = value.trim();
        (field.trim().eq_ignore_ascii_case("namespace") && !value.is_empty()).then(|| value.to_owned())
    })
}

pub fn bridge_descriptor(mods_root: &Path, ini: &Path) -> BridgeDescriptor {
    let relative = ini.strip_prefix(mods_root).unwrap_or(ini).to_string_lossy();
    let canonical_relative_path = normalize_relative_path(&relative);
    let digest = Sha1::digest(canonical_relative_path.to_lowercase().as_bytes());
    let hash: String = digest.iter().take(6).map(|byte| format!("{byte:02x}")).collect();
    BridgeDescriptor {
        state_file_name: format!("qaqm_state_{hash}.ini"),
        namespace: format!("QAQM\\Persist\\Bridge_{hash}"),
        hash,
        canonical_relative_path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declarations_keep_the_first_value_of_a_name() {
        let script = "[Constants]\r\nglobal persist $Hair = 3 ; three\r\nGLOBAL PERSIST $hair = 4\n  global persist $coat\nglobal $x = 1\nglobal persist $size=0.5";
        let found: Vec<_> = parse_declarations(script).into_iter().map(|item| (item.normalized_name, item.default_value)).collect();
        assert_eq!(found, [("hair", "3"), ("coat", "0"), ("size", "0.5")].map(|(a, b)| (a.to_owned(), b.to_owned())));
        assert_eq!(parse_namespace("; x\n Namespace = Pack\\Menu \n").as_deref(), Some("Pack\\Menu"));
    }

    #[test]
    fn the_state_file_of_a_script_is_the_same_whether_its_mod_is_enabled() {
        let root = Path::new(r"C:\Mods");
        let on = bridge_descriptor(root, &root.join(r"安可\测试模组\mod.ini"));
        assert_eq!(on, bridge_descriptor(root, &root.join(r"安可\DISABLED_测试模组\mod.ini")));
        assert_eq!(on.canonical_relative_path, r"安可\测试模组\mod.ini");
        assert_eq!(on.state_file_name, format!("qaqm_state_{}.ini", on.hash));
    }
}
