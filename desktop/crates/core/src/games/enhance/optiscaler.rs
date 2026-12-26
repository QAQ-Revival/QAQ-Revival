//! OptiScaler inside a game that has DLSS of its own: it takes the game's DLSS calls and answers them with
//! DLSS or XeSS, and can run NVIDIA's DLSS 5 model over the result, before the interface is drawn.
//!
//! `data\OptiScaler` holds the shared XeSS library, the user's DLSS 5 model and one folder per game with
//! its settings. How the DLL reaches the game is told by [`HostKind`].
//!
//! While a game runs, DLSS 5 is switched and tuned through `dlss5-live.ini` in the game's folder, which
//! the DLL reads when it changes; it answers in `dlss5-status.json`.

use std::{
    collections::BTreeMap,
    fs,
    sync::{LazyLock, Mutex, TryLockError},
    time::{Duration, SystemTime},
};

use regex::Regex;
use windows::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle},
};

use super::{
    dlss_files::{MODEL, SignerOf, inspect_model},
    dlss5::{Dlss5Hotkey, Dlss5Parameter, Dlss5Values, PARAMETERS},
    driver_profile::DriverState,
    optiscaler_ini as ini,
};
use crate::{
    games::update_versions::compare,
    install::{external::{Staging, newer}, mi_forks::{Manifest, Replacement, ensure_plain, replace_files}},
    json_store,
    prelude::*,
    support::{hash, js},
    task::CancelToken,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Upscaler {
    #[default]
    Dlss,
    Xess,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptiScalerSettings {
    pub upscaler: Upscaler,
    /// DLSS 5.
    pub neural: bool,
    pub values: Dlss5Values,
}

/// What to change. An empty field stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptiScalerChange {
    pub upscaler: Option<Upscaler>,
    pub neural: Option<bool>,
    pub values: Vec<(Dlss5Parameter, f64)>,
}

/// How OptiScaler reaches the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HostKind {
    /// EFMR's loader takes the DLL along. Nothing is written beside the game.
    Loader,
    /// The DLL sits beside the game's executable under the name of a system library.
    Proxy,
}

/// Why OptiScaler cannot be used, `backend.enhance.<name>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Blocked {
    PackageMissing,
    NeedsEfmr,
    GameMissing,
}

/// Why DLSS 5 cannot run, `backend.enhance.neural.<name>`, in the order a user can do something about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NeuralBlocked {
    Card,
    Driver,
    Model,
}

/// The first driver that runs the DLSS 5 model.
pub const MODEL_DRIVER: &str = "616.56";

impl Blocked {
    pub fn message(self) -> String {
        t!(match self {
            Self::PackageMissing => "backend.enhance.packageMissing",
            Self::NeedsEfmr => "backend.enhance.needsEfmr",
            Self::GameMissing => "backend.enhance.gameMissing",
        })
    }
}

impl NeuralBlocked {
    pub fn message(self) -> String {
        match self {
            Self::Card => t!("backend.enhance.neural.card"),
            Self::Driver => t!("backend.enhance.neural.driver", driver = MODEL_DRIVER),
            Self::Model => t!("desktop.packages.model"),
        }
    }
}

/// The DLSS 5 model in use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFile {
    pub path: PathBuf,
    pub version: Option<String>,
}

/// What the running game last said about DLSS 5.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LiveState {
    pub enabled: bool,
    pub running: bool,
    /// Milliseconds a frame.
    pub cost: f64,
    /// Why it does not run, empty otherwise.
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NeuralRun {
    On,
    Off,
    Failed,
}

/// What the last launch did, from OptiScaler's log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastRun {
    /// Milliseconds since 1970.
    pub time: f64,
    pub upscaler: Option<Upscaler>,
    pub neural: NeuralRun,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptiScalerStatus {
    pub kind: HostKind,
    pub enabled: bool,
    pub blocked: Option<Blocked>,
    pub settings: OptiScalerSettings,
    pub version: Option<String>,
    /// The short source commit.
    pub build: Option<String>,
    pub model: Option<ModelFile>,
    pub neural_blocked: Option<NeuralBlocked>,
    /// Nothing while no game runs with DLSS 5.
    pub live: Option<LiveState>,
    pub hotkey: Dlss5Hotkey,
    pub last_run: Option<LastRun>,
    pub folder: PathBuf,
}

/// What the overlay shows, without asking the driver.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dlss5Panel {
    pub available: bool,
    pub live: Option<LiveState>,
    pub hotkey: Dlss5Hotkey,
    /// Nothing for a game OptiScaler does not support.
    pub settings: Option<OptiScalerSettings>,
}

const DLL: &str = "OptiScaler.dll";
const FORWARDER: &str = "nvngx.dll_dlssnr.dll";
const CONFIG: &str = "OptiScaler.ini";
const LOG: &str = "OptiScaler.log";
/// The name the DLL has beside a game: a system library the game loads.
const PROXY: &str = "winmm.dll";
const XESS: &str = "libraries/libxess.dll";
const LIVE: &str = "dlss5-live.ini";
const LIVE_STATUS: &str = "dlss5-status.json";
/// The DLL renews its status every second.
const LIVE_AGE: Duration = Duration::from_secs(4);
const SOURCE: &str = "https://github.com/Mira-Tools/OptiScaler";
/// The model needs an RTX 50 card and [`MODEL_DRIVER`].
const MODEL_SERIES: u32 = 50;
const MAX_DETAIL: usize = 200;

/// A game OptiScaler can be brought into.
pub(super) trait Host: Send + Sync {
    fn kind(&self) -> HostKind;
    /// Why it cannot be brought in now.
    fn blocked(&self) -> Option<Blocked>;
    /// Where a proxy goes, empty for a loader.
    fn directory(&self) -> PathBuf;
    fn assert_stopped(&self) -> Result<()>;
}

/// `state.json` in a game's folder. Fields of other versions survive.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Record {
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    live: Option<LiveSwitch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    placed: Option<Placed>,
    #[serde(flatten)]
    other: Map<String, Value>,
}

/// The switch last sent to the game. The DLL obeys a revision once, so values sent later do not undo a
/// switch made in the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct LiveSwitch {
    revision: u64,
    enabled: bool,
}

/// What lies beside the game, with the digests of everything the manager wrote under each name.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Placed {
    directory: PathBuf,
    files: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct ModelRecord {
    version: Option<String>,
    sha256: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct HotkeyRecord {
    hotkey: Dlss5Hotkey,
}

struct Package {
    directory: PathBuf,
    manifest: Manifest,
}

impl Package {
    fn digest(&self, name: &str) -> String {
        self.manifest.files.get(name).cloned().unwrap_or_default()
    }

    /// Writes a file of the package unless it is there already.
    fn copy(&self, name: &str, to: &Path) -> Result<()> {
        if file_digest(to) == Some(self.digest(name)) {
            return Ok(());
        }
        replace(to, fs::read(self.directory.join(name))?)
    }
}

fn file_digest(file: &Path) -> Option<String> {
    file.is_file().then(|| hash::sha256_file(file).ok()).flatten()
}

fn replace(file: &Path, contents: impl Into<Vec<u8>>) -> Result<()> {
    let (folder, name) = file.parent().zip(file.file_name()).with_context(|| file.display().to_string())?;
    replace_files(folder, &[Replacement::write(name.to_string_lossy(), contents.into())])
}

/// Empty for a file that is not there.
fn read_text(file: &Path) -> String {
    let bytes = fs::read(file).unwrap_or_default();
    String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).into_owned()
}

/// Which data on which volume a name leads to.
fn file_identity(file: &Path) -> Option<(u32, u32, u32)> {
    let file = fs::File::open(file).ok()?;
    let mut data = BY_HANDLE_FILE_INFORMATION::default();
    let handle = HANDLE(std::os::windows::io::AsRawHandle::as_raw_handle(&file));
    // SAFETY: the handle is open for the length of the call.
    unsafe { GetFileInformationByHandle(handle, &mut data) }.ok()?;
    Some((data.dwVolumeSerialNumber, data.nFileIndexHigh, data.nFileIndexLow))
}

/// What the last launch did, in OptiScaler's own words.
fn last_run(file: &Path) -> Option<LastRun> {
    static FAILED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)nvngx\S*dlssnr\.dll[^\r\n]*(?:missing|not found|would not load)|DLSS-NR[^\r\n]*(?:unavailable|not possible|failed)[^\r\n]*").unwrap()
    });
    static UPSCALER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)Creating (?:new )?(XeSS|DLSS)\b[^\r\n]*(?:upscaler|feature)").unwrap()
    });
    static RUNNING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)DLSS-NR (?:Vulkan: )?running").unwrap());
    let time = fs::metadata(file).and_then(|data| data.modified()).ok()?;
    let text = read_text(file);
    let detail = FAILED.find(&text).map(|found| found.as_str().chars().take(MAX_DETAIL).collect::<String>());
    Some(LastRun {
        time: time.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.,
        upscaler: UPSCALER.captures(&text).map(|found| {
            if found[1].eq_ignore_ascii_case("xess") { Upscaler::Xess } else { Upscaler::Dlss }
        }),
        neural: match &detail {
            _ if RUNNING.is_match(&text) => NeuralRun::On,
            Some(_) => NeuralRun::Failed,
            None => NeuralRun::Off,
        },
        detail,
    })
}

impl OptiScalerSettings {
    /// The game does its own DLSS without help. OptiScaler goes in for anything else and comes out again
    /// after it.
    fn needs_optiscaler(&self) -> bool {
        self.upscaler != Upscaler::default() || self.neural
    }
}

impl OptiScalerChange {
    fn apply(&self, settings: &mut OptiScalerSettings) -> Result<()> {
        for (parameter, value) in &self.values {
            ensure!(parameter.info().accepts(*value), t!("backend.enhance.invalidValue"));
            settings.values.set(*parameter, *value);
        }
        settings.upscaler = self.upscaler.unwrap_or(settings.upscaler);
        settings.neural = self.neural.unwrap_or(settings.neural);
        Ok(())
    }
}

pub(super) struct OptiScaler {
    root: PathBuf,
    /// The component package shipped with the manager.
    package: PathBuf,
    hosts: Vec<(&'static str, Box<dyn Host>)>,
    signer_of: SignerOf,
    version_of: fn(&Path) -> Option<String>,
    busy: Mutex<()>,
}

impl OptiScaler {
    pub fn new(root: PathBuf, package: PathBuf, hosts: Vec<(&'static str, Box<dyn Host>)>, signer_of: SignerOf) -> Self {
        Self { root, package, hosts, signer_of, version_of: super::dlss_files::model_version, busy: Mutex::new(()) }
    }

    /// The DLSS 5 model in use.
    pub fn model(&self) -> PathBuf {
        self.root.join("model").join(MODEL)
    }

    fn libraries(&self) -> PathBuf {
        self.root.join("libraries")
    }

    fn folder(&self, game_id: &str) -> PathBuf {
        self.root.join("games").join(game_id)
    }

    fn find_host(&self, game_id: &str) -> Option<&dyn Host> {
        self.hosts.iter().find(|host| host.0 == game_id).map(|host| &*host.1)
    }

    fn host(&self, game_id: &str) -> Result<&dyn Host> {
        self.find_host(game_id).with_context(|| t!("backend.enhance.unsupported"))
    }

    fn record(&self, game_id: &str) -> Record {
        serde_json::from_str(&read_text(&self.folder(game_id).join("state.json"))).unwrap_or_default()
    }

    fn save_record(&self, game_id: &str, record: &Record) -> Result<()> {
        replace(&self.folder(game_id).join("state.json"), js::stringify_pretty(record) + "\n")
    }

    fn package(&self) -> Result<Package> {
        let manifest: Option<Manifest> = json_store::read(&self.package.join("component.json")).ok();
        manifest
            .filter(|manifest| crate::install::mi_forks::matches_source(&manifest.source, SOURCE) && manifest.source_commit.len() == 40)
            .filter(|manifest| {
                let held = |name: &&str| manifest.files.contains_key(*name) && self.package.join(name).is_file();
                [DLL, FORWARDER, XESS].iter().all(held)
            })
            .map(|manifest| Package { directory: self.package.clone(), manifest })
            .with_context(|| t!("backend.enhance.packageMissing"))
    }

    fn model_record(&self) -> Option<ModelRecord> {
        let record = self.root.join("model").join(format!("{MODEL}.json"));
        self.model().is_file().then(|| serde_json::from_str(&read_text(&record)).unwrap_or_default())
    }

    /// The configuration in use: beside the game while it is placed there, since OptiScaler saves its own
    /// changes to it.
    fn config_file(&self, game_id: &str) -> PathBuf {
        let host = self.find_host(game_id).filter(|host| host.kind() == HostKind::Proxy);
        let beside = host.filter(|_| self.record(game_id).placed.is_some()).map(|host| host.directory().join(CONFIG));
        beside.filter(|file| file.is_file()).unwrap_or_else(|| self.folder(game_id).join(CONFIG))
    }

    fn configured(&self, game_id: &str, settings: &OptiScalerSettings) -> String {
        let home = self.folder(game_id);
        let entries = ini::configuration(settings, &self.libraries(), &home.join(LOG), &home.join(LIVE));
        ini::write(&read_text(&self.config_file(game_id)), &entries)
    }

    fn hotkey(&self) -> Dlss5Hotkey {
        let saved: Option<HotkeyRecord> = serde_json::from_str(&read_text(&self.root.join("dlss5.json"))).ok();
        saved.map(|saved| saved.hotkey).filter(|hotkey| hotkey.is_valid()).unwrap_or_default()
    }

    /// What the running game last said about DLSS 5, or nothing without one. Its file goes stale when the
    /// game ends.
    fn running(&self, game_id: &str) -> Option<LiveState> {
        let file = self.folder(game_id).join(LIVE_STATUS);
        let time = fs::metadata(&file).and_then(|data| data.modified()).ok()?;
        // A file from the near future is as good as a fresh one.
        let age = time.elapsed().unwrap_or_else(|ahead| ahead.duration());
        if age > LIVE_AGE {
            return None;
        }
        serde_json::from_str(&read_text(&file)).ok()
    }

    /// `switch` flips DLSS 5 in the game. Without it only values and key change, and a switch made in the
    /// game stays.
    fn write_live(&self, game_id: &str, settings: &OptiScalerSettings, switch: Option<bool>) -> Result<()> {
        use std::fmt::Write;
        let mut record = self.record(game_id);
        let mut live = record.live.unwrap_or_default();
        if let Some(enabled) = switch {
            live = LiveSwitch { revision: live.revision + 1, enabled };
            record.live = Some(live);
            self.save_record(game_id, &record)?;
        }
        let Dlss5Hotkey { key, modifiers } = self.hotkey();
        let (revision, enabled) = (live.revision, u8::from(live.enabled));
        let mut text = format!("revision={revision}\nenabled={enabled}\nkey={key}\nmodifiers={modifiers}\n");
        for info in &PARAMETERS {
            let _ = writeln!(text, "{}={}", info.ini, js::number(settings.values.get(info.parameter)));
        }
        // The DLL takes a file only once its last line is there.
        text += "end=1\n";
        replace(&self.folder(game_id).join(LIVE), text)
    }

    pub fn settings(&self, game_id: &str) -> OptiScalerSettings {
        let saved = ini::settings(&read_text(&self.config_file(game_id)));
        if self.record(game_id).enabled {
            saved
        } else {
            OptiScalerSettings { upscaler: Upscaler::default(), neural: false, ..saved }
        }
    }

    fn neural_blocked(&self, gpu: Option<&DriverState>) -> Option<NeuralBlocked> {
        let number = |version: &str| version.parse::<f64>().ok();
        let driver = gpu.and_then(|gpu| number(gpu.driver.as_deref()?));
        if gpu.is_some_and(|gpu| gpu.series < MODEL_SERIES) {
            Some(NeuralBlocked::Card)
        } else if driver.is_some_and(|driver| Some(driver) < number(MODEL_DRIVER)) {
            Some(NeuralBlocked::Driver)
        } else {
            (!self.model().is_file()).then_some(NeuralBlocked::Model)
        }
    }

    /// Nothing for a game OptiScaler does not support.
    pub fn status(&self, game_id: &str, gpu: Option<&DriverState>) -> Option<OptiScalerStatus> {
        let host = self.find_host(game_id)?;
        let package = self.package().ok();
        let folder = self.folder(game_id);
        Some(OptiScalerStatus {
            kind: host.kind(),
            enabled: self.record(game_id).enabled,
            blocked: if package.is_none() { Some(Blocked::PackageMissing) } else { host.blocked() },
            settings: self.settings(game_id),
            version: package.as_ref().and_then(|package| package.manifest.version.clone()),
            build: package.as_ref().map(|package| package.manifest.build()),
            model: self.model().is_file().then(|| ModelFile { path: self.model(), version: self.model_version() }),
            neural_blocked: self.neural_blocked(gpu),
            live: self.running(game_id),
            hotkey: self.hotkey(),
            last_run: last_run(&folder.join(LOG)),
            folder,
        })
    }

    /// What the overlay needs, without asking the driver.
    pub fn panel(&self, game_id: &str) -> Dlss5Panel {
        let hotkey = self.hotkey();
        if self.find_host(game_id).is_none() {
            return Dlss5Panel { hotkey, ..Default::default() };
        }
        let (live, settings) = (self.running(game_id), self.settings(game_id));
        Dlss5Panel { available: live.is_some() || settings.neural, live, hotkey, settings: Some(settings) }
    }

    fn is_model(&self, file: &Path) -> bool {
        let model = self.model();
        let size = |file: &Path| fs::metadata(file).ok().filter(fs::Metadata::is_file).map(|data| data.len());
        let (Some(a), Some(b)) = (size(file), size(&model)) else { return false };
        file_identity(file).is_some_and(|found| file_identity(&model) == Some(found))
            || a == b && file_digest(file).is_some_and(|held| file_digest(&model) == Some(held))
    }

    /// The model is 260 MB. A second name for the same file costs nothing where the disk allows one.
    fn link_model(&self, directory: &Path) -> Result<()> {
        let (model, target) = (self.model(), directory.join(MODEL));
        let staged = crate::system::files::temporary_beside(&target, "placing");
        let result = (|| -> Result<()> {
            if fs::hard_link(&model, &staged).is_err() {
                fs::copy(&model, &staged)?;
            }
            fs::rename(&staged, &target)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&staged);
        }
        result
    }

    /// Brings the files of a game up to the package and the settings. Returns the DLL a loader takes along.
    fn prepare(&self, game_id: &str, settings: &OptiScalerSettings) -> Result<Option<PathBuf>> {
        let (package, host) = (self.package()?, self.host(game_id)?);
        let home = self.folder(game_id);
        package.copy(XESS, &self.libraries().join("libxess.dll"))?;
        let text = self.configured(game_id, settings);
        // A game that is already running keeps the switch as it was set there.
        let switch = self.running(game_id).is_none().then_some(settings.neural);
        self.write_live(game_id, settings, switch)?;
        if host.kind() == HostKind::Proxy {
            self.place(game_id, settings, &package, &host.directory(), text)?;
            return Ok(None);
        }
        package.copy(DLL, &home.join(DLL))?;
        package.copy(FORWARDER, &home.join(FORWARDER))?;
        replace(&home.join(CONFIG), text)?;
        if settings.neural && self.model().is_file() && !self.is_model(&home.join(MODEL)) {
            self.link_model(&home)?;
        }
        Ok(Some(home.join(DLL)))
    }

    /// Puts the files beside the game.
    fn place(&self, game_id: &str, settings: &OptiScalerSettings, package: &Package, target: &Path, text: String) -> Result<()> {
        let foreign = |name: &str| Error::msg(t!("backend.enhance.foreignFile", name = name, path = target.display()));
        let mut record = self.record(game_id);
        let is_here = |placed: &Placed| paths::same(&placed.directory, target);
        let mut files = record.placed.clone().filter(is_here).unwrap_or_default().files;
        let model_digest = self.model_record().and_then(|record| record.sha256);
        // A file the manager did not write there belongs to something else, also when it took the place of ours.
        let mut held: BTreeMap<&str, String> = BTreeMap::new();
        for name in [PROXY, FORWARDER, MODEL] {
            let file = target.join(name);
            if !file.is_file() {
                continue;
            }
            let same_file = name == MODEL && file_identity(&file).is_some_and(|id| file_identity(&self.model()) == Some(id));
            let digest = if same_file { model_digest.clone() } else { file_digest(&file) };
            let ours = digest.filter(|digest| files.get(name).is_some_and(|known| known.contains(digest)));
            held.insert(name, ours.ok_or_else(|| foreign(name))?);
        }
        match &record.placed {
            None if target.join(CONFIG).is_file() => return Err(foreign(CONFIG)),
            Some(placed) if !is_here(placed) => self.unplace(game_id)?,
            _ => {}
        }
        // Recorded before anything is written, with what is there now, so an interrupted placement can still
        // be taken back.
        let mut expect = |name: &str, digest: Option<String>| {
            let mut digests: Vec<String> = digest.into_iter().chain(held.get(name).cloned()).collect();
            digests.dedup();
            files.insert(name.to_owned(), digests);
        };
        expect(PROXY, Some(package.digest(DLL)));
        expect(FORWARDER, Some(package.digest(FORWARDER)));
        let needs_model = settings.neural && self.model().is_file();
        let place_model = needs_model && (model_digest.is_none() || held.get(MODEL) != model_digest.as_ref());
        if needs_model {
            expect(MODEL, model_digest);
        }
        record.placed = Some(Placed { directory: target.to_owned(), files });
        self.save_record(game_id, &record)?;
        package.copy(DLL, &target.join(PROXY))?;
        package.copy(FORWARDER, &target.join(FORWARDER))?;
        if place_model {
            self.link_model(target)?;
        }
        replace(&target.join(CONFIG), text)
    }

    /// Takes back what was placed beside the game. The settings come home; a file changed since is not ours
    /// to delete.
    fn unplace(&self, game_id: &str) -> Result<()> {
        let mut record = self.record(game_id);
        let Some(Placed { directory, files }) = record.placed.take() else { return Ok(()) };
        let config = directory.join(CONFIG);
        if config.is_file() {
            replace(&self.folder(game_id).join(CONFIG), fs::read(&config)?)?;
            fs::remove_file(&config)?;
        }
        for (name, digests) in files {
            let file = directory.join(name);
            if file_digest(&file).is_some_and(|digest| digests.contains(&digest)) {
                fs::remove_file(&file)?;
            }
        }
        self.save_record(game_id, &record)
    }

    fn set_enabled(&self, game_id: &str, enabled: bool) -> Result<()> {
        self.save_record(game_id, &Record { enabled, ..self.record(game_id) })
    }

    fn release(&self, game_id: &str) -> Result<()> {
        self.unplace(game_id)?;
        self.set_enabled(game_id, false)
    }

    /// One change at a time. A second one is refused instead of waiting.
    fn locked<R>(&self, work: impl FnOnce() -> Result<R>) -> Result<R> {
        let _busy = match self.busy.try_lock() {
            Err(TryLockError::WouldBlock) => bail!(t!("backend.enhance.busy")),
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Ok(guard) => guard,
        };
        work()
    }

    /// `gpu` is needed to turn DLSS 5 on.
    pub fn set_options(&self, game_id: &str, change: &OptiScalerChange, gpu: Option<&DriverState>) -> Result<()> {
        self.locked(|| {
            let host = self.host(game_id)?;
            let mut settings = self.settings(game_id);
            change.apply(&mut settings)?;
            let (running, enabled) = (self.running(game_id).is_some(), self.record(game_id).enabled);
            // A running game takes everything but another upscaler at once. OptiScaler stays loaded even when
            // nothing needs it any more; the next launch goes without it. Values alone never need the files,
            // which the next launch brings up to date.
            if change.upscaler.is_none() && (running || change.neural.is_none()) {
                replace(&self.config_file(game_id), self.configured(game_id, &settings))?;
                return if running || enabled { self.write_live(game_id, &settings, change.neural) } else { Ok(()) };
            }
            let turns_on = change.neural == Some(true);
            if let Some(blocked) = self.neural_blocked(gpu).filter(|_| turns_on) {
                bail!(blocked.message());
            }
            let (wanted, blocked) = (settings.needs_optiscaler(), host.blocked());
            if let Some(blocked) = blocked.filter(|_| wanted && !enabled) {
                bail!(blocked.message());
            }
            // DLLs of a running game cannot be replaced, and it would not notice them either.
            if enabled != wanted || enabled && turns_on {
                host.assert_stopped()?;
            }
            if wanted && blocked.is_none() {
                self.prepare(game_id, &settings)?;
                return if enabled { Ok(()) } else { self.set_enabled(game_id, true) };
            }
            if enabled && !wanted {
                self.release(game_id)?;
            }
            replace(&self.folder(game_id).join(CONFIG), self.configured(game_id, &settings))
        })
    }

    /// The switch inside a running game, for comparing. It lasts until the game ends, like the key in the
    /// game.
    pub fn set_live(&self, game_id: &str, enabled: bool) -> Result<()> {
        self.locked(|| {
            self.host(game_id)?;
            ensure!(self.running(game_id).is_some(), t!("backend.enhance.notRunning"));
            self.write_live(game_id, &self.settings(game_id), Some(enabled))
        })
    }

    pub fn set_hotkey(&self, hotkey: Dlss5Hotkey) -> Result<()> {
        self.locked(|| {
            ensure!(hotkey.is_valid(), t!("backend.enhance.invalidValue"));
            let hotkey = if hotkey.key == 0 { Dlss5Hotkey::NONE } else { hotkey };
            replace(&self.root.join("dlss5.json"), js::stringify(&HotkeyRecord { hotkey }) + "\n")?;
            for (game_id, _) in &self.hosts {
                if self.record(game_id).enabled {
                    self.write_live(game_id, &self.settings(game_id), None)?;
                }
            }
            Ok(())
        })
    }

    pub fn model_version(&self) -> Option<String> {
        (self.version_of)(&self.model())
    }

    pub fn assert_model_idle(&self) -> Result<()> {
        for (game, host) in &self.hosts {
            ensure!(self.running(game).is_none(), t!("backend.enhance.closeGame"));
            host.assert_stopped()?;
        }
        Ok(())
    }

    pub fn import_model(&self, file: &Path) -> Result<()> {
        self.assert_model_idle()?;
        let stage = Staging::new(&self.model())?;
        let copy = stage.0.join(MODEL);
        fs::copy(file, &copy)?;
        let digest = hash::sha256_file(&copy)?;
        self.install_model(&copy, digest, None, &CancelToken::new())
    }

    /// The file is already on the destination volume. Keep the previous DLL on disk for rollback.
    pub(super) fn install_model(&self, file: &Path, digest: String, expected: Option<&str>, cancel: &CancelToken) -> Result<()> {
        let version = inspect_model(file, self.signer_of, self.version_of)?;
        ensure!(expected.is_none_or(|v| compare(v, &version) == Some(std::cmp::Ordering::Equal)),
            t!("backend.enhance.download.mismatch"));
        self.locked(|| {
            let model = self.model();
            ensure_plain(&model)?;
            if expected.is_some() && let Some(held) = self.model_version() {
                ensure!(newer(&version, &held), t!("desktop.packages.newer"));
            }
            self.assert_model_idle()?;
            let backup = file.with_file_name("previous.dll");
            let previous = model.try_exists()?;
            if previous && fs::hard_link(&model, &backup).is_err() {
                fs::copy(&model, &backup)?;
            }
            cancel.check()?;
            fs::rename(file, &model)?;
            let record = ModelRecord { version: Some(version), sha256: Some(digest) };
            if let Err(error) = json_store::write(&model.with_file_name(format!("{MODEL}.json")), &record) {
                if previous {
                    fs::rename(&backup, &model)?;
                } else {
                    fs::remove_file(&model)?;
                }
                return Err(error);
            }
            Ok(())
        })
    }

    /// Before a launch: the DLLs the loader takes along. A game that does not need OptiScaler gets none.
    pub fn prepare_launch(&self, game_id: &str) -> Result<Vec<PathBuf>> {
        self.locked(|| self.prepare_when_idle(game_id))
    }

    fn prepare_when_idle(&self, game_id: &str) -> Result<Vec<PathBuf>> {
        if self.find_host(game_id).is_none() || !self.record(game_id).enabled {
            return Ok(Vec::new());
        }
        let settings = self.settings(game_id);
        if !settings.needs_optiscaler() {
            self.release(game_id)?;
            return Ok(Vec::new());
        }
        Ok(self.prepare(game_id, &settings)?.into_iter().collect())
    }
}

#[cfg(test)]
mod tests;
