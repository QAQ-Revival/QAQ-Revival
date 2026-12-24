//! Switching versions: one deployment and one reload cover every change of a request, and a
//! request that fails puts every folder back.

use std::{
    any::Any,
    collections::{HashMap, HashSet},
};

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
    Renamed, SwitchedVersion, UseOutcome, UsePart, UseVersions,
    deploying::{self, Sync},
    library::{paths, resolve_mod},
    state::{self, Busy},
};
use crate::{
    characters::{directories, hidden},
    desktop::notifications::{self, ChangeReason, ModsChanged},
    mods::{
        conflicts,
        library::ModToggle,
        metadata,
        selection::{ReloadState, SwitchedMod, Ticket, ToggleBatch, ToggleState, Toggled},
        store,
    },
    prelude::*,
    support::{
        js,
        logger::{self, Area, Level},
    },
};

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
    reload: Option<ReloadState>,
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
fn stage_toggle(toggle: &ModToggle) -> Result<Vec<Staged>> {
    let library = paths().library;
    let current = resolve_mod(&toggle.character_name, &toggle.mod_name)?;
    let mut switches = Vec::new();
    if toggle.enable {
        hidden::assert_character_visible(&toggle.character_name, GAME)?;
        ensure!(files::inspect(&current)?.bundles.is_empty(), t!("arknights.errors.convertFirst"));
        switches.extend(upkeep::rivals(&library, &current)?.into_iter().map(|directory| (directory, false)));
    }
    switches.push((current, toggle.enable));
    let mut staged = stage_folders(&library, &switches, false)?;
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
            Ok(done) => ReloadState { reloaded: done.auto_reloaded, ..ReloadState::default() },
            Err(error) if group.iter().any(|at| staged[*at].scoped) => return Err(error),
            // A combined patch that was not sent changed nothing in the game; each Mod is tried alone.
            Err(error) if group.len() > 1 && error_code(&error) != Some(PATCH_SENT) => {
                groups.extend(single(&group).into_iter().rev());
                continue;
            }
            Err(error) => ReloadState { error: Some(error.to_string()), ..ReloadState::default() },
        };
        for at in group {
            staged[at].reload = Some(result.clone());
        }
    }
    Ok(())
}

/// What became of the reload of several switches.
fn reload_of<'a>(staged: impl Iterator<Item = &'a Staged>) -> ReloadState {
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
fn displaced(staged: &[Staged], toggle: &ModToggle) -> Vec<String> {
    let made_room = |item: &&Staged| {
        !item.enable && item.name.mod_name != toggle.mod_name && item.name.character_name == toggle.character_name
    };
    staged.iter().filter(made_room).map(|item| item.name.mod_name.clone()).collect()
}

/// Switches one Mod with its deployment and reload, and announces it. In a batch only the folders
/// are renamed; [`commit_toggle_batch`] does the rest and settles the result.
pub fn toggle_mod(toggle: &ModToggle, batch: Option<&mut ToggleBatch>) -> Result<Toggled> {
    if let Some(batch) = batch {
        return stage_in_batch(toggle, batch);
    }
    let _busy = Busy::operation()?;
    let mut staged = stage_toggle(toggle)?;
    if staged.is_empty() {
        return Ok(Toggled { state: ToggleState::AlreadyInState, ..Toggled::default() });
    }
    commit(&mut staged, false)?;
    announce(&staged);
    Ok(Toggled { displaced: displaced(&staged, toggle), reload: reload_of(staged.iter()), ..Toggled::default() })
}

/// What a batch holds between staging folders and deploying them. No launch or build starts
/// meanwhile.
struct Batch {
    _busy: Busy,
    requests: Vec<(ModToggle, Ticket)>,
    /// With the position of the request.
    staged: Vec<(usize, Staged)>,
}

fn stage_in_batch(toggle: &ModToggle, batch: &mut ToggleBatch) -> Result<Toggled> {
    if batch.arknights.is_none() {
        let held = Batch { _busy: Busy::operation()?, requests: Vec::new(), staged: Vec::new() };
        batch.arknights = Some(Box::new(held));
    }
    let staged = stage_toggle(toggle)?;
    if staged.is_empty() {
        return Ok(Toggled { state: ToggleState::AlreadyInState, ..Toggled::default() });
    }
    let ticket = batch.defer();
    let displaced = displaced(&staged, toggle);
    if let Some(held) = batch.arknights.as_mut().and_then(|held| (&mut **held as &mut dyn Any).downcast_mut::<Batch>()) {
        let at = held.requests.len();
        held.requests.push((toggle.clone(), ticket));
        held.staged.extend(staged.into_iter().map(|item| (at, item)));
    }
    Ok(Toggled { displaced, ticket: Some(ticket), ..Toggled::default() })
}

/// Deploys and reloads a batch, settles its tickets and lists what changed for the caller to
/// announce.
pub fn commit_toggle_batch(batch: &mut ToggleBatch) -> Result<()> {
    let Some(held) = batch.arknights.take().and_then(|held| (held as Box<dyn Any>).downcast::<Batch>().ok()) else {
        return Ok(());
    };
    let Batch { _busy, requests, staged } = *held;
    if staged.is_empty() {
        return Ok(());
    }
    let (owners, mut staged): (Vec<usize>, Vec<Staged>) = staged.into_iter().unzip();
    let results: Vec<Result<ReloadState>> = match commit(&mut staged, false) {
        Ok(()) => {
            let own = |request| staged.iter().zip(&owners).filter(move |(_, owner)| **owner == request);
            (0..requests.len()).map(|request| Ok(reload_of(own(request).map(|(item, _)| item)))).collect()
        }
        // Every folder is back where it was. One at a time shows which one fails.
        Err(error) if requests.len() > 1 && error_code(&error) != Some(PATCH_SENT) => {
            let alone = |toggle: &ModToggle| {
                let mut again = stage_toggle(toggle)?;
                if !again.is_empty() {
                    commit(&mut again, false)?;
                }
                Ok(reload_of(again.iter()))
            };
            requests.iter().map(|(toggle, _)| alone(toggle)).collect()
        }
        Err(error) => requests.iter().map(|_| Err(crate::error::anyhow!(error.to_string()))).collect(),
    };
    for (item, owner) in staged.iter().zip(&owners) {
        if results[*owner].is_ok() {
            let ModName { character_name, mod_name } = item.name.clone();
            batch.changed.push(SwitchedMod { game_id: GAME.to_owned(), character_name, mod_name });
        }
    }
    for ((_, ticket), result) in requests.iter().zip(results) {
        batch.settle(*ticket, result);
    }
    Ok(())
}

/// Switches a whole set for a preset: every request is applied, or none.
pub fn apply_preset_toggles(toggles: &[ModToggle]) -> Result<()> {
    let _busy = Busy::operation()?;
    let mut toggles: Vec<_> = toggles.iter().collect();
    toggles.sort_by_key(|toggle| toggle.enable);
    let mut staged = Vec::new();
    for toggle in toggles {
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
    let library = paths().library;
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
        ensure!(files::inspect(&folder)?.bundles.is_empty(), t!("arknights.errors.convertFirst"));
        wanted.push(folder);
    }
    let plan = upkeep::activation_plan(&library, &wanted)?;
    let mut disabled: Vec<PathBuf> = Vec::new();
    for folder in release.iter().map(|name| &folders[&name.id()]).chain(&plan.release) {
        if !disabled.contains(folder) && !plan.r#use.contains(folder) {
            disabled.push(folder.clone());
        }
    }
    // No folder is renamed before the user has confirmed this exact set.
    if let Some(conflicts) = confirmation(&plan, &disabled, approval.as_deref())? {
        let names = conflicts.1.iter().filter_map(|folder| layout::identify(&library, folder)).map(|found| found.name);
        return Ok(UseOutcome::Confirm { approval: conflicts.0, conflicts: names.collect() });
    }
    let switches: Vec<_> = disabled
        .into_iter()
        .map(|folder| (folder, false))
        .chain(plan.r#use.iter().map(|folder| (folder.clone(), true)))
        .collect();
    let mut staged = stage_folders(&library, &switches, true)?;
    for item in &mut staged {
        item.auto_reload = true;
    }
    if !staged.is_empty() {
        commit(&mut staged, false)?;
    }
    announce(&staged);
    Ok(UseOutcome::Done {
        used_count: (!plan.skipped.is_empty()).then_some(plan.r#use.len()),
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
pub fn rename_version(character_name: &str, mod_name: &str, name: &str) -> Result<Renamed> {
    let busy = Busy::operation()?;
    let library = paths().library;
    let current = resolve_mod(character_name, mod_name)?;
    let folder = file_name(&current);
    let before = strip_disabled(&folder);
    let label = super::super::placement::safe_name(name, "未命名");
    let mut renamed = Renamed { display_name: name.to_owned(), mod_name: mod_name.to_owned(), path: current.clone() };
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
        let from = ModName::new(character_name, mod_name);
        settings_migration::follow(&[Moved { from, to: ModName::new(character_name, &renamed.mod_name) }])?;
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
