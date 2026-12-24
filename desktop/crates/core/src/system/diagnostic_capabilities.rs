//! What an installed build of a loader must be for each feature. Disk evidence only: "supported"
//! says nothing about whether the loader is selected or the game runs.

use crate::prelude::*;

/// What a feature needs of the installed build.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Requirement {
    MinimumVersion([u32; 4]),
    /// A capability the build declares by name.
    Protocol(&'static str),
}

impl std::fmt::Display for Requirement {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MinimumVersion([a, b, c, d]) => write!(formatter, "≥ {a}.{b}.{c}.{d}"),
            Self::Protocol(name) => formatter.write_str(name),
        }
    }
}
