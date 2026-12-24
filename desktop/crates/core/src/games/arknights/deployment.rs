//! The copy of the enabled Mods that builds read, one folder for each Mod.
//!
//! Only the folders of Mods that changed are replaced. What stays is not touched at all, not
//! even linked: the tools know a file's content by what the file system records about it, and
//! would read every file of the library again.

use std::{collections::HashMap, sync::Arc};

use super::files::{Identity, Inspection};
use crate::prelude::*;

pub const MARKER: &str = ".qaqr-m4a.json";

/// An enabled Mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModEntry {
    pub path: PathBuf,
    /// `character/Mod`.
    pub name: String,
    pub character_ids: Vec<String>,
}

/// What reading a Mod found, kept for the next switch.
pub type Reports = HashMap<PathBuf, Arc<Inspection>>;

/// A resource two Mods supply with different content.
#[derive(Clone, Debug)]
pub struct Conflict {
    pub id: String,
    pub key: String,
    pub bundle: String,
    pub mods: [String; 2],
    pub files: [ConflictFile; 2],
}

#[derive(Clone, Debug)]
pub struct ConflictFile {
    pub path: PathBuf,
    pub mod_path: PathBuf,
    pub sha256: String,
}

pub struct Plan {
    pub entries: Vec<(ModEntry, Arc<Inspection>)>,
    pub conflicts: Vec<Conflict>,
    /// Mods whose report was taken over from the last plan.
    reused: std::collections::HashSet<PathBuf>,
}

impl Plan {
    pub fn reports(&self) -> Reports {
        self.entries.iter().map(|(entry, report)| (entry.path.clone(), report.clone())).collect()
    }
}

/// Reads the Mods to deploy, apart from those `reuse` has a report of.
pub fn prepare(_entries: Vec<ModEntry>, _reuse: Option<&Reports>) -> Result<Plan> {
    todo!()
}

/// The record of what a deployment holds.
#[derive(Clone, Debug, Default)]
pub struct Marker(pub Map<String, Value>);

impl Marker {
    /// A deployment holds what its marker lists: every file with the size and times its source
    /// had, the order of the Mods and the overlaps. Builds are told apart by that.
    pub fn fingerprint(&self) -> String {
        todo!()
    }
}

#[derive(Clone, Copy)]
pub struct Deploy<'a> {
    pub library: &'a Path,
    pub destination: &'a Path,
    pub game: Option<&'a Path>,
    /// The Mod to copy again whatever its files say.
    pub changed: Option<&'a Path>,
    pub force: bool,
    /// Whether the build made from this fingerprint can be used, so that missing copies do not
    /// matter.
    pub can_reuse_build: Option<&'a dyn Fn(&str) -> bool>,
}

/// Brings the deployment up to date and returns its marker.
pub fn deploy(_options: Deploy<'_>, _plan: &Plan) -> Result<Marker> {
    todo!()
}

/// The marker when the deployment is up to date, without writing anything.
pub fn check(_options: Deploy<'_>, _plan: &Plan) -> Result<Option<Marker>> {
    todo!()
}

/// The fingerprint of what is deployed now.
pub fn fingerprint(_destination: &Path) -> String {
    todo!()
}

#[allow(unused_imports)]
use Identity as _;
