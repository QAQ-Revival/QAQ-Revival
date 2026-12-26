//! Switching versions: one deployment and one reload cover every change of a request, and a
//! request that fails puts every folder back.

use std::collections::{HashMap, HashSet};

use super::{
    super::{
        GAME, component,
        files::{self, file_name, is_disabled, strip_disabled},
        filing,
        layout::{self, ModName},
        reload::{self, PATCH_SENT, Target},
        settings_migration,
        upkeep::{self, Activation, Moved},
    },
    ReloadResult, Renamed, SwitchedVersion, ToggleOutcome, ToggleRequest, UseOutcome, UsePart, UseVersions,
    deploying::{self, Sync},
    importing::missing_target,
    library::{paths, resolve_mod},
    state::{self, Busy},
};
use crate::{
    characters::{directories, hidden},
    desktop::notifications::{self, ChangeReason, ModsChanged},
    mods::{conflicts, metadata, store},
    prelude::*,
    support::{
        js,
        logger::{self, Area, Level},
    },
};

/// What became of the reload of the running game.
#[derive(Clone, Debug, Default)]
struct Reload {
    done: ReloadResult,
    /// The Mods are switched but the game did not take them.
    error: Option<String>,
}

/// A version whose folder was renamed for a switch that is not deployed yet.
#[derive(Clone, Debug)]
pub(super) struct Staged {
    pub name: ModName,
    pub enable: bool,
    pub current: PathBuf,
    pub target: PathBuf,
    /// A failed reload takes the switch back instead of being reported.
    scoped: bool,
    auto_reload: bool,
    reload: Option<Reload>,
}

fn stage_folder(library: &Path, directory: &Path, enable: bool, scoped: bool) -> Result<Option<Staged>> {
    let target = filing::rename(directory, enable)?;
    if target == directory {
        return Ok(None);
    }
    let name = layout::identify(library, &target).with_context(|| t!("arknights.errors.invalidPath"))?.name;
    let character = directories::resolve_character_folder(&name.character_name, GAME).map(|entry| entry.display_name);
    let name = ModName::new(character.unwrap_or(name.character_name), name.mod_name);
    let current = directory.to_path_buf();
    Ok(Some(Staged { name, enable, current, target, scoped, auto_reload: false, reload: None }))
}

/// Renames folders, all or none.
fn stage_folders(library: &Path, switches: &[(PathBuf, bool)], scoped: bool) -> Result<Vec<Staged>> {
    let mut staged = Vec::new();
    for (directory, enable) in switches {
        match stage_folder(library, directory, *enable, scoped) {
            Ok(item) => staged.extend(item),
            Err(error) => {
                undo(&staged);
                return Err(error);
            }
        }
    }
    Ok(staged)
}

fn undo(staged: &[Staged]) {
    for item in staged.iter().rev() {
        if let Err(error) = files::rename_directory(&item.target, &item.current) {
            log::error!("Arknights library: {error:#}");
        }
    }
}

/// A preset or a queued switch uses the same rule for conflicts as the picker of a page.
fn stage_toggle(toggle: &ToggleRequest) -> Result<Vec<Staged>> {
    let places = paths();
    let library = &places.library;
    let current = resolve_mod(&toggle.character_name, &toggle.mod_name)?;
    let mut switches = Vec::new();
    if toggle.enable {
        hidden::assert_character_visible(&toggle.character_name, GAME)?;
        let found = files::inspect(&current)?;
        ensure!(found.bundles.is_empty(), t!("arknights.errors.convertFirst"));
        ensure!(!missing_target(&places, &current, &found), t!("desktop.arknights.targetMissing"));
        switches.extend(upkeep::rivals(library, &current)?.into_iter().map(|directory| (directory, false)));
    }
    switches.push((current, toggle.enable));
    let mut staged = stage_folders(library, &switches, false)?;
    for item in &mut staged {
        item.auto_reload = toggle.auto_reload;
    }
    Ok(staged)
}

/// Deploys and reloads what was staged. A failure puts every folder back before it reaches the
/// caller. With `recheck` the final set is validated as a whole, not just the switched Mods.
fn commit(staged: &mut [Staged], recheck: bool) -> Result<()> {
    let options = Sync { staged: Some(staged), recheck, ..Sync::default() };
    let done = deploying::sync(options).map(drop).and_then(|()| reload_staged(staged));
    if let Err(error) = done {
        undo(staged);
        // The first error is the one to report.
        let _ = deploying::sync(Sync::default());
        return Err(error);
    }
    for item in staged {
        conflicts::clear_conflict_cache(Some(&item.name.character_name), GAME);
        let ModName { character_name, mod_name } = &item.name;
        let title = format!("{} · {character_name} / {mod_name}", if item.enable { "ON" } else { "OFF" });
        let error = item.reload.as_ref().and_then(|reload| reload.error.clone());
        let level = if error.is_some() { Level::Warn } else { Level::Info };
        let details = json!({ "game": GAME, "from": item.current, "path": item.target, "reloadError": error });
        logger::event(Area::Mod, level, title, details);
    }
    Ok(())
}

/// Hands the switched Mods to the running game in one patch.
fn reload_staged(staged: &mut [Staged]) -> Result<()> {
    // A version that was switched twice is handed over once.
    let mut wanted: Vec<usize> = Vec::new();
    let place = |item: &Staged| {
        let name = file_name(&item.target);
        item.target.with_file_name(strip_disabled(&name)).to_string_lossy().to_lowercase()
    };
    for at in 0..staged.len() {
        if staged[at].auto_reload {
            wanted.retain(|other| place(&staged[*other]) != place(&staged[at]));
            wanted.push(at);
        }
    }
    let single = |all: &[usize]| all.iter().map(|at| vec![*at]).collect::<Vec<_>>();
    let mut groups = if wanted.len() > 1 && !component::supports("multi-mod-reload-v1") {
        single(&wanted)
    } else {
        vec![wanted]
    };
    groups.reverse();
    while let Some(group) = groups.pop() {
        if group.is_empty() {
            continue;
        }
        let targets: Vec<_> = group.iter().map(|at| Target { name: staged[*at].name.clone(), delta: true }).collect();
        let result = match reload::reload(&targets, true, true) {
            Ok(done) => Reload { done, error: None },
            Err(error) if group.iter().any(|at| staged[*at].scoped) => return Err(error),
            // A combined patch that was not sent changed nothing in the game; each Mod is tried alone.
            Err(error) if group.len() > 1 && error_code(&error) != Some(PATCH_SENT) => {
                groups.extend(single(&group).into_iter().rev());
                continue;
            }
            Err(error) => Reload { error: Some(error.to_string()), ..Reload::default() },
        };
        for at in group {
            staged[at].reload = Some(result.clone());
        }
    }
    Ok(())
}

/// What became of the reload of several switches.
fn reload_of<'a>(staged: impl Iterator<Item = &'a Staged>) -> Reload {
    let mut last = None;
    for reload in staged.filter_map(|item| item.reload.as_ref()) {
        if reload.error.is_some() {
            return reload.clone();
        }
        last = Some(reload);
    }
    last.cloned().unwrap_or_default()
}

fn announce(staged: &[Staged]) {
    for item in staged {
        notifications::notify_character_list_changed(ModsChanged {
            mod_name: Some(item.name.mod_name.clone()),
            reason: ChangeReason::Toggle,
            resources_unchanged: true,
            ..ModsChanged::of(GAME, &item.name.character_name)
        });
    }
}

/// The versions of the same character that were switched off to make room.
fn displaced<'a>(staged: impl Iterator<Item = &'a Staged>, toggle: &ToggleRequest) -> Vec<String> {
    let made_room = |item: &&Staged| {
        !item.enable && item.name.mod_name != toggle.mod_name && item.name.character_name == toggle.character_name
    };
    staged.filter(made_room).map(|item| item.name.mod_name.clone()).collect()
}

/// What to say about one request, from the folders it renamed.
fn outcome<'a>(staged: impl Iterator<Item = &'a Staged> + Clone, toggle: &ToggleRequest) -> ToggleOutcome {
    let Reload { done, error } = reload_of(staged.clone());
    ToggleOutcome {
        already_in_state: staged.clone().next().is_none(),
        auto_reloaded: done.auto_reloaded,
        refresh_required: done.refresh_required,
        bundle_count: done.bundle_count,
        reload_error: error,
        displaced: displaced(staged, toggle),
    }
}

/// Switches one Mod with its deployment and reload, and announces it.
pub fn toggle_mod(toggle: &ToggleRequest) -> Result<ToggleOutcome> {
    let _busy = Busy::operation()?;
    let mut staged = stage_toggle(toggle)?;
    if !staged.is_empty() {
        commit(&mut staged, false)?;
        announce(&staged);
    }
    Ok(outcome(staged.iter(), toggle))
}

/// Several switches with one deployment and one reload. Folders are renamed as they are staged;
/// until the batch is committed or dropped no launch or build can start.
#[derive(Default)]
pub struct ToggleBatch {
    busy: Option<Busy>,
    requests: Vec<ToggleRequest>,
    /// Why a request could not be staged, by its position.
    failed: HashMap<usize, Error>,
    /// With the position of the request.
    staged: Vec<(usize, Staged)>,
}

pub struct BatchOutcome {
    /// In the order of [`ToggleBatch::stage`].
    pub results: Vec<Result<ToggleOutcome>>,
    /// The versions that were switched, with those that made room. The caller announces them.
    pub changed: Vec<ModName>,
}

impl ToggleBatch {
    /// Returns the position of the result. A request that fails does not stop the others.
    pub fn stage(&mut self, request: ToggleRequest) -> usize {
        let at = self.requests.len();
        match self.rename_folders(&request) {
            Ok(staged) => self.staged.extend(staged.into_iter().map(|item| (at, item))),
            Err(error) => {
                self.failed.insert(at, error);
            }
        }
        self.requests.push(request);
        at
    }

    fn rename_folders(&mut self, request: &ToggleRequest) -> Result<Vec<Staged>> {
        if self.busy.is_none() {
            self.busy = Some(Busy::operation()?);
        }
        stage_toggle(request)
    }

    pub fn commit(mut self) -> BatchOutcome {
        let requests = std::mem::take(&mut self.requests);
        let mut failed = std::mem::take(&mut self.failed);
        let (owners, mut staged): (Vec<usize>, Vec<Staged>) = std::mem::take(&mut self.staged).into_iter().unzip();
        let involved: HashSet<usize> = owners.iter().copied().collect();
        let done = if staged.is_empty() { Ok(()) } else { commit(&mut staged, false) };
        let results: Vec<Result<ToggleOutcome>> = requests
            .iter()
            .enumerate()
            .map(|(at, request)| match (failed.remove(&at), &done) {
                (Some(error), _) => Err(error),
                (None, Err(error)) if involved.contains(&at) => {
                    // Every folder is back where it was. One at a time shows which one fails.
                    let alone = involved.len() > 1 && error_code(error) != Some(PATCH_SENT);
                    if alone { switch_alone(request) } else { Err(Error::msg(error.to_string())) }
                }
                _ => {
                    let own = staged.iter().zip(&owners).filter(|(_, owner)| **owner == at).map(|(item, _)| item);
                    Ok(outcome(own, request))
                }
            })
            .collect();
        let switched = staged.iter().zip(&owners).filter(|(_, owner)| results[**owner].is_ok());
        let changed = switched.map(|(item, _)| item.name.clone()).collect();
        BatchOutcome { results, changed }
    }
}

impl Drop for ToggleBatch {
    fn drop(&mut self) {
        // A batch nobody commits leaves its folders renamed. The deployment follows them.
        if !self.staged.is_empty() {
            state::with(|state| state.pending = true);
        }
    }
}

fn switch_alone(request: &ToggleRequest) -> Result<ToggleOutcome> {
    let mut staged = stage_toggle(request)?;
    if !staged.is_empty() {
        commit(&mut staged, false)?;
    }
    Ok(outcome(staged.iter(), request))
}

/// Switches a whole set for a preset: every request is applied, or none.
pub fn apply_preset_toggles(mut toggles: Vec<ToggleRequest>) -> Result<()> {
    let _busy = Busy::operation()?;
    toggles.sort_by_key(|toggle| toggle.enable);
    let mut staged = Vec::new();
    for toggle in &toggles {
        match stage_toggle(toggle) {
            Ok(items) => staged.extend(items),
            Err(error) => {
                undo(&staged);
                return Err(error);
            }
        }
    }
    commit(&mut staged, true)
}

/// Switches several versions at once, in one deployment and one reload.
pub fn use_versions(request: UseVersions) -> Result<UseOutcome> {
    switch_versions(request, &[])
}

/// Picks the version of one part, or gives the part back to the game. A pick only adds the
/// selected layer; a release names every version shown.
pub fn use_part(request: UsePart) -> Result<UseOutcome> {
    let UsePart { choice, others, expected, approval } = request;
    let release = if choice.is_some() { Vec::new() } else { others.clone() };
    switch_versions(UseVersions { r#use: choice.into_iter().collect(), release, expected, approval }, &others)
}

/// `listed` are versions a page showed beside those it asks for.
fn switch_versions(request: UseVersions, listed: &[ModName]) -> Result<UseOutcome> {
    let _busy = Busy::operation()?;
    let UseVersions { r#use, release, expected, approval } = request;
    let few = [r#use.len(), release.len(), listed.len()].into_iter().all(|count| count <= 5000);
    ensure!(few, t!("arknights.errors.invalidPath"));
    let places = paths();
    let library = &places.library;
    let mut folders: HashMap<String, PathBuf> = HashMap::new();
    for name in r#use.iter().chain(&release).chain(listed) {
        let shown = expected.as_ref().and_then(|expected| expected.get(&name.id()).copied());
        // Versions that are only listed are looked at when the page said how they were.
        if folders.contains_key(&name.id()) || (shown.is_none() && !r#use.contains(name) && !release.contains(name)) {
            continue;
        }
        let folder = resolve_mod(&name.character_name, &name.mod_name)?;
        let enabled = !is_disabled(&file_name(&folder));
        ensure!(shown.is_none_or(|shown| shown == enabled), t!("arknights.errors.partChanged"));
        folders.insert(name.id(), folder);
    }
    let mut wanted = Vec::new();
    for name in &r#use {
        hidden::assert_character_visible(&name.character_name, GAME)?;
        let folder = folders[&name.id()].clone();
        let found = files::inspect(&folder)?;
        ensure!(found.bundles.is_empty(), t!("arknights.errors.convertFirst"));
        if missing_target(&places, &folder, &found) {
            ensure!(r#use.len() > 1, t!("desktop.arknights.targetMissing"));
            continue;
        }
        wanted.push(folder);
    }
    let plan = upkeep::activation_plan(library, &wanted)?;
    let mut disabled: Vec<PathBuf> = Vec::new();
    for folder in release.iter().map(|name| &folders[&name.id()]).chain(&plan.release) {
        if !disabled.contains(folder) && !plan.r#use.contains(folder) {
            disabled.push(folder.clone());
        }
    }
    // No folder is renamed before the user has confirmed this exact set.
    if let Some((approval, folders)) = confirmation(&plan, &disabled, approval.as_deref())? {
        let found = folders.iter().filter_map(|folder| layout::identify(library, folder));
        let conflicts = found.map(|found| SwitchedVersion { name: found.name, enabled: found.enabled });
        return Ok(UseOutcome::Confirm { approval, conflicts: conflicts.collect() });
    }
    let switches: Vec<_> = disabled
        .into_iter()
        .map(|folder| (folder, false))
        .chain(plan.r#use.iter().map(|folder| (folder.clone(), true)))
        .collect();
    let mut staged = stage_folders(library, &switches, true)?;
    for item in &mut staged {
        item.auto_reload = true;
    }
    if !staged.is_empty() {
        commit(&mut staged, false)?;
    }
    announce(&staged);
    Ok(UseOutcome::Done {
        used_count: (!plan.skipped.is_empty() || wanted.len() != r#use.len()).then_some(plan.r#use.len()),
        reload_error: reload_of(staged.iter()).error,
        changed: staged.into_iter().map(|item| SwitchedVersion { name: item.name, enabled: item.enable }).collect(),
    })
}

/// What the user has to agree to: its approval and the folders. Nothing when there is no conflict
/// or the approval is for this set.
fn confirmation(plan: &Activation, disabled: &[PathBuf], approval: Option<&str>) -> Result<Option<(String, Vec<PathBuf>)>> {
    let sorted = |folders: HashSet<&PathBuf>| {
        let mut folders: Vec<PathBuf> = folders.into_iter().cloned().collect();
        folders.sort();
        folders
    };
    let conflicts = sorted(plan.release.iter().chain(&plan.skipped).collect());
    if conflicts.is_empty() && approval.is_none() {
        return Ok(None);
    }
    let known = |folders: &[PathBuf]| {
        let row = |folder: &PathBuf| Ok((folder.to_string_lossy().into_owned(), filing::identity(folder)?));
        folders.iter().map(row).collect::<Result<Vec<_>>>()
    };
    let set = (known(&plan.r#use)?, known(&sorted(disabled.iter().collect()))?, known(&conflicts)?);
    let stamp = store::digest(js::stringify(&set).as_bytes());
    match approval {
        None => Ok(Some((stamp, conflicts))),
        Some(approval) => {
            ensure!(approval == stamp, t!("arknights.errors.partChanged"));
            Ok(None)
        }
    }
}

/// Tells pages that a version's label, notes or folder name changed.
pub(super) fn announce_label(character_name: &str, mod_name: &str) {
    notifications::notify_mods_changed(ModsChanged {
        mod_name: Some(mod_name.to_owned()),
        resources_unchanged: true,
        ..ModsChanged::of(GAME, character_name)
    });
}

/// Renames a version with its folder, so that the library reads the same in Explorer. What a
/// folder cannot be called is only shown.
pub fn rename_version(version: &ModName, name: &str) -> Result<Renamed> {
    let ModName { character_name, mod_name } = version;
    let busy = Busy::operation()?;
    let library = paths().library;
    let current = resolve_mod(character_name, mod_name)?;
    let folder = file_name(&current);
    let before = strip_disabled(&folder);
    let label = super::super::placement::safe_name(name, "未命名");
    let mut renamed = Renamed { display_name: name.to_owned(), mod_name: mod_name.clone(), path: current.clone() };
    if label != before {
        let parent = current.parent().unwrap_or(&current);
        let free = filing::available_name(parent, &label, &mut HashSet::new(), before)?;
        let prefix = if is_disabled(&folder) { layout::PREFIX } else { "" };
        renamed.path = parent.join(format!("{prefix}{free}"));
        store::transaction(|| {
            filing::move_rows(&store::owner(&current), &store::owner(&renamed.path))?;
            files::rename_directory(&current, &renamed.path)
        })?;
        let found = layout::identify(&library, &renamed.path).with_context(|| t!("arknights.errors.invalidPath"))?;
        renamed.mod_name = found.name.mod_name;
        let to = ModName::new(character_name, &renamed.mod_name);
        settings_migration::follow(&[Moved { from: version.clone(), to }])?;
    }
    let folder = file_name(&renamed.path);
    let shown = if name == strip_disabled(&folder) { "" } else { name };
    metadata::update_metadata(&renamed.path, json!({ "displayName": shown }))?;
    if renamed.path != current {
        state::with(|state| state.pending = true);
    }
    drop(busy);
    announce_label(character_name, &renamed.mod_name);
    Ok(renamed)
}
