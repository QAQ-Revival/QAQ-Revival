//! Filing imports, repairing and converting copies, and what is known about one version.

use std::{
    collections::VecDeque,
    fs,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use uuid::Uuid;

use super::{
    super::{
        GAME, appearance,
        files::{self, file_name},
        filing::{self, FileOptions, Folders},
        import_pc::{self, Converted, Stage},
        game_bundles, import_review, resource_groups,
        layout::{self, ModName},
        thumbnails,
    },
    Analysis, ArchiveInfo, CreatedCopy, Existing, Imported, ResourcePlan, SectionName, SkipReason, SkippedVersion,
    Paths, VersionInfo,
    building::{run_worker, supports_capability},
    library::{character_ids, names, paths, ready, resolve_mod, validate_library},
    state::Busy,
    switching::announce_label,
};
use crate::{
    characters::{directories, hidden, skins},
    desktop::notifications::{self, ModsChanged},
    mods::{metadata, preview_gallery, source_links, store},
    prelude::*,
    support::js,
    system,
};

/// Why an imported bundle could not be converted, or how much of it was left out.
const ISSUE: &str = "arknights-import-issue";

/// One index of the library's folders serves a batch of imports.
struct Shared {
    library: PathBuf,
    used: Instant,
    folders: Folders,
}

/// Files an unpacked package: each part of it becomes a version, switched off. With `review`
/// versions the library or the game already has are left out, asking about similar ones.
///
/// Imports take turns, also while one waits for the user: the next one must see what the answer
/// kept.
pub fn prepare_imported_mod(mod_path: &Path, review: bool) -> Result<Imported> {
    static TURN: Mutex<Option<Shared>> = Mutex::new(None);
    let mut shared = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let result = file_imported(mod_path, review, &mut shared);
    if result.is_err() {
        import_review::drop_incoming(mod_path, &paths());
    }
    result
}

fn file_imported(mod_path: &Path, review: bool, shared: &mut Option<Shared>) -> Result<Imported> {
    ready()?;
    let places = paths();
    let library = &places.library;
    validate_library(library, None)?;
    ensure!(files::inside(mod_path, library), t!("arknights.errors.invalidPath"));
    ensure!(files::inspect(mod_path)?.kind != files::ModKind::Unknown, t!("arknights.errors.noResources"));
    let names = names();
    const KEPT: Duration = Duration::from_secs(60);
    if shared.as_ref().is_none_or(|shared| shared.library != *library || shared.used.elapsed() > KEPT) {
        *shared = Some(Shared { library: library.clone(), used: Instant::now(), folders: Folders::new(library)? });
    }
    let Some(shared) = shared else { unreachable!("it was just filled") };
    shared.used = Instant::now();
    let folders = &mut shared.folders;
    // The character it was imported for only decides about resources that do not say what they are.
    let group = mod_path.parent().map(file_name).unwrap_or_default();
    let hint = if names.operators.values().any(|name| *name == group) { group.as_str() } else { "" };
    let options = FileOptions::new(&names, hint);
    let mut imported = Imported::default();
    let mut queue: VecDeque<_> = filing::file(mod_path, folders, options)?.into();
    while let Some(version) = queue.pop_front() {
        let item = version.path.clone();
        if version.raw {
            let owner = store::owner(&item);
            let character = layout::identify(library, &item).map_or(group.clone(), |found| found.name.character_name);
            let mut convert = || -> Result<Option<Vec<filing::NewVersion>>> {
                let converted = import_pc::convert(&item, &places, &character_ids(&character))?;
                if let Converted::Identical { fingerprint } = &converted
                    && review
                    && import_review::discard(&version, &places, fingerprint)?
                {
                    return Ok(None);
                }
                let left = if let Converted::Done { unmatched } = converted { unmatched } else { 0 };
                let issue = (left > 0).then(|| t!("arknights.errors.autoPartial", count = left));
                store::set(&owner, ISSUE, issue)?;
                // Converted, the file says which parts it holds.
                filing::file(&item, folders, options).map(Some)
            };
            match convert() {
                Ok(None) => imported.skipped.push(SkippedVersion {
                    status: SkipReason::Identical,
                    mod_name: file_name(&item),
                    existing: Existing::Game,
                }),
                Ok(Some(parts)) => {
                    for part in parts.into_iter().rev() {
                        queue.push_front(filing::NewVersion { raw: false, ..part });
                    }
                }
                // An unreadable or unsupported bundle remains a disabled, repairable import.
                Err(error) => {
                    store::set(&store::owner(&item), ISSUE, error.to_string())?;
                    imported.unavailable.push(item.clone());
                    keep(item, &mut imported);
                }
            }
            continue;
        }
        if review {
            match import_review::review(&version, &places) {
                Ok(Some(skipped)) => {
                    imported.skipped.push(skipped);
                    continue;
                }
                Ok(None) => {}
                Err(error) if !item.exists() => return Err(error),
                // Unknown layouts, unavailable tools and unreadable pictures prove nothing.
                Err(error) => warn!("Arknights import comparison unavailable: {error:#}"),
            }
        }
        if let Some(game) = places.game.as_deref()
            && let Some(bundle) = resource_groups::bundle_of(&version.key)
            && game_bundles::unlisted(game, &bundle)
            && let Ok(found) = files::inspect(&item)
            && missing_target(&places, &item, &found)
        {
            imported.unavailable.push(item.clone());
        }
        keep(item, &mut imported);
    }
    Ok(imported)
}

/// A renamed PC bundle can still bind through its remembered assets. Ask the actual planner
/// only for explicitly bound versions whose original bundle disappeared from the current lists.
pub(super) fn missing_target(places: &Paths, folder: &Path, found: &files::Inspection) -> bool {
    let Some(game) = places.game.as_deref().filter(|game| game.is_file()) else { return false };
    let Some(first) = found.identities.first() else { return false };
    if first.bundle.is_empty()
        || !found.identities.iter().all(|item| item.bundle == first.bundle)
        || !game_bundles::unlisted(game, &first.bundle)
    {
        return false;
    }
    let Some(managed) = files::worker_bindings(&found.manifests) else { return false };
    let request = json!({
        "action": "build-bundles", "dryRun": true, "probeBindings": managed,
        "gamePath": game, "source": folder, "cacheDirectory": places.bundle_root, "originalHD": false,
    });
    // Offline, older or inconclusive workers leave activation to the normal deployment checks.
    run_worker(&request, None).is_ok_and(|answer| {
        answer["probeBindingsRead"] == true && answer["bundleCount"] == 0
            && answer["skippedMods"].as_array().is_some_and(|mods| {
                mods.iter().any(|item| item["missing"].as_array().is_some_and(|missing| !missing.is_empty()))
            })
    })
}

fn keep(item: PathBuf, imported: &mut Imported) {
    if supports_capability("preview-serve-v1") {
        thumbnails::schedule(&item);
    }
    imported.installed.push(item);
}

/// The names versions are addressed by, for the lists an import answers with.
pub fn describe_versions(folders: &[PathBuf]) -> Vec<ModName> {
    if folders.is_empty() {
        return Vec::new();
    }
    let library = paths().library;
    let described = folders.iter().filter_map(|folder| {
        let ModName { character_name, mod_name } = layout::identify(&library, folder)?.name;
        let entry = directories::resolve_character_folder(&character_name, GAME);
        Some(ModName { character_name: entry.map_or(character_name, |entry| entry.display_name), mod_name })
    });
    described.collect()
}

/// An analysis that waits for the user's selection.
struct Report {
    token: String,
    source: PathBuf,
    fingerprint: String,
    version: ModName,
    character_ids: Vec<String>,
    game: Option<PathBuf>,
    made: Instant,
    result: Value,
}

static REPORTS: Mutex<VecDeque<Report>> = Mutex::new(VecDeque::new());

fn plans_of(result: &Value) -> Vec<ResourcePlan> {
    Deserialize::deserialize(&result["plans"]).unwrap_or_default()
}

/// What a warning is about, then the file and the resource in it.
fn warnings_of(result: &Value) -> Vec<String> {
    let text = |warning: &Value| {
        let mut text = t!(format!("arknights.warnings.{}", warning["code"].as_str().unwrap_or_default()));
        for detail in ["file", "asset"].iter().filter_map(|name| warning[*name].as_str()).filter(|it| !it.is_empty()) {
            text.push_str(" · ");
            text.push_str(detail);
        }
        text
    };
    result["warnings"].as_array().into_iter().flatten().map(text).collect()
}

fn scoped(plan: &ResourcePlan) -> appearance::ScopedResource<'_> {
    let target = plan.target.rsplit(['/', '\\']).next().unwrap_or_default();
    let resource = if plan.resource.is_empty() { target } else { &plan.resource };
    appearance::ScopedResource { resource, bundle: &plan.bundle, aliases: &plan.appearance_aliases }
}

fn worker_request(source: &Path, game: Option<&Path>, ids: &[String], managed: Option<&files::WorkerBindings>) -> Result<Value> {
    let mut request = json!({
        "source": source.to_string_lossy(),
        "gamePath": game.map(|game| game.to_string_lossy()).unwrap_or_default(),
        "characterIds": ids,
    });
    if let (Value::Object(managed), Value::Object(all)) = (serde_json::to_value(managed)?, &mut request) {
        all.extend(managed);
    }
    Ok(request)
}

/// Compares a Mod with the game's own resources.
pub fn analyze(version: &ModName) -> Result<Analysis> {
    let _busy = Busy::operation()?;
    let source = resolve_mod(&version.character_name, &version.mod_name)?;
    let snapshot = files::source_snapshot(&source, files::WalkOptions::default())?;
    let ids = character_ids(&version.character_name);
    let game = paths().game;
    let result = run_worker(&worker_request(&source, game.as_deref(), &ids, snapshot.managed.as_ref())?, None)?;
    files::check_worker_bindings(snapshot.managed.is_some(), &result)?;
    ensure!(files::fingerprint(&source)? == snapshot.fingerprint, t!("arknights.errors.changed"));
    let sections = skins::section_definitions(&version.character_name, GAME);
    let mut plans = plans_of(&result);
    for plan in &mut plans {
        plan.appearance_section_id = appearance::classify_resources(&[scoped(plan)], &sections).section_id;
    }
    let count = |name: &str| result[name].as_u64().unwrap_or(0) as usize;
    let analysis = Analysis {
        token: Uuid::new_v4().to_string(),
        is_bundle: result["kind"] == "bundle",
        matched: count("matched"),
        renamed: count("renamed"),
        warnings: warnings_of(&result),
        sections: sections
            .into_iter()
            .map(|it| SectionName { id: it.section_id, name: if it.name_zh.is_empty() { it.name } else { it.name_zh } })
            .collect(),
        collisions: files::inspect(&source)?.collisions,
        plans,
    };
    let mut reports = REPORTS.lock().unwrap_or_else(PoisonError::into_inner);
    if reports.len() >= 16 {
        reports.pop_front();
    }
    reports.push_back(Report {
        token: analysis.token.clone(),
        source,
        fingerprint: snapshot.fingerprint,
        version: version.clone(),
        character_ids: ids,
        game,
        made: Instant::now(),
        result,
    });
    Ok(analysis)
}

/// Writes a repaired or converted copy with the selected resources. All of them without a
/// selection, which a bundle has to have.
pub fn create_copy(token: &str, selected: Option<&[String]>) -> Result<CreatedCopy> {
    let busy = Busy::operation()?;
    let changed = || crate::error::anyhow!(t!("arknights.errors.changed"));
    let take = || REPORTS.lock().unwrap_or_else(PoisonError::into_inner);
    let known = {
        let reports = take();
        let report = reports.iter().find(|report| report.token == token).ok_or_else(changed)?;
        let Report { source, fingerprint, version, character_ids, game, made, result, .. } = report;
        Report {
            token: token.to_owned(),
            source: source.clone(),
            fingerprint: fingerprint.clone(),
            version: version.clone(),
            character_ids: character_ids.clone(),
            game: game.clone(),
            made: *made,
            result: result.clone(),
        }
    };
    if known.made.elapsed() > Duration::from_secs(30 * 60) {
        return Err(changed());
    }
    let (created, folder) = write_copy(&known, selected)?;
    // This is a repair or a copy the user asked for of a version already in the library.
    let imported = prepare_imported_mod(&folder, false)?;
    take().retain(|report| report.token != token);
    let path = imported.installed.first().cloned().ok_or_else(changed)?;
    let name = layout::identify(&paths().library, &path).ok_or_else(changed)?.name;
    drop(busy);
    notifications::notify_character_list_changed(ModsChanged::of(GAME, &name.character_name));
    Ok(CreatedCopy { name, path, installed: imported.installed, ..created })
}

/// Makes the copy beside the library and moves it to where imports wait. Returns its folder.
fn write_copy(report: &Report, selected: Option<&[String]>) -> Result<(CreatedCopy, PathBuf)> {
    let changed = || crate::error::anyhow!(t!("arknights.errors.changed"));
    let ModName { character_name, mod_name } = &report.version;
    let is_bundle = report.result["kind"] == "bundle";
    let known = plans_of(&report.result);
    let valid = match selected {
        None => !is_bundle,
        Some(ids) => !ids.is_empty() && ids.iter().all(|id| known.iter().any(|plan| plan.id == *id)),
    };
    ensure!(valid, t!("arknights.errors.selectionRequired"));
    let source = resolve_mod(character_name, mod_name)?;
    let places = paths();
    let game = places.game.as_deref();
    let snapshot = files::source_snapshot(&source, files::WalkOptions::default())?;
    if source != report.source || places.game != report.game || snapshot.fingerprint != report.fingerprint {
        return Err(changed());
    }
    hidden::assert_character_visible(character_name, GAME)?;
    files::assert_no_links(&source.join("tags.json"))?;
    let described = metadata::read_mod_metadata(&source);
    let group = if layout::is_category_folder(character_name) { "copy" } else { character_name };
    let suffix = if is_bundle { "PC" } else { "Repaired" };
    let target = places
        .library
        .join(layout::INCOMING)
        .join(group)
        .join(format!("{}{} ({suffix})", layout::PREFIX, layout::version_label(mod_name)));
    ensure!(!target.exists(), t!("arknights.errors.busy"));
    let stage = Stage(places.root.join(format!("conversion-{}", Uuid::new_v4())));
    files::assert_outside_game(&stage.0, game)?;
    let mut request = worker_request(&source, game, &report.character_ids, snapshot.managed.as_ref())?;
    request["output"] = stage.0.to_string_lossy().into();
    if let Some(ids) = selected {
        request["selectedIds"] = ids.into();
    }
    let result = run_worker(&request, None)?;
    files::check_worker_bindings(snapshot.managed.is_some(), &result)?;
    let as_shown = result["baselineFingerprint"] == report.result["baselineFingerprint"]
        && js::stringify(&result["plans"]) == js::stringify(&report.result["plans"]);
    if files::fingerprint(&source)? != report.fingerprint || !as_shown {
        return Err(changed());
    }
    files::assert_loadable(&stage.0, None)?;
    copy_documents(&source, &stage.0)?;
    let chosen = |id: &str| selected.is_none_or(|ids| ids.iter().any(|chosen| chosen == id));
    let raw = result["plans"].as_array().into_iter().flatten();
    let raw: Vec<_> = raw.filter(|plan| plan["id"].as_str().is_some_and(chosen)).collect();
    let conversion = json!({
        "schemaVersion": 1, "kind": result["kind"], "plans": raw, "warnings": result["warnings"],
        "sourceSha256": report.fingerprint,
    });
    let plans: Vec<_> = plans_of(&result).into_iter().filter(|plan| chosen(&plan.id)).collect();
    let resources: Vec<_> = plans.iter().map(scoped).collect();
    let scope = appearance::classify_resources(&resources, &skins::official_sections(character_name, GAME));
    let mut kept = Map::new();
    if let Some(tags) = described.fields().get("tags").filter(|tags| tags.as_array().is_some_and(|tags| !tags.is_empty())) {
        kept.insert("tags".into(), tags.clone());
    }
    if !described.notes().is_empty() {
        kept.insert("notes".into(), described.notes().into());
    }
    store::transaction(|| {
        for relative in files::store_bindings(&stage.0, &stage.0)? {
            fs::remove_file(files::join(&stage.0, &relative))?;
        }
        store::set_json(&store::owner(&stage.0), "conversion", &conversion)?;
        // Reading merges the author's tags, on disk or archived, with the user's edits.
        if !kept.is_empty() {
            metadata::update_metadata(&stage.0, kept.clone().into())?;
        }
        preview_gallery::copy_selected_image(&source, &stage.0)?;
        crate::mods::appearance::write_section_metadata(&stage.0, character_name, &scope.section_id, GAME, "arknights-resources")?;
        store::move_owner(&stage.0, &target)?;
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder)?;
        }
        system::files::move_directory_with_fallback(&stage.0, &target)
    })?;
    let count = result["written"].as_u64().unwrap_or(0) as usize;
    let created = CreatedCopy {
        name: ModName::default(),
        path: PathBuf::new(),
        installed: Vec::new(),
        count,
        warnings: warnings_of(&result),
    };
    Ok((created, target))
}

/// The author's notes and licences go with a copy, outside the resources.
fn copy_documents(source: &Path, target: &Path) -> Result<()> {
    let is_document = |name: &str| {
        let name = name.to_lowercase();
        let words = ["readme", "license", "licence", "copying"];
        words.iter().any(|word| name.strip_prefix(word).is_some_and(|rest| rest.is_empty() || rest.starts_with('.')))
    };
    for entry in walkdir::WalkDir::new(source) {
        let entry = entry?;
        if !entry.file_type().is_file() || !is_document(&entry.file_name().to_string_lossy()) {
            continue;
        }
        files::assert_no_links(entry.path())?;
        let to = target.join(files::relative(entry.path(), source));
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::copy(entry.path(), to)?;
    }
    Ok(())
}

/// What the manager knows about one version. With `notes` they are saved first.
pub fn version(version: &ModName, notes: Option<&str>) -> Result<VersionInfo> {
    let ModName { character_name, mod_name } = version;
    let directory = resolve_mod(character_name, mod_name)?;
    if let Some(notes) = notes {
        let notes: String = notes.chars().take(4000).collect();
        metadata::update_metadata(&directory, json!({ "notes": notes }))?;
        announce_label(character_name, mod_name);
    }
    let described = metadata::read_mod_metadata(&directory);
    let owner = store::owner(&directory);
    let origin: Map<String, Value> = store::json(&owner, filing::ORIGIN).unwrap_or_default();
    Ok(VersionInfo {
        notes: described.notes().to_owned(),
        tags: described.tags(),
        source_url: source_links::read_source_url(&described).unwrap_or_default(),
        package_name: origin.get("source").and_then(Value::as_str).unwrap_or_default().to_owned(),
        archive_info: store::json::<ArchiveInfo>(&owner, "archive-info"),
    })
}
