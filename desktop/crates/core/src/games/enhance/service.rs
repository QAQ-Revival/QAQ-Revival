//! The picture enhancement page and what a launch takes from it.

use std::{
    fs,
    sync::{LazyLock, Mutex, PoisonError},
};

use super::{
    dlss_files::{SIGNER_OF, find_dlss},
    dlss5::{Dlss5Hotkey, Dlss5Parameter},
    driver_profile::{self, DlssFrames, DlssModel, DriverChange, DriverState},
    model_download,
    optiscaler::{Blocked, Dlss5Panel, Host, HostKind, OptiScaler, OptiScalerChange, OptiScalerStatus},
};
use crate::{
    dialogs::{self, FileFilter, PickOptions},
    games::{
        definitions::{
            ENDFIELD, GENSHIN_IMPACT, NEVERNESS, SILVER_PALACE, STAR_RAIL, WUTHERING_WAVES, ZENLESS_ZONE_ZERO,
        },
        endfield::service::is_efmr_current,
        running_programs::running_programs,
        settings,
    },
    prelude::*,
    support::jobs::{self, JobProgress, JobSpec},
    task::CancelToken,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverView {
    #[serde(flatten)]
    pub state: DriverState,
    /// Why the driver could not be read.
    pub error: Option<String>,
}

/// Which parts of DLSS the game ships.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameFiles {
    pub upscaling: bool,
    pub frame_generation: bool,
}

/// The release of the DLSS 5 model the manager can fetch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOffer {
    pub version: String,
    pub page: String,
    /// A download is running.
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnhanceView {
    pub game_id: String,
    pub driver: DriverView,
    pub files: GameFiles,
    /// Nothing for a game OptiScaler does not support.
    pub injection: Option<OptiScalerStatus>,
    pub download: ModelOffer,
}

/// What a launch takes along, and what to say when it goes without OptiScaler.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchFiles {
    /// DLLs for the loader, in order.
    pub libraries: Vec<PathBuf>,
    pub notice: Option<String>,
}

fn failure(key: &str) -> Error {
    Error::msg(t!(format!("backend.enhance.{key}")))
}

/// The game's folder, empty while it is not set.
fn game_folder(game_id: &str) -> PathBuf {
    settings::game_paths(game_id).game.and_then(|path| path.parent().map(Path::to_path_buf)).unwrap_or_default()
}

/// The executable NVIDIA's profile of a game names. Wuthering Waves' profile lists its launcher next to the
/// generic name of the game process, which alone finds no profile. NVIDIA has no profile of Azur Promilia.
fn executable(game_id: &str) -> Result<&'static str> {
    Ok(match game_id {
        ENDFIELD => "Endfield.exe",
        WUTHERING_WAVES => "Wuthering Waves.exe",
        ZENLESS_ZONE_ZERO => "ZenlessZoneZero.exe",
        STAR_RAIL => "StarRail.exe",
        NEVERNESS => "HTGame.exe",
        SILVER_PALACE => "SilverPalaceClient-Win64-Shipping.exe",
        // The two builds of the game have a profile each.
        GENSHIN_IMPACT => {
            let path = settings::game_paths(game_id).game;
            let name = path.as_deref().and_then(Path::file_name).unwrap_or_default();
            if name.eq_ignore_ascii_case("YuanShen.exe") { "YuanShen.exe" } else { "GenshinImpact.exe" }
        }
        _ => return Err(failure("unsupported")),
    })
}

fn assert_stopped(program: &str) -> Result<()> {
    let running = running_programs(&[program]).map_err(|_| failure("processUnknown"))?;
    if running.is_empty() { Ok(()) } else { Err(failure("closeGame")) }
}

/// Endfield takes OptiScaler through EFMR's loader.
struct Endfield;

impl Host for Endfield {
    fn kind(&self) -> HostKind {
        HostKind::Loader
    }
    fn blocked(&self) -> Option<Blocked> {
        (!is_efmr_current()).then_some(Blocked::NeedsEfmr)
    }
    fn directory(&self) -> PathBuf {
        PathBuf::new()
    }
    fn assert_stopped(&self) -> Result<()> {
        assert_stopped("Endfield.exe")
    }
}

/// Wuthering Waves is started by its own launcher, so OptiScaler sits beside the game.
struct WutheringWaves;

const WUWA_PROGRAM: &str = "Client-Win64-Shipping.exe";

impl Host for WutheringWaves {
    fn kind(&self) -> HostKind {
        HostKind::Proxy
    }
    fn blocked(&self) -> Option<Blocked> {
        (!self.directory().join(WUWA_PROGRAM).is_file()).then_some(Blocked::GameMissing)
    }
    fn directory(&self) -> PathBuf {
        game_folder(WUTHERING_WAVES).join(r"Client\Binaries\Win64")
    }
    fn assert_stopped(&self) -> Result<()> {
        assert_stopped(WUWA_PROGRAM)
    }
}

fn optiscaler() -> &'static OptiScaler {
    static SERVICE: LazyLock<OptiScaler> = LazyLock::new(|| {
        OptiScaler::new(
            paths::data_root().join("OptiScaler"),
            paths::components_dir().join("optiscaler"),
            vec![(ENDFIELD, Box::new(Endfield)), (WUTHERING_WAVES, Box::new(WutheringWaves))],
            SIGNER_OF,
        )
    });
    &SERVICE
}

/// The download of the model that is running, to stop it.
static DOWNLOAD: Mutex<Option<CancelToken>> = Mutex::new(None);

fn running_download() -> Option<CancelToken> {
    DOWNLOAD.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

fn view(game_id: &str, driver: Result<DriverState>) -> EnhanceView {
    let (state, error) = match driver {
        Ok(state) => (state, None),
        Err(error) => {
            warn!("[Enhance] reading the NVIDIA profile failed: {error:#}");
            let unknown = DriverState { supported: true, max_frames: 1, ..Default::default() };
            (unknown, Some(t!("backend.enhance.driverUnreadable")))
        }
    };
    let files = find_dlss(&game_folder(game_id));
    EnhanceView {
        game_id: game_id.to_owned(),
        injection: optiscaler().status(game_id, Some(&state)),
        driver: DriverView { state, error },
        files: GameFiles { upscaling: files.upscaling.is_some(), frame_generation: files.frame_generation.is_some() },
        download: ModelOffer {
            version: model_download::VERSION.to_owned(),
            page: model_download::PAGE.to_owned(),
            active: running_download().is_some(),
        },
    }
}

pub fn status(game_id: &str) -> Result<EnhanceView> {
    Ok(view(game_id, driver_profile::read(executable(game_id)?)))
}

/// The model and multiplier NVIDIA's newest DLL offers on this card. Frame generation itself stays the game's
/// switch.
pub fn recommend(game_id: &str) -> Result<EnhanceView> {
    let before = driver_profile::read(executable(game_id)?)?;
    let has_frames = before.max_frames > 2 && find_dlss(&game_folder(game_id)).frame_generation.is_some();
    let frames = has_frames.then_some(DlssFrames::Fixed(4));
    set_driver(game_id, &DriverChange { model: Some(DlssModel::Latest), quality: None, frames })
}

pub fn set_driver(game_id: &str, change: &DriverChange) -> Result<EnhanceView> {
    let state = driver_profile::write(executable(game_id)?, change).map_err(|error| {
        warn!("[Enhance] writing the NVIDIA profile failed: {error:#}");
        Error::msg(t!("backend.enhance.driverRefused", reason = error))
    })?;
    Ok(view(game_id, Ok(state)))
}

pub fn set_options(game_id: &str, change: &OptiScalerChange) -> Result<EnhanceView> {
    let turns_on = change.neural == Some(true);
    let gpu = if turns_on { Some(driver_profile::read(executable(game_id)?)?) } else { None };
    optiscaler().set_options(game_id, change, gpu.as_ref())?;
    status(game_id)
}

/// Nothing when the user picks no file.
pub fn import_model(game_id: &str) -> Result<Option<EnhanceView>> {
    let options = PickOptions {
        title: t!("backend.enhance.chooseModel"),
        filters: vec![FileFilter { name: "nvngx_dlssnr.dll".into(), extensions: vec!["dll".into()] }],
        ..Default::default()
    };
    let Some(file) = dialogs::pick_file(&options) else { return Ok(None) };
    optiscaler().import_model(&file)?;
    status(game_id).map(Some)
}

/// Forgets the running download when it ends, however it does.
struct Downloading(PathBuf);

impl Downloading {
    fn begin(cancel: &CancelToken) -> Result<Self> {
        let mut running = DOWNLOAD.lock().unwrap_or_else(PoisonError::into_inner);
        if running.is_some() {
            return Err(failure("busy"));
        }
        *running = Some(cancel.clone());
        Ok(Self(optiscaler().model().with_file_name(".incoming")))
    }
}

impl Drop for Downloading {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
        *DOWNLOAD.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

pub fn download_model(game_id: &str) -> Result<EnhanceView> {
    let cancel = CancelToken::new();
    let downloading = Downloading::begin(&cancel)?;
    let job = JobSpec::new("component-update", "downloads.jobs.kinds.componentUpdate")
        .value("name", t!("backend.enhance.download.name"))
        .value("version", model_download::VERSION)
        .cancel(&cancel);
    jobs::track(job, |job| {
        let file = model_download::download(&downloading.0, &cancel, |done, total| {
            let progress = JobProgress::phase("downloads.jobs.phases.download");
            job.progress(progress.of(done, total.unwrap_or_default()).bytes());
        })?;
        job.progress(JobProgress::phase("downloads.jobs.phases.install"));
        optiscaler().import_model(&file)
    })?;
    drop(downloading);
    status(game_id)
}

pub fn cancel_download() {
    if let Some(cancel) = running_download() {
        cancel.cancel();
    }
}

pub fn set_live(game_id: &str, enabled: bool) -> Result<Dlss5Panel> {
    optiscaler().set_live(game_id, enabled)?;
    Ok(panel(game_id))
}

pub fn set_hotkey(game_id: &str, hotkey: Dlss5Hotkey) -> Result<EnhanceView> {
    optiscaler().set_hotkey(hotkey)?;
    status(game_id)
}

pub fn panel(game_id: &str) -> Dlss5Panel {
    optiscaler().panel(game_id)
}

/// Changes values of DLSS 5 alone, which a running game takes within a fifth of a second. It asks
/// neither the driver nor the game's folder, so a slider may call it while it moves.
pub fn set_values(game_id: &str, values: &[(Dlss5Parameter, f64)]) -> Result<Dlss5Panel> {
    if !values.is_empty() {
        let change = OptiScalerChange { values: values.to_vec(), ..Default::default() };
        optiscaler().set_options(game_id, &change, None)?;
    }
    Ok(panel(game_id))
}

/// The overlay belongs to the game it shows.
pub fn overlay_panel() -> Dlss5Panel {
    panel(&settings::active_game_id())
}

/// Turning DLSS 5 on for good is the settings page's to do, where its requirements are checked.
pub fn overlay_set(live: Option<bool>, values: &[(Dlss5Parameter, f64)]) -> Result<Dlss5Panel> {
    let game_id = settings::active_game_id();
    if let Some(live) = live {
        optiscaler().set_live(&game_id, live)?;
    }
    set_values(&game_id, values)
}

/// Called before a game starts. Enhancement never keeps a game from starting: a failure becomes the notice.
pub fn prepare_launch(game_id: &str) -> LaunchFiles {
    match optiscaler().prepare_launch(game_id) {
        Ok(libraries) => LaunchFiles { libraries, notice: None },
        Err(error) => {
            warn!("[Enhance] launching without OptiScaler: {error:#}");
            LaunchFiles { libraries: Vec::new(), notice: Some(t!("backend.enhance.skipped", reason = error)) }
        }
    }
}
