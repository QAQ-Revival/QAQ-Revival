//! Hands changed Mods to the running game: only the bundles they touch are built again, as a
//! patch the loader applies.

use std::fs;

use indexmap::{IndexMap, IndexSet};
use uuid::Uuid;

use super::{
    component,
    deployment::ModIds,
    files::{self, Inspection, Stamp, WorkerBindings, is_disabled, strip_disabled},
    layout::ModName,
    resource_groups::logical_key,
    service::{self, ReloadResult, SkippedMod},
};
use crate::{prelude::*, support::js};

/// The code of an error after the patch was sent: the game may show it although the answer was lost.
pub const PATCH_SENT: &str = "patchSent";
const PROTOCOL: u64 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub name: ModName,
    /// Only the bundles the switch added or took away.
    pub delta: bool,
}

/// What the runtime in the game says about itself.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Runtime {
    protocol: u64,
    pid: u32,
    manifest: PathBuf,
    /// The manifest of the last patch it took.
    last_patch: PathBuf,
}

impl Runtime {
    fn has_taken(&self, patch: &Path) -> bool {
        !self.last_patch.as_os_str().is_empty() && paths::same(&self.last_patch, patch)
    }
}

/// `bundle-index.json`: what went into every bundle of a build. Rows keep what they hold.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    schema_version: u32,
    bundles: Vec<Value>,
    #[serde(default)]
    skipped_mods: Vec<SkippedMod>,
}

fn logical(bundle: &Value) -> &str {
    bundle["logical"].as_str().unwrap_or_default()
}

struct Scope {
    source: PathBuf,
    character_ids: Vec<String>,
    delta: bool,
    /// Its files are taken from the deployment, not from the library.
    projected: bool,
    report: Option<Inspection>,
    managed: Option<WorkerBindings>,
    fingerprint: String,
}

impl Scope {
    fn new(target: &Target, synced: bool) -> Result<Self> {
        let ModName { character_name, mod_name } = &target.name;
        let source = service::resolve_mod(character_name, mod_name)?;
        let name = files::file_name(&source);
        let delta = synced && target.delta;
        let mut scope = Self {
            character_ids: service::character_ids(character_name),
            projected: delta || is_disabled(&name),
            delta,
            report: None,
            managed: None,
            fingerprint: String::new(),
            source,
        };
        if scope.projected {
            scope.report = scope.read_report()?;
            scope.fingerprint = Self::stamps(scope.report.as_ref());
        } else {
            let snapshot = files::source_snapshot(&scope.source, files::WalkOptions::default())?;
            scope.managed = snapshot.managed;
            scope.fingerprint = snapshot.fingerprint;
        }
        Ok(scope)
    }

    /// Nothing for a Mod that is switched off.
    fn read_report(&self) -> Result<Option<Inspection>> {
        if is_disabled(&files::file_name(&self.source)) {
            return Ok(None);
        }
        files::assert_loadable(&self.source, None).map(Some)
    }

    /// The names, sizes and times of what a Mod supplies.
    fn stamps(report: Option<&Inspection>) -> String {
        let Some(report) = report else { return String::new() };
        let resources =
            report.resources.iter().map(|file| (&file.relative, file.size, Stamp::Time(file.modified), file.changed));
        let manifests =
            report.manifests.iter().map(|file| (&file.relative, file.size, file.modified.clone(), file.changed));
        js::stringify(&resources.chain(manifests).collect::<Vec<_>>())
    }

    fn has_changed(&self) -> Result<bool> {
        let now = if self.projected {
            Self::stamps(self.read_report()?.as_ref())
        } else {
            files::fingerprint(&self.source)?
        };
        Ok(now != self.fingerprint)
    }

    /// What tells the worker which bundles to look at again. It always takes their actual inputs
    /// from the complete deployment, including other Mods that share a bundle. `affected` gets the
    /// bundles the Mod is in now, by the index of the game's last patch.
    fn patch_scope(
        &self,
        id: &str,
        index: &Index,
        destination: &Path,
        directory: &Path,
        affected: &mut IndexSet<String>,
    ) -> Result<Option<PathBuf>> {
        let prefix = format!("{id}/");
        let mut previous: IndexMap<String, &str> = IndexMap::new();
        for bundle in &index.bundles {
            let inputs = bundle["inputs"].as_array().into_iter().flatten().filter_map(Value::as_str);
            for input in inputs.filter_map(|input| input.strip_prefix(&prefix)) {
                previous.insert(input.to_lowercase(), logical(bundle));
            }
        }
        if !self.projected {
            affected.extend(previous.values().map(|bundle| (*bundle).to_owned()));
            return Ok(Some(self.source.clone()));
        }
        let identities = self.report.as_ref().map(|report| report.identities.as_slice()).unwrap_or_default();
        let mut added: IndexMap<&str, (String, &str)> = IndexMap::new();
        for item in identities {
            let relative = files::slashed(&files::relative(&item.path, &self.source));
            let live = previous.get(&relative.to_lowercase()).and_then(|bundle| logical_key(bundle));
            if self.delta && live.as_deref() == Some(&item.bundle) {
                previous.shift_remove(&relative.to_lowercase());
                continue;
            }
            added.entry(&item.bundle).or_insert((relative, &item.target));
        }
        // The live index also names bundles that lost their last resource or were moved by an update.
        affected.extend(previous.values().map(|bundle| (*bundle).to_owned()));
        if added.is_empty() {
            return Ok(None);
        }
        let deployed = destination.join(id);
        if added.contains_key("") || identities.iter().all(|item| added.contains_key(item.bundle.as_str())) {
            return Ok(Some(deployed));
        }
        // Where another bundle of the Mod stays as it is, only the additions need to be found. One
        // file for each bundle lets the worker resolve moved assets.
        fs::create_dir_all(directory)?;
        let mut resources = Vec::new();
        for (bundle, (relative, target)) in added {
            let source = files::join(&deployed, &relative);
            files::assert_no_links(&source)?;
            let extension = source.extension().map_or(String::new(), |it| format!(".{}", it.to_string_lossy()));
            let file = format!("{}{extension}", resources.len());
            fs::copy(source, directory.join(&file))?;
            resources.push(json!({ "file": file, "target": target, "bundle": bundle }));
        }
        let manifest = json!({ "schemaVersion": 1, "resources": resources });
        fs::write(directory.join(files::RESOURCE_MANIFEST), manifest.to_string())?;
        Ok(Some(directory.to_path_buf()))
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Puts several Mods into one patch. With `optional` a game that does not run is no error.
/// `synced` skips the deployment, which the caller just ran.
pub fn reload(targets: &[Target], optional: bool, synced: bool) -> Result<ReloadResult> {
    ensure!(!targets.is_empty(), t!("arknights.errors.modMissing"));
    let places = service::paths();
    if !component::is_running()? {
        ensure!(optional, t!("arknights.errors.reloadNotRunning"));
        return Ok(ReloadResult::default());
    }
    let unavailable = || crate::error::anyhow!(t!("arknights.errors.reloadUnavailable"));
    let game = places.game.as_deref();
    let manifest = places.bundle_root.join("manifest.tsv");
    files::assert_outside_game(&places.bundle_root, game)?;
    if !places.bundle_root.join(".qaqr-generated").exists() || !manifest.exists() {
        return Err(unavailable());
    }
    let status = || -> Result<Runtime> {
        Ok(Runtime::deserialize(component::run_native(&["--runtime-status", "--manifest", &text(&manifest)])?)?)
    };
    let runtime = status().map_err(|_| unavailable())?;
    ensure!(runtime.protocol != 1, t!("arknights.errors.reloadUnsupported"));
    if runtime.protocol != PROTOCOL || runtime.pid == 0 || !paths::same(&runtime.manifest, &manifest) {
        return Err(unavailable());
    }
    let reloads = places.bundle_root.join("reloads");
    let patched = !runtime.last_patch.as_os_str().is_empty();
    let known = files::inside(&runtime.last_patch, &reloads) && files::file_name(&runtime.last_patch) == "manifest.tsv";
    ensure!(!patched || known, t!("arknights.errors.invalidManifest"));
    let live = if patched { runtime.last_patch.parent().unwrap_or(&reloads) } else { places.bundle_root.as_path() };
    files::assert_no_links(live)?;
    let index: Index = serde_json::from_slice(&fs::read(live.join("bundle-index.json"))?).map_err(|_| unavailable())?;
    if index.schema_version != 1 || index.bundles.len() > 4096 {
        return Err(unavailable());
    }
    let scopes = targets.iter().map(|target| Scope::new(target, synced)).collect::<Result<Vec<_>>>()?;
    if !synced {
        let changed = if let [only] = scopes.as_slice() { Some(only.source.as_path()) } else { None };
        service::sync_changed(changed)?;
    }
    let output = Output(reloads.join(Uuid::new_v4().to_string()), false);
    let temporary = Temporary(output.0.with_extension("scope"));
    files::assert_outside_game(&output.0, game)?;
    files::assert_outside_game(&temporary.0, game)?;
    let mut patch = Patch { index, scopes, output, temporary, runtime };
    patch.send(&places, &status).map_err(|error| {
        if patch.output.1 { coded(PATCH_SENT, format!("{error:#}")) } else { error }
    })
}

/// The scope folder, which is removed at the end. A locked one is dropped by the next launch.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        if self.0.exists() && files::assert_no_links(&self.0).is_ok() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

/// The patch, and whether it was sent. Once sent it may be live even if its answer was lost: its
/// files stay until the next launch prepares fresh bundles.
struct Output(PathBuf, bool);

impl Drop for Output {
    fn drop(&mut self) {
        if !self.1 && self.0.exists() && files::assert_no_links(&self.0).is_ok() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

struct Patch {
    index: Index,
    scopes: Vec<Scope>,
    output: Output,
    temporary: Temporary,
    runtime: Runtime,
}

impl Patch {
    fn send(&mut self, places: &service::Paths, status: &dyn Fn() -> Result<Runtime>) -> Result<ReloadResult> {
        let changed = || crate::error::anyhow!(t!("arknights.errors.changed"));
        let mut affected = IndexSet::new();
        let (mut sources, mut bindings) = (Vec::new(), Vec::new());
        // The sync immediately before this patch may be the first to adopt a legacy deployment.
        let ids = ModIds::load(&places.library);
        let mut active = IndexSet::new();
        for scope in &self.scopes {
            let name = files::file_name(&scope.source);
            let id = ids.of(&scope.source.with_file_name(strip_disabled(&name)));
            let folder = self.temporary.0.join(&id);
            if let Some(source) = scope.patch_scope(&id, &self.index, &places.destination, &folder, &mut affected)? {
                sources.push(text(&source));
                bindings.push(serde_json::to_value(&scope.managed)?);
            }
            active.insert(id);
        }
        if sources.is_empty() {
            if affected.is_empty() {
                return Ok(ReloadResult::default());
            }
            // A patch that only takes away needs a scope folder but no new inputs.
            fs::create_dir_all(&self.temporary.0)?;
            sources.push(text(&self.temporary.0));
        }
        // A Mod the launch left out stays out of patches to bundles it shares, unless it is the one
        // reloaded.
        let skipped = std::mem::take(&mut self.index.skipped_mods).into_iter();
        let skipped: Vec<_> = skipped.filter(|it| !active.contains(&it.r#mod)).collect();
        let ids: IndexSet<_> = self.scopes.iter().flat_map(|scope| &scope.character_ids).collect();
        let mut request = json!({
            "action": "build-bundles",
            "source": text(&places.destination),
            "gamePath": places.game.as_deref().map(text).unwrap_or_default(),
            "output": text(&self.output.0),
            "affectedBundles": affected,
            "characterIds": ids,
        });
        if let [source] = sources.as_slice() {
            request["scopeSource"] = source.as_str().into();
        } else {
            request["scopeSources"] = sources.into();
        }
        // Positions stay aligned, also for Mods whose bindings are all on disk.
        let managed = bindings.iter().any(|binding| !binding.is_null());
        if managed {
            request["scopeBindings"] = bindings.into();
        }
        if !skipped.is_empty() {
            request["excludeMods"] = skipped.iter().map(|it| it.r#mod.as_str()).collect();
        }
        let built = service::run_worker(&request, None)?;
        files::check_worker_bindings(managed, &built)?;
        for scope in &self.scopes {
            if scope.has_changed()? {
                return Err(changed());
            }
        }
        let now = service::paths();
        if !paths::same(&now.bundle_root, &places.bundle_root) || now.game != places.game || now.library != places.library {
            return Err(changed());
        }
        let rows = |name: &str| built[name].as_array().cloned().unwrap_or_default();
        let bundles = rows("bundles");
        let touched: IndexSet<_> =
            bundles.iter().chain(&rows("removedBundles")).map(|bundle| logical(bundle).to_lowercase()).collect();
        let mut index = std::mem::take(&mut self.index.bundles);
        index.retain(|bundle| !touched.contains(&logical(bundle).to_lowercase()));
        index.extend(bundles);
        let next = Index { schema_version: 1, bundles: index, skipped_mods: skipped };
        fs::write(self.output.0.join("bundle-index.json"), serde_json::to_string(&next)?)?;
        let patch = self.output.0.join("manifest.tsv");
        let pid = self.runtime.pid.to_string();
        self.output.1 = true;
        let accepted = match component::run_native(&["--reload", "--manifest", &text(&patch), "--pid", &pid]) {
            Ok(answer) => Runtime::deserialize(answer)?,
            // A lost answer is recoverable: the runtime names the last patch it took.
            Err(error) => match status() {
                Ok(check) if check.pid == self.runtime.pid && check.has_taken(&patch) => check,
                _ => return Err(error),
            },
        };
        let taken = accepted.protocol == PROTOCOL && accepted.pid == self.runtime.pid && accepted.has_taken(&patch);
        ensure!(taken, t!("arknights.errors.reloadUnavailable"));
        Ok(ReloadResult { auto_reloaded: true, bundle_count: touched.len(), refresh_required: true })
    }
}
