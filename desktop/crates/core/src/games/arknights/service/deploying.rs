//! Which Mods are on, and the deployment that follows every change.

use std::{collections::HashMap, sync::Arc};

use sha2::{Digest, Sha256};

use super::{
    super::{
        GAME,
        deployment::{self, Deploy, ModEntry, Plan, Reports},
        files::{self, LinkChecks, Stamp},
        layout,
    },
    SyncState,
    library::{character_ids, initialize, paths, validate_library},
    state::{self, Busy},
    switching::Staged,
};
use crate::{
    characters::{directories, hidden},
    prelude::*,
    support::collate,
};

/// What the last deployment read, for the next switch.
pub(super) struct LastReports {
    library: PathBuf,
    reports: Arc<Reports>,
    entries: Vec<ModEntry>,
}

/// The enabled Mods in the order they are laid over each other. Hidden characters have none.
pub fn enabled_entries() -> Result<Vec<ModEntry>> {
    let library = paths().library;
    validate_library(&library, None)?;
    if !layout::is_current(&library) {
        return Ok(Vec::new());
    }
    let inventory = directories::read_character_inventory(&library, GAME)?;
    let checks = LinkChecks::default();
    let hidden = hidden::HiddenNames::of(GAME);
    let mut entries = Vec::new();
    for character in &inventory.entries {
        if hidden.contains(&character.display_name) {
            continue;
        }
        checks.check(&character.root)?;
        let mods = inventory.listings.get(&character.root).map(|own| own.mods.as_slice()).unwrap_or_default();
        let mut ids = None;
        for version in mods.iter().filter(|version| version.enabled) {
            entries.push(ModEntry {
                path: version.path.clone(),
                name: format!("{}/{}", character.display_name, version.mod_name),
                character_ids: ids.get_or_insert_with(|| character_ids(&character.display_name)).clone(),
            });
        }
    }
    Ok(in_order(entries))
}

fn in_order(mut entries: Vec<ModEntry>) -> Vec<ModEntry> {
    entries.sort_by(|left, right| collate::compare(&left.name, &right.name));
    entries
}

/// The same list after some switches, without going through the library's folders for it again.
fn switched_entries(entries: &[ModEntry], staged: &[Staged]) -> Vec<ModEntry> {
    let mut known: HashMap<&Path, ModEntry> = entries.iter().map(|entry| (entry.path.as_path(), entry.clone())).collect();
    for item in staged {
        known.remove(item.current.as_path());
        known.remove(item.target.as_path());
        if item.enable {
            let character_ids = character_ids(&item.name.character_name);
            known.insert(&item.target, ModEntry { path: item.target.clone(), name: item.name.id(), character_ids });
        }
    }
    in_order(known.into_values().collect())
}

/// What the last deployment read of each enabled Mod, where nothing changed since.
pub fn last_reports() -> Arc<Reports> {
    state::with(|state| state.reports.as_ref().map(|last| last.reports.clone())).unwrap_or_default()
}

pub(super) fn failed(error: &Error) {
    state::with(|state| {
        state.reports = None;
        state.sync = Some(SyncState { error: Some(error.to_string()), ..SyncState::default() });
    });
}

fn succeeded(marker: &deployment::Marker) -> SyncState {
    SyncState {
        success: true,
        error: None,
        mod_count: marker.number("modCount"),
        file_count: marker.number("fileCount"),
        updated_at: marker.updated_at(),
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Sync<'a> {
    pub force: bool,
    /// The Mod to copy again whatever its files say.
    pub changed: Option<&'a Path>,
    /// The switches since the last deployment.
    pub staged: Option<&'a [Staged]>,
    /// Checks the whole library again instead of the switched Mods alone.
    pub recheck: bool,
}

/// Which files a deployment is made of.
fn signature(library: &Path, destination: &Path, plan: &Plan) -> String {
    let mut digest = Sha256::new();
    let mut add = |text: &str| {
        digest.update((text.len() as u64).to_le_bytes());
        digest.update(text);
    };
    add(&library.to_string_lossy());
    add(&destination.to_string_lossy());
    for (entry, report) in &plan.entries {
        add(&entry.path.to_string_lossy());
        for file in &report.resources {
            add(&file.relative);
            add(&format!("{} {} {}", file.size, file.modified, file.changed));
        }
        for file in &report.manifests {
            let modified = match &file.modified {
                Stamp::Time(time) => time.to_string(),
                Stamp::Digest(text) => text.clone(),
            };
            add(&file.relative);
            add(&format!("{} {modified} {}", file.size, file.changed));
        }
    }
    files::hexadecimal(&digest.finalize())
}

/// Brings the deployment up to date. Compatible versions contribute different resources to the
/// same bundle. Only for whoever holds [`Busy`].
pub(super) fn sync(options: Sync<'_>) -> Result<Option<SyncState>> {
    let places = paths();
    initialize();
    if !layout::is_current(&places.library) {
        return Ok(state::with(|state| state.sync.clone()));
    }
    let work = || -> Result<SyncState> {
        let known = state::with(|state| {
            let usable = options.staged.is_some() && !options.recheck && !state.pending;
            let last = state.reports.as_ref().filter(|last| usable && last.library == places.library)?;
            Some((last.reports.clone(), last.entries.clone()))
        });
        // Consecutive switches can reuse the list and the other Mods' reports. A normal deployment
        // or launch always checks the library again, including edits made outside the manager.
        let plan = match (known, options.staged) {
            (Some((reports, entries)), Some(staged)) => {
                let mut reports = Reports::clone(&reports);
                for item in staged {
                    reports.remove(&item.current);
                    reports.remove(&item.target);
                }
                deployment::prepare(switched_entries(&entries, staged), Some(&reports))?
            }
            _ => deployment::prepare(enabled_entries()?, None)?,
        };
        let signature = signature(&places.library, &places.destination, &plan);
        let reports = LastReports {
            library: places.library.clone(),
            reports: Arc::new(plan.reports()),
            entries: plan.entries.iter().map(|(entry, _)| entry.clone()).collect(),
        };
        let last = state::with(|state| {
            state.reports = Some(reports);
            state.sync.clone().filter(|sync| sync.success && state.signature == signature)
        });
        if let Some(last) = last
            && !options.force
            && options.changed.is_none()
            && places.destination.exists()
        {
            return Ok(last);
        }
        let deploy = Deploy {
            force: options.force,
            changed: options.changed,
            ..Deploy::new(&places.library, &places.destination, places.game.as_deref())
        };
        let sync = succeeded(&deployment::deploy(deploy, &plan)?);
        state::with(|state| {
            state.sync = Some(sync.clone());
            state.signature = signature;
        });
        Ok(sync)
    };
    match work() {
        Ok(sync) => Ok(Some(sync)),
        Err(error) => {
            failed(&error);
            Err(error)
        }
    }
}

/// Deploys for a build. Returns the fingerprint the build is known by. `can_reuse` says whether
/// the bundles made from a fingerprint are there, so that missing copies do not matter.
pub(super) fn sync_for_launch(
    places: &super::Paths,
    entries: &[ModEntry],
    can_reuse: &(dyn Fn(&str) -> bool + std::marker::Sync),
) -> Result<String> {
    state::with(|state| {
        state.signature.clear();
        state.reports = None;
    });
    let work = || {
        let plan = deployment::prepare(entries.to_vec(), None)?;
        let deploy = Deploy::new(&places.library, &places.destination, places.game.as_deref());
        let marker = deployment::deploy(Deploy { can_reuse_build: Some(can_reuse), ..deploy }, &plan)?;
        let unchanged = !state::with(|state| state.pending) && paths() == *places;
        ensure!(unchanged, t!("arknights.errors.changed"));
        state::with(|state| state.sync = Some(succeeded(&marker)));
        Ok(marker.fingerprint())
    };
    work().inspect_err(failed)
}

/// Deploys every enabled Mod again.
pub fn sync_all() -> Result<SyncState> {
    let _busy = Busy::operation()?;
    Ok(sync(Sync { force: true, ..Sync::default() })?.unwrap_or_default())
}

/// Deploys within an operation that is going on, with one Mod copied again.
pub(in super::super) fn sync_changed(changed: Option<&Path>) -> Result<()> {
    sync(Sync { changed, ..Sync::default() }).map(drop)
}

/// Deploys the enabled Mods again after files in the library changed. Does nothing for another
/// game. During an operation it is done when that ends.
pub fn on_mods_changed(game_id: &str) -> Option<SyncState> {
    if game_id != GAME {
        return None;
    }
    match Busy::upkeep() {
        Some(_busy) => {
            let _ = sync(Sync::default());
        }
        None => state::with(|state| state.pending = true),
    }
    state::with(|state| state.sync.clone())
}
