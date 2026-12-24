//! Reads what older managers and the Mods' scripts say about remembered values.

use std::sync::LazyLock;

use regex::Regex;

/// Files older managers and repair programs left beside scripts. They are moved to the store and
/// are not part of a package.
static SIDECAR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:\.qaqm-persistbak|\.qaqm-inibak-\d{8}-\d{6}(?:-[\da-f]+)*|_\d{4}-\d\d-\d\d \d\d-\d\d-\d\d(?:\.\d{3})?\.bak)$|^\.qaqr-preview\.json$|^\.qaqm-dx12-pak\.json$")
        .expect("valid pattern")
});

pub fn is_sidecar(file_name: &str) -> bool {
    SIDECAR.is_match(file_name)
}
