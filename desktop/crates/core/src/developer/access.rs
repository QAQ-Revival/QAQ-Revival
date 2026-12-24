//! The developer kit: scripts that are not part of the manager, found beside it and unlocked
//! with a password until the program ends.

use std::{
    env,
    sync::atomic::{AtomicBool, Ordering},
};

use crate::{json_store, prelude::*, support::hash};

const KIT_FOLDER: &str = "QAQRDevKit";
const PASSWORD_SHA256: &str = "b37eaacb1b884cad8748dccce485af6fb41d105a68813ab25a1c225aa87e0752";

static UNLOCKED: AtomicBool = AtomicBool::new(false);

/// `devkit.json`. Paths may be relative to the kit.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct KitConfig {
    publish_script_path: Option<String>,
    script_path: Option<String>,
    batch_script_path: Option<String>,
    fix_dir: Option<String>,
    server_root_path: Option<String>,
    server_root: Option<String>,
    server_path: Option<String>,
    python_path: Option<String>,
    winrar_path: Option<String>,
    /// The layout of a library the scripts know, a number.
    library_layout: Value,
}

/// A kit on this computer and what is in it.
#[derive(Clone, Debug, Default)]
pub struct DevKit {
    pub root_path: PathBuf,
    pub publish_script_path: Option<PathBuf>,
    pub batch_script_path: Option<PathBuf>,
    pub fix_dir: Option<PathBuf>,
    pub server_root_path: Option<PathBuf>,
    config: KitConfig,
}

#[derive(Clone, Debug, Default)]
pub struct DevKitStatus {
    /// Nothing when no kit was found.
    pub kit: Option<DevKit>,
    /// Always false without a kit.
    pub unlocked: bool,
}

/// The programs publishing uses, `devPublishConfig` of the configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DevPublishConfig {
    pub python_path: String,
    pub winrar_path: String,
    /// Always the script of the kit; a saved one is not used.
    pub script_path: String,
}

fn candidates() -> Vec<PathBuf> {
    let configured = config::read(|config| config.text("developerKitPath"));
    let variable = env::var("QAQR_DEVKIT_PATH").unwrap_or_default();
    let mut found: Vec<PathBuf> =
        [configured, variable].iter().map(|path| path.trim()).filter(|path| !path.is_empty()).map(PathBuf::from).collect();
    let folders = [Some(paths::install_dir().to_owned()), paths::repository().map(Path::to_owned), env::current_dir().ok()];
    for folder in folders.into_iter().flatten() {
        found.push(folder.join(KIT_FOLDER));
        found.extend(folder.parent().map(|parent| parent.join(KIT_FOLDER)));
    }
    found
}

/// The first configured path. An absolute one replaces the root.
fn configured(root: &Path, names: &[&Option<String>]) -> impl Iterator<Item = PathBuf> {
    let names: Vec<_> = names.iter().filter_map(|name| name.as_deref()).filter(|name| !name.is_empty()).collect();
    names.into_iter().map(|name| root.join(name)).collect::<Vec<_>>().into_iter()
}

fn script(root: &Path, names: &[&Option<String>], file: &str) -> Option<PathBuf> {
    let usual = ["", "scripts", "pachong_gamebanana"].map(|folder| root.join(folder).join(file));
    configured(root, names).chain(usual).find(|path| path.exists())
}

fn open_kit(root: &Path) -> Option<DevKit> {
    if !root.exists() {
        return None;
    }
    let marker = root.join("devkit.json");
    let config: KitConfig = json_store::read(&marker).unwrap_or_default();
    let publish_script_path = script(root, &[&config.publish_script_path, &config.script_path], "publish_mod_cli.py");
    let batch_script_path = script(root, &[&config.batch_script_path], "batch_cloud_ops.py");
    let fix_dir = configured(root, &[&config.fix_dir]).next().unwrap_or_else(|| root.join("fix"));
    let fix_dir = Some(fix_dir).filter(|folder| folder.exists());
    let server = configured(root, &[&config.server_root_path, &config.server_root, &config.server_path]).next();
    if !marker.exists() && publish_script_path.is_none() && batch_script_path.is_none() && fix_dir.is_none() {
        return None;
    }
    Some(DevKit {
        root_path: root.into(),
        publish_script_path,
        batch_script_path,
        fix_dir,
        server_root_path: server.filter(|folder| folder.exists()),
        config,
    })
}

impl DevKit {
    #[cfg(test)]
    pub(super) fn with_layout(library_layout: Value) -> Self {
        Self { config: KitConfig { library_layout, ..Default::default() }, ..Default::default() }
    }

    /// Whether the kit says that its scripts find the Mods of a library with this layout.
    pub fn knows_layout(&self, layout: u32) -> bool {
        self.config.library_layout.as_f64().is_some_and(|known| known >= f64::from(layout))
    }
}

pub fn dev_kit_status() -> DevKitStatus {
    let kit = candidates().iter().find_map(|root| open_kit(root));
    DevKitStatus { unlocked: kit.is_some() && UNLOCKED.load(Ordering::SeqCst), kit }
}

/// The kit, or an error that says what is missing.
pub fn require_dev_kit_unlocked() -> Result<DevKit> {
    let status = dev_kit_status();
    let kit = status.kit.with_context(|| t!("backend.developer.access.developerKitMissingAdvice", detail = KIT_FOLDER))?;
    ensure!(status.unlocked, t!("backend.developer.access.developerModeLocked"));
    Ok(kit)
}

pub fn unlock(password: &str) -> Result<()> {
    let missing = || t!("backend.developer.access.developerKitMissing", detail = KIT_FOLDER);
    dev_kit_status().kit.with_context(missing)?;
    ensure!(hash::sha256(password) == PASSWORD_SHA256, t!("backend.developer.access.wrongPassword"));
    UNLOCKED.store(true, Ordering::SeqCst);
    Ok(())
}

pub fn lock() {
    UNLOCKED.store(false, Ordering::SeqCst);
}

/// Fills in what was not saved from the kit, then from the usual places.
fn complete(saved: DevPublishConfig, kit: Option<&DevKit>) -> DevPublishConfig {
    let configured = |field: fn(&KitConfig) -> &Option<String>| kit.and_then(|kit| field(&kit.config).clone());
    let or = |saved: String, configured: Option<String>, usual: &str| {
        let configured = configured.filter(|path| !path.is_empty());
        if saved.is_empty() { configured.unwrap_or_else(|| usual.into()) } else { saved }
    };
    let script = kit.and_then(|kit| kit.publish_script_path.as_ref()).map(|script| script.to_string_lossy().into_owned());
    DevPublishConfig {
        python_path: or(saved.python_path, configured(|config| &config.python_path), "python"),
        winrar_path: or(saved.winrar_path, configured(|config| &config.winrar_path), r"C:\Program Files\WinRAR\WinRAR.exe"),
        script_path: script.or_else(|| configured(|config| &config.script_path)).unwrap_or_default(),
    }
}

pub fn publish_config() -> DevPublishConfig {
    complete(config::read(|config| config.get("devPublishConfig")), dev_kit_status().kit.as_ref())
}

pub fn save_publish_config(settings: DevPublishConfig) -> Result<()> {
    let settings = complete(settings, dev_kit_status().kit.as_ref());
    config::update(|config| {
        config.set("devPublishConfig", settings);
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_folder_is_a_kit_once_something_of_one_is_in_it() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        assert!(open_kit(root).is_none());
        fs::create_dir(root.join("scripts")).unwrap();
        fs::write(root.join("scripts/publish_mod_cli.py"), "").unwrap();
        let kit = open_kit(root).unwrap();
        assert_eq!(kit.publish_script_path.as_deref(), Some(root.join("scripts/publish_mod_cli.py").as_path()));
        assert_eq!(complete(DevPublishConfig::default(), Some(&kit)).python_path, "python");

        fs::write(root.join("own.py"), "").unwrap();
        let config = json!({ "scriptPath": "own.py", "serverRoot": "missing", "pythonPath": "py3" });
        fs::write(root.join("devkit.json"), config.to_string()).unwrap();
        let kit = open_kit(root).unwrap();
        assert_eq!(kit.publish_script_path.as_deref(), Some(root.join("own.py").as_path()));
        assert_eq!((kit.server_root_path.as_ref(), kit.batch_script_path.as_ref()), (None, None));
        let saved = DevPublishConfig { winrar_path: "W.exe".into(), script_path: "old.py".into(), ..Default::default() };
        let complete = complete(saved, Some(&kit));
        assert_eq!((complete.python_path.as_str(), complete.winrar_path.as_str()), ("py3", "W.exe"));
        assert!(complete.script_path.ends_with("own.py"));
    }
}
