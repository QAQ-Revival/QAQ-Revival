//! Building the game bundles, checking them against a game update, and launching.
//!
//! The work of a launch follows what changed since the last one. Nothing changed: no file is
//! read. A Mod changed: its resources are copied, its bundles built and verified, and nothing else
//! is read, written or linked. Bundles are built in the folder that holds them for that reason; a
//! folder being built in has no manifest and its state says so, until the build is verified.

use std::{
    collections::HashMap,
    fs,
    io::Read as _,
    sync::{LazyLock, Mutex, PoisonError},
    time::Duration,
};

use indexmap::IndexSet;
use regex::Regex;

use super::{
    super::{
        GAME,
        bundle_cache::{self, BuildState, Target},
        component,
        deployment::{self, Deploy, ModEntry},
        files,
        launch_option::{self, LaunchOption},
        layout::write_new,
        quality,
        stat::{self, Kind, Stat},
        worker::{self, Run},
    },
    BindingCheck, Launched, Paths, PreparedLoader, SkippedMod,
    deploying::{enabled_entries, sync_for_launch},
    library::{initialize, paths},
    state::{self, Busy},
};
use crate::{
    mods::store,
    prelude::*,
    support::{
        jobs::{self, JobHandle, JobProgress, JobSpec},
        js,
        logger::{self, Area, Level},
        task::CancelToken,
    },
};

const BUILD_STATE: &str = ".qaqr-build-state.json";
const BINDING_CHECK: &str = "binding-check.json";
const HASH_STORE: &str = "file-hashes.tsv";
const GENERATED: &str = ".qaqr-generated";
/// How long a build may go without a word. It has no overall limit, since a large library takes
/// longer than any fixed one on a slow machine.
const SILENCE: Duration = Duration::from_secs(15 * 60);

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// `ArknightsTools.exe`, verified.
pub fn worker_path() -> Result<PathBuf> {
    component::resolve_file(component::WORKER)
}

/// The installed tools, by their program: a catalogue read by other tools is read again.
pub fn tools_stamp() -> String {
    let package = component::package().ok();
    package.and_then(|package| package.manifest["files"][component::WORKER].as_str().map(str::to_owned)).unwrap_or_default()
}

pub fn supports_capability(name: &str) -> bool {
    component::supports(name)
}

/// Whether the enhanced pictures of the game itself are on.
pub fn original_hd() -> bool {
    LaunchOption::OriginalHd.is_enabled()
}

/// Sends one request to `ArknightsTools.exe` and waits for its answer.
pub fn run_worker(request: &Value, cancel: Option<&CancelToken>) -> Result<Value> {
    ask_worker(request, cancel, None)
}

/// The builder and the loader's subsequent check share one cancel button.
fn job_token(job: &JobHandle) -> CancelToken {
    let token = CancelToken::new();
    let stop = token.clone();
    job.on_cancel(move || stop.cancel());
    token
}

fn ask_worker(request: &Value, cancel: Option<&CancelToken>, job: Option<&JobHandle>) -> Result<Value> {
    // QAQR-PROGRESS <phase> <done> <total>, one for each bundle.
    static PROGRESS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^QAQR-PROGRESS\t([0-9A-Za-z_]+)\t([0-9]+)\t([0-9]+)$").expect("a valid pattern")
    });
    let build = request["action"] == "build-bundles";
    let mut request = request.clone();
    if build {
        // Every build compares files by content and reads only those it has not met in this state.
        let mut all = json!({
            "hashStore": text(&paths().root.join(HASH_STORE)),
            "quality": quality::read(),
            "originalHD": original_hd(),
        });
        if let (Value::Object(all), Value::Object(own)) = (&mut all, request) {
            all.extend(own);
        }
        request = all;
    }
    #[cfg(test)]
    if let Some(tools) = worker::fake::tools() {
        return tools.worker(&request);
    }
    // A build of the library reports every bundle. A patch for the running game concerns a few.
    let reporting = build && request["scopeSource"].is_null() && request["scopeSources"].is_null();
    let mut on_line = |line: &str| {
        let Some(job) = job else { return };
        match PROGRESS.captures(line) {
            Some(found) => {
                let phase = JobProgress::phase(format!("downloads.jobs.phases.{}", &found[1]));
                job.progress(phase.of(found[2].parse().unwrap_or(0), found[3].parse().unwrap_or(0)));
            }
            None => job.log(line),
        }
    };
    let answer = worker::run(Run {
        program: &worker_path()?,
        measure: match (build, reporting, request["dryRun"].as_bool()) {
            (false, _, _) => None,
            (_, _, Some(true)) => Some("bindings"),
            (_, true, _) => Some("build"),
            _ => Some("reload"),
        },
        arguments: &[],
        input: js::stringify(&request),
        timeout: if reporting { SILENCE } else { Duration::from_secs(180) },
        reporting,
        // The index of a full build lists every input of up to 4096 bundles.
        max_output: if build { 64 << 20 } else { 8 << 20 },
        cancel,
        on_line: Some(&mut on_line),
    })?;
    if answer.output.iter().all(u8::is_ascii_whitespace) {
        static MISSING: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#"ModuleNotFoundError: No module named ['"]([^'"]+)['"]"#).expect("a valid pattern")
        });
        if let Some(missing) = MISSING.captures(&answer.errors) {
            bail!(t!("arknights.errors.workerDependencyMissing", name = &missing[1]));
        }
        let code = answer.code.map_or_else(|| "?".to_owned(), |code| code.to_string());
        bail!(t!("arknights.errors.workerExited", code = code));
    }
    let result: Value = serde_json::from_slice(&answer.output)?;
    if answer.code == Some(0) && result["success"] == true {
        if build && !reporting && request["dryRun"] != true {
            log_bundle_counts(&result, None);
        }
        return Ok(result);
    }
    let message = result["error"].as_str().filter(|message| !message.is_empty()).map(str::to_owned);
    bail!(message.unwrap_or_else(|| t!("arknights.errors.workerFailed")))
}

/// Ends the tools that still run, when the manager exits. A stopped build keeps its bundles.
pub fn shutdown() {
    worker::stop_all();
    super::super::preview_worker::stop();
}

/// The version of the game's newest bundles, empty when unknown: the newest list of hot updates,
/// as the tools pick it.
pub fn game_version(game: &Path) -> String {
    let data = game.parent().unwrap_or(game).join("Arknights_Data");
    let versions = ["PersistentData/Bundles", "StreamingAssets/AB/Windows"]
        .map(|root| listed_version(&files::join(&data, root).join("hot_update_list.json")).unwrap_or_default());
    versions.into_iter().max().unwrap_or_default()
}

fn listed_version(file: &Path) -> Option<String> {
    static KNOWN: Mutex<Option<HashMap<PathBuf, (Stat, String)>>> = Mutex::new(None);
    static VERSION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"^\s*\{\s*"versionId"\s*:\s*"([^"]+)""#).expect("a valid pattern")
    });
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let now = stat::read(file).ok()??;
    if let Some((_, version)) = known().get_or_insert_default().get(file).filter(|(stat, _)| *stat == now) {
        return Some(version.clone());
    }
    let mut head = Vec::new();
    fs::File::open(file).ok()?.take(256).read_to_end(&mut head).ok()?;
    let version = VERSION.captures(&String::from_utf8_lossy(&head)).map(|found| found[1].to_owned()).unwrap_or_default();
    known().get_or_insert_default().insert(file.to_path_buf(), (now, version.clone()));
    Some(version)
}

/// What the bundles are built with: the generation of the tools and the choice of enhancements.
fn build_generation() -> Result<String> {
    let base = bundle_cache::build_generation(&component::package()?.manifest);
    let quality = quality::read();
    let custom = !quality.enabled || !quality.disabled_operators.is_empty() || !quality.disabled_parts.is_empty();
    let stock = if quality.enabled && original_hd() { "+stock" } else { "" };
    let choice = if quality.enabled { json!(quality) } else { json!(false) };
    let signature = store::digest(js::stringify(&choice).as_bytes());
    Ok(if custom { format!("{base}{stock}+{}", &signature[..16]) } else { format!("{base}{stock}") })
}

/// Tools that let a Mod do without the effect textures an update took out of its bundle.
fn partial_bindings() -> bool {
    component::supports("partial-bindings-v1")
}

/// Says which Mods a build left out because the game has no unambiguous place for them.
fn skipped_notice(skipped: &[SkippedMod], checked: bool, entries: Option<&[ModEntry]>) -> Option<String> {
    if skipped.is_empty() {
        return None;
    }
    let own;
    let entries = match entries {
        Some(entries) => entries,
        None => {
            own = enabled_entries().unwrap_or_default();
            &own
        }
    };
    let names = mod_names(entries);
    let shown: Vec<_> =
        skipped.iter().take(3).map(|it| names.get(&it.r#mod).copied().unwrap_or(&it.r#mod)).collect();
    let more = if skipped.len() > 3 { "…" } else { "" };
    let shown = format!("{}{more}", shown.join(&t!("common.listSeparator")));
    let count = skipped.len();
    Some(if checked {
        t!("arknights.checkedSkippedMods", count = count, names = shown)
    } else {
        t!("arknights.skippedMods", count = count, names = shown)
    })
}

/// Names by the id of a Mod's folder in the deployment.
fn mod_names(entries: &[ModEntry]) -> HashMap<String, &str> {
    let library = paths().library;
    let ids = deployment::ModIds::load(&library);
    entries.iter().map(|entry| (ids.of(&entry.path), entry.name.as_str())).collect()
}

/// Which files an update took from a Mod goes into the log. The Mods are used, so there is
/// nothing to ask or say.
fn note_adapted(adapted: &Value, entries: &[ModEntry]) {
    let Some(adapted) = adapted.as_array().filter(|adapted| !adapted.is_empty()) else { return };
    let names = mod_names(entries);
    let rows = adapted.iter().map(|item| {
        let id = item["mod"].as_str().unwrap_or_default();
        json!({ "mod": names.get(id).copied().unwrap_or(id), "usesGameTextures": item["left"] })
    });
    let details = json!({ "game": GAME, "mods": rows.collect::<Vec<_>>() });
    logger::event(Area::Mod, Level::Info, t!("arknights.adaptedMods", count = adapted.len()), details);
}

fn skipped_mods(built: &Value) -> Vec<SkippedMod> {
    Deserialize::deserialize(&built["skippedMods"]).unwrap_or_default()
}

fn has_game(places: &Paths) -> Option<&Path> {
    let named = |game: &&Path| game.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Arknights.exe"));
    places.game.as_deref().filter(named).filter(|game| game.exists())
}

/// The ids of every operator with an enabled Mod.
fn all_character_ids(entries: &[ModEntry]) -> IndexSet<&String> {
    entries.iter().flat_map(|entry| &entry.character_ids).collect()
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedCheck {
    signature: String,
    skipped_mods: Vec<SkippedMod>,
    checked_at: String,
}

impl SavedCheck {
    fn answer(self) -> BindingCheck {
        BindingCheck {
            checked: true,
            notice: skipped_notice(&self.skipped_mods, true, None),
            signature: self.signature,
            skipped_mods: self.skipped_mods,
        }
    }
}

/// A check is made again when the game's bundles or the tools change; a build in between records
/// its own result.
fn binding_signature(game: &Path) -> Result<String> {
    let mut parts = vec![text(game).to_lowercase(), game_version(game), build_generation()?];
    if partial_bindings() {
        parts.push("partial".into());
    }
    Ok(store::digest(js::stringify(&parts).as_bytes()))
}

fn record_binding_check(root: &Path, signature: String, skipped_mods: Vec<SkippedMod>) -> SavedCheck {
    let state = SavedCheck { signature, skipped_mods, checked_at: deployment::now() };
    // One that cannot be written is made again next time.
    if let Ok(text) = serde_json::to_string(&state) {
        let _ = fs::write(root.join(BINDING_CHECK), text);
    }
    state
}

/// After a game update, tries the full build without writing it, to name the Mods the next
/// launch would leave out. It neither waits for nor blocks other operations.
pub fn check_bindings() -> BindingCheck {
    // Whoever asks meanwhile gets the answer of the first.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    try_bindings().unwrap_or_else(|error| {
        warn!("Arknights bindings: {error:#}");
        None
    })
    .map(SavedCheck::answer)
    .unwrap_or_default()
}

fn try_bindings() -> Result<Option<SavedCheck>> {
    let places = paths();
    let Some(game) = has_game(&places) else { return Ok(None) };
    if worker_path().is_err() || !component::supports("binding-check-v1") {
        return Ok(None);
    }
    let signature = binding_signature(game)?;
    let saved = fs::read(places.root.join(BINDING_CHECK)).ok();
    let saved = saved.and_then(|bytes| serde_json::from_slice::<SavedCheck>(&bytes).ok());
    if let Some(saved) = saved.filter(|saved| saved.signature == signature) {
        return Ok(Some(saved));
    }
    if state::is_busy() || !places.destination.join(deployment::MARKER).exists() {
        return Ok(None);
    }
    let entries = enabled_entries()?;
    let deploy = Deploy::new(&places.library, &places.destination, Some(game));
    // A changed library is validated when it is next deployed. Opening the manager never copies.
    let Some(marker) = deployment::check(deploy, &deployment::prepare(entries.clone(), None)?)? else { return Ok(None) };
    let fingerprint = marker.fingerprint();
    let is_same = || Ok::<_, Error>(paths() == places && binding_signature(game)? == signature);
    if state::is_busy() || !is_same()? {
        return Ok(None);
    }
    let target = Target {
        generation: build_generation()?,
        game_path: text(game),
        resource_fingerprint: fingerprint.clone(),
        ..Target::default()
    };
    let reusable = bundle_cache::evaluate(read_state(&places).as_ref(), &target).reusable;
    let mut request = json!({
        "action": "build-bundles", "dryRun": true, "source": text(&places.destination), "gamePath": text(game),
        "characterIds": all_character_ids(&entries),
    });
    if reusable {
        request["cacheDirectory"] = text(&places.bundle_root).into();
    }
    let job = JobSpec::new("arknights-check", "downloads.jobs.kinds.arknightsCheck");
    let checked = jobs::track(job, |job| ask_worker(&request, Some(&job_token(job)), Some(job)))?;
    if deployment::fingerprint(&places.destination) != fingerprint || !is_same()? {
        return Ok(None);
    }
    Ok(Some(record_binding_check(&places.root, signature, skipped_mods(&checked))))
}

fn read_state(places: &Paths) -> Option<BuildState> {
    let file = places.bundle_root.join(BUILD_STATE);
    files::assert_no_links(&file).ok()?;
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

fn check_bundles(manifest: &Path, cancel: Option<&CancelToken>) -> Result<Value> {
    let manifest = text(manifest);
    let mut arguments = vec!["--check", "--manifest", &manifest];
    if component::supports("incremental-bundle-validation-v1") {
        arguments.push("--changed-only");
    }
    component::run_native_with_cancel(&arguments, cancel)
}

/// The newest patches the running game took: they hold the bundles of the Mods changed since the
/// last launch, which the next build would otherwise make again.
fn reload_patches(bundle_root: &Path) -> Vec<PathBuf> {
    let root = bundle_root.join("reloads");
    let children = files::read_folder(&root).unwrap_or_default().into_iter();
    let folders = children.filter(|child| child.kind == Kind::Folder).map(|child| root.join(child.name));
    let mut found: Vec<_> =
        folders.filter_map(|folder| Some((stat::read(&folder).ok()??.modified_ns, folder))).collect();
    found.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    found.into_iter().take(8).map(|(_, folder)| folder).collect()
}

type Start<'a> = &'a dyn Fn(&Path) -> Result<Value>;

/// Deploys and builds what a launch needs. The work follows what changed since the last one.
pub fn prepare_loader() -> Result<PreparedLoader> {
    let _busy = Busy::operation()?;
    prepare(None).map(|(prepared, _)| prepared)
}

/// `start`, when given, launches a build that did not change; its answer is returned too. The
/// loader verifies the same manifest for a launch as for a check.
fn prepare(start: Option<Start<'_>>) -> Result<(PreparedLoader, Option<Value>)> {
    let places = paths();
    let game = has_game(&places).with_context(|| t!("arknights.errors.gameMissing"))?;
    ensure!(!component::is_running()?, t!("arknights.errors.gameRunning"));
    initialize();
    let entries = enabled_entries()?;
    let mut target = Target {
        generation: build_generation()?,
        game_path: text(game),
        game_version: game_version(game),
        partial_bindings: partial_bindings(),
        resource_fingerprint: String::new(),
    };
    let previous = places.root.join("PC-Bundles.previous");
    for folder in [&places.bundle_root, &previous] {
        files::assert_outside_game(folder, Some(game))?;
        ensure!(!folder.exists() || folder.join(GENERATED).exists(), t!("arknights.errors.unowned"));
    }
    let manifest = places.bundle_root.join("manifest.tsv");
    let prepared = |state: &BuildState, cached: bool| -> Result<PreparedLoader> {
        let skipped_mods = state.skipped_mods.clone().unwrap_or_default();
        Ok(PreparedLoader {
            path: component::resolve_file("loader/ArkLoader.exe")?,
            manifest: manifest.clone(),
            bundle_count: state.bundle_count.unwrap_or(0),
            resource_count: state.resource_count.unwrap_or(0),
            notice: skipped_notice(&skipped_mods, false, Some(&entries)),
            skipped_mods,
            cached,
        })
    };
    let cached = read_state(&places);
    let can_reuse = |fingerprint: &str| {
        let target = Target { resource_fingerprint: fingerprint.to_owned(), ..target.clone() };
        bundle_cache::evaluate(cached.as_ref(), &target).unchanged
    };
    let fingerprint = sync_for_launch(&places, &entries, &can_reuse)?;
    target.resource_fingerprint = fingerprint;
    let verdict = bundle_cache::evaluate(cached.as_ref(), &target);
    if let Some(state) = cached.as_ref().filter(|_| verdict.unchanged) {
        // New loaders tell a failed verification, after which a build is safe, from an error after
        // the launch began.
        let start = start.filter(|_| component::supports("manifest-error-v1"));
        let result = start.map_or_else(|| check_bundles(&manifest, None), |start| start(&manifest));
        match result {
            Ok(answer) => {
                logger::event(
                    Area::Mod,
                    Level::Info,
                    t!("desktop.arknights.cachedStats"),
                    json!({
                        "game": GAME, "reusedBundles": state.bundle_count, "builtBundles": 0,
                        "verifiedFiles": answer["verifiedFiles"], "verifiedBytes": answer["verifiedBytes"],
                    }),
                );
                bundle_cache::discard(&[vec![previous], bundle_cache::leftover_builds(&places.root)].concat());
                return Ok((prepared(state, true)?, start.map(|_| answer)));
            }
            Err(error) if start.is_some() && error_code(&error) != Some(component::INVALID_MANIFEST) => {
                return Err(error);
            }
            // The worker now needs the deployment, including any missing copies.
            Err(_) => target.resource_fingerprint = sync_for_launch(&places, &entries, &|_| false)?,
        }
    }
    // A matching state reaches this point only if the loader refused its manifest.
    let reasons = rebuild_reasons(cached.as_ref(), &target, verdict.unchanged);
    logger::event(
        Area::Mod,
        Level::Info,
        t!("desktop.arknights.buildStarted"),
        json!({
            "game": GAME, "reasons": reasons, "cacheCompatible": verdict.reusable,
        }),
    );
    let job = JobSpec::new("arknights-build", "downloads.jobs.kinds.arknightsBuild");
    let state = jobs::track(job, |job| build(&places, &entries, &target, verdict.reusable, previous, job))
        .inspect_err(|error| {
            logger::event(
                Area::Mod,
                Level::Warn,
                t!("desktop.arknights.buildFailed"),
                json!({ "game": GAME, "reasons": reasons, "error": error.to_string() }),
            )
        })?;
    Ok((prepared(&state, false)?, None))
}

fn rebuild_reasons(state: Option<&BuildState>, target: &Target, rejected: bool) -> Vec<&'static str> {
    let Some(state) = state else { return vec!["noBuildState"] };
    if rejected {
        return vec!["manifestRejected"];
    }
    if state.building {
        return vec!["interruptedBuild"];
    }
    let mut reasons = Vec::new();
    if state.build_generation.as_deref() != Some(target.generation.as_str()) {
        reasons.push("builderOrQualityChanged");
    }
    if state.game_path != target.game_path {
        reasons.push("gamePathChanged");
    }
    if state.game_version.as_deref().unwrap_or_default() != target.game_version {
        reasons.push("gameUpdated");
    }
    if state.resource_fingerprint.as_deref() != Some(target.resource_fingerprint.as_str()) {
        reasons.push("deploymentChanged");
    }
    if reasons.is_empty() {
        reasons.push("retrySkippedMods");
    }
    reasons
}

fn build(
    places: &Paths,
    entries: &[ModEntry],
    target: &Target,
    reusable: bool,
    previous: PathBuf,
    job: &JobHandle,
) -> Result<BuildState> {
    ensure!(component::supports("in-place-bundle-build-v1"), t!("arknights.errors.componentInvalid"));
    let root = &places.bundle_root;
    // Bundles of another generation are of no use to this one.
    if !reusable && root.exists() {
        files::retry_locked(|| fs::remove_dir_all(root))?;
    }
    fs::create_dir_all(root)?;
    fs::write(root.join(GENERATED), "arknights-bundles-v1")?;
    let write_state = |state: &BuildState| write_new(&root.join(BUILD_STATE), &serde_json::to_string(state)?);
    write_state(&bundle_cache::started(target))?;
    let leftovers = bundle_cache::leftover_builds(&places.root);
    let resume: Vec<_> = reload_patches(root).iter().chain(&leftovers).map(|folder| text(folder)).collect();
    let request = json!({
        "action": "build-bundles", "source": text(&places.destination), "gamePath": target.game_path,
        "output": text(root), "skipUnboundMods": true, "resumeDirectories": resume,
        "characterIds": all_character_ids(entries),
    });
    // A build stopped from the task list is taken up where it stopped by the next one, as after a quit.
    let token = job_token(job);
    let mut built = ask_worker(&request, Some(&token), Some(job))?;
    job.progress(JobProgress::phase("desktop.arknights.verifyingBundles"));
    let same = !state::with(|state| state.pending)
        && build_generation()? == target.generation
        && deployment::fingerprint(&places.destination) == target.resource_fingerprint;
    ensure!(same, t!("arknights.errors.changed"));
    let skipped = skipped_mods(&built);
    note_adapted(&built["adaptedMods"], entries);
    let index = json!({ "schemaVersion": 1, "bundles": built["bundles"].take(), "skippedMods": skipped });
    write_new(&root.join("bundle-index.json"), &index.to_string())?;
    let _ = fs::remove_file(root.join("bundle-index.partial.jsonl"));
    let checked = check_bundles(&root.join("manifest.tsv"), Some(&token))?;
    let count = |name: &str| built[name].as_u64().unwrap_or(0) as usize;
    let state = bundle_cache::record(target, count("bundleCount"), count("resourceCount"), skipped.clone());
    write_state(&state)?;
    log_bundle_counts(&built, Some(&checked));
    bundle_cache::discard(&[vec![root.join("reloads"), previous], leftovers].concat());
    // The next check makes its own when this cannot be recorded.
    if let Ok(signature) = binding_signature(Path::new(&target.game_path)) {
        record_binding_check(&places.root, signature, skipped);
    }
    Ok(state)
}

fn log_bundle_counts(built: &Value, checked: Option<&Value>) {
    let total = built["bundleCount"].as_u64().unwrap_or(0);
    let reused = built["reusedBundleCount"].as_u64().unwrap_or(0);
    let mut details = json!({
        "game": GAME, "bundles": total, "reusedBundles": reused, "builtBundles": total.saturating_sub(reused),
        "rebuildReasons": built["rebuildReasons"], "filesHashed": built["filesRead"],
        "version": env!("CARGO_PKG_VERSION"), "buildStats": built["buildStats"],
    });
    let title = if let Some(checked) = checked {
        details["verifiedFiles"] = checked["verifiedFiles"].clone();
        details["verifiedBytes"] = checked["verifiedBytes"].clone();
        t!("desktop.arknights.buildStats")
    } else {
        t!("desktop.arknights.reloadStats")
    };
    logger::event(Area::Mod, Level::Info, title, details);
}

/// Builds what changed and starts the game through the loader.
pub fn launch() -> Result<Launched> {
    let _busy = Busy::operation()?;
    let start = |manifest: &Path| {
        let manifest = text(manifest);
        let mut arguments = vec!["--launch", "--manifest", &manifest];
        for option in [LaunchOption::Window, LaunchOption::Mouse] {
            arguments.extend(launch_option::argument(option)?);
        }
        component::run_native(&arguments)
    };
    let (prepared, launched) = prepare(Some(&start))?;
    let answer = launched.map_or_else(|| start(&prepared.manifest), Ok)?;
    let pid = answer["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok());
    Ok(Launched { pid, notice: prepared.notice })
}
