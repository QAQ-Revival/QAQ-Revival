//! The Arknights tools: `ArkLoader.exe` starts the game and talks to it, `ArknightsTools.exe`
//! reads and builds game bundles. Every program is checked against the package's manifest.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use super::{
    files,
    stat::{self, Stat},
    worker::{self, Run},
};
use crate::prelude::*;

pub const SOURCE: &str = "https://github.com/Mira-Tools/Arknights-Mod-Tools";
const LOADER: &str = "loader/ArkLoader.exe";
const RUNTIME: &str = "loader/ArkRuntime.dll";
pub(super) const WORKER: &str = "ArknightsTools/ArknightsTools.exe";

#[derive(Clone, Debug)]
pub struct Package {
    pub root: PathBuf,
    pub manifest: Value,
}

impl Package {
    pub fn has(&self, capability: &str) -> bool {
        self.manifest["capabilities"].as_array().is_some_and(|all| all.iter().any(|name| name == capability))
    }

    /// A program of the package by its path in the manifest, verified.
    fn file(&self, relative: &str) -> Result<PathBuf> {
        let path = files::join(&self.root, relative);
        files::assert_no_links(&path)?;
        let expected = self.manifest["files"][relative].as_str();
        ensure!(expected.is_some() && digest(&path).as_deref() == expected, t!("arknights.errors.componentInvalid"));
        Ok(path)
    }
}

/// The hash of a program, read again only when Windows says that the file changed.
fn digest(path: &Path) -> Option<String> {
    static KNOWN: Mutex<Option<HashMap<PathBuf, (Stat, String)>>> = Mutex::new(None);
    let now = stat::read(path).ok()??;
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, hash)) = known().get_or_insert_default().get(path).filter(|(stat, _)| *stat == now) {
        return Some(hash.clone());
    }
    let hash = files::file_digest(path).ok()?;
    known().get_or_insert_default().insert(path.to_path_buf(), (now, hash.clone()));
    Some(hash)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentState {
    pub loader: PathBuf,
    pub loader_ready: bool,
    pub worker_ready: bool,
    pub single_mod_reload_supported: bool,
    pub source: String,
    /// Source commits by project.
    pub dependencies: BTreeMap<String, String>,
    pub experimental: bool,
    pub component_error: Option<String>,
}

pub fn package() -> Result<Package> {
    #[cfg(test)]
    if let Some(tools) = worker::fake::tools() {
        return Ok(Package { root: PathBuf::new(), manifest: json!({ "capabilities": tools.capabilities() }) });
    }
    read_package(&paths::components_dir().join("arknights-tools"))
}

fn read_package(root: &Path) -> Result<Package> {
    let file = root.join("component.json");
    ensure!(file.exists(), t!("arknights.errors.componentMissing"));
    files::assert_no_links(root)?;
    let manifest: Value = serde_json::from_slice(&fs::read(file)?)?;
    let valid = manifest["protocol"] == 1
        && manifest["source"].as_str().is_some_and(|source| crate::install::mi_forks::matches_source(source, SOURCE))
        && manifest["files"].is_object();
    ensure!(valid, t!("arknights.errors.componentInvalid"));
    Ok(Package { root: root.to_path_buf(), manifest })
}

/// Whether the installed tools can do something. False without tools.
pub fn supports(capability: &str) -> bool {
    package().is_ok_and(|package| package.has(capability))
}

/// A program of the package by its path in the manifest, verified.
pub fn resolve_file(relative: &str) -> Result<PathBuf> {
    #[cfg(test)]
    if worker::fake::tools().is_some() {
        return Ok(PathBuf::from(relative));
    }
    package()?.file(relative)
}

pub fn state() -> ComponentState {
    let read = || -> Result<ComponentState> {
        let package = package()?;
        let loader = package.file(LOADER)?;
        package.file(RUNTIME)?;
        package.file(WORKER)?;
        Ok(ComponentState {
            loader,
            loader_ready: true,
            worker_ready: true,
            single_mod_reload_supported: package.has("single-mod-reload-v2"),
            dependencies: Deserialize::deserialize(&package.manifest["dependencies"]).unwrap_or_default(),
            experimental: package.manifest["gameRuntimeValidated"] != true,
            ..ComponentState::default()
        })
    };
    let state = read().unwrap_or_else(|error| ComponentState {
        experimental: true,
        component_error: Some(error.to_string()),
        ..ComponentState::default()
    });
    ComponentState { source: SOURCE.to_owned(), ..state }
}

/// The error code of a build the loader refuses to start from.
pub const INVALID_MANIFEST: &str = "INVALID_MANIFEST";

/// Runs `ArkLoader.exe` and returns its answer. The error's code is [`INVALID_MANIFEST`] when it
/// refuses the bundles.
pub fn run_native(arguments: &[&str]) -> Result<Value> {
    run_native_with_cancel(arguments, None)
}

pub(super) fn run_native_with_cancel(
    arguments: &[&str],
    cancel: Option<&crate::support::task::CancelToken>,
) -> Result<Value> {
    #[cfg(test)]
    if let Some(tools) = worker::fake::tools() {
        return tools.native(arguments);
    }
    let package = package()?;
    let program = package.file(LOADER)?;
    package.file(RUNTIME)?;
    // The loader reads every bundle a build added before it starts the game.
    let slow = matches!(arguments.first(), Some(&"--check" | &"--launch"));
    let answer = worker::run(Run {
        program: &program,
        measure: match arguments.first() {
            Some(&"--check") => Some("verify"),
            Some(&"--launch") => Some("launch"),
            _ => None,
        },
        arguments,
        input: String::new(),
        timeout: Duration::from_secs(if slow { 600 } else { 90 }),
        reporting: false,
        max_output: 1 << 20,
        cancel,
        on_line: None,
    })?;
    let result: Value = serde_json::from_slice(&answer.output).with_context(|| t!("arknights.errors.workerFailed"))?;
    if answer.code == Some(0) && result["success"] == true {
        return Ok(result);
    }
    let message = result["error"].as_str().filter(|text| !text.is_empty()).map(str::to_owned);
    let message = message.unwrap_or_else(|| t!("arknights.errors.workerFailed"));
    if result["code"] == INVALID_MANIFEST { Err(coded(INVALID_MANIFEST, message)) } else { bail!(message) }
}

/// Whether the game runs, as the loader sees it.
pub fn is_running() -> Result<bool> {
    let running = run_native(&["--status"])?["running"].as_bool();
    running.with_context(|| t!("arknights.errors.componentInvalid"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_runs_only_while_it_is_the_one_the_manifest_names() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("arknights-tools");
        fs::create_dir_all(root.join("loader")).unwrap();
        fs::write(root.join(LOADER.replace('/', "\\")), "program").unwrap();
        assert!(read_package(&root).is_err());
        let hash = files::hexadecimal(&<sha2::Sha256 as sha2::Digest>::digest("program"));
        let manifest = json!({ "protocol": 1, "source": SOURCE, "capabilities": ["a-v1"], "files": { LOADER: hash } });
        fs::write(root.join("component.json"), manifest.to_string()).unwrap();
        let package = read_package(&root).unwrap();
        assert!(package.has("a-v1") && !package.has("b-v1"));
        assert_eq!(package.file(LOADER).unwrap(), root.join("loader").join("ArkLoader.exe"));
        assert!(package.file(RUNTIME).is_err());
        fs::write(root.join("loader").join("ArkLoader.exe"), "another").unwrap();
        assert!(package.file(LOADER).is_err());
    }
}
