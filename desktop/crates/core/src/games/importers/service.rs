//! Starts a game with its importer, without any other launcher: the folder is installed if it is not there yet,
//! `d3dx.ini` names the game, the settings Mods depend on are set, and the loader brings the runtime in.

use std::{fs, sync::LazyLock, time::Duration};

use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

use super::{
    files, game_settings,
    profiles::{StartOptions, profile},
};
use crate::{
    games::{
        importer_launch::{Launched, Loader, RUNTIME, StartRequest, StartWay},
        running_programs::running_programs,
        settings,
    },
    install::{
        mi_forks::{self, RuntimeBackend},
        xxmi,
    },
    prelude::*,
};

const TEXTS: &str = "backend.importers";
/// Longer than the loader itself waits: a minute for the game's process and 90 seconds for the hook.
const TIMEOUT: Duration = Duration::from_secs(160);

/// What the user asked for beside the configured game.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// The user's own words for the game.
    pub args: Vec<String>,
    /// The launcher program Endfield insists on.
    pub parent: Option<PathBuf>,
    /// Start this copy of the game instead.
    pub replace: Option<PathBuf>,
    /// Bring the runtime in with 3DMigoto's hook or without it, instead of what the importer's authors chose.
    pub hook: Option<bool>,
    /// The user starts the game.
    pub manual: bool,
}

/// A start that is ready. Bridges and other tools write into the folder between this and [`launch`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub request: StartRequest,
    /// Something to say with the start.
    pub notice: Option<String>,
}

fn failure(key: &str) -> Error {
    Error::msg(t!(format!("{TEXTS}.{key}")))
}

/// The importer's folder, whether or not anything is in it yet.
pub fn importer_root(game_id: &str) -> Result<PathBuf> {
    ensure!(profile(game_id).is_some(), t!("settings.mi.unsupported"));
    let mods = settings::game_paths(game_id).folder_mods;
    mods.and_then(|mods| files::root_of(&mods)).ok_or_else(|| Error::msg(t!("settings.mi.modsFolderRequired")))
}

/// What a start asks of the rest of the manager and of the system.
struct Host {
    root: Box<dyn Fn(&str) -> Result<PathBuf> + Send + Sync>,
    install: Box<dyn Fn(&str) -> Result<()> + Send + Sync>,
    /// The first of these programs that runs.
    running: Box<dyn Fn(&[&str]) -> Result<Option<String>> + Send + Sync>,
    adjust: Box<dyn Fn(&str, &Path) -> Result<()> + Send + Sync>,
    screen: fn() -> Option<(u32, u32)>,
    loader: Loader,
}

static HOST: LazyLock<Host> = LazyLock::new(|| Host {
    root: Box::new(importer_root),
    install: Box::new(xxmi::install),
    running: Box::new(|names| Ok(running_programs(names)?.into_iter().next().map(|program| program.name))),
    adjust: Box::new(game_settings::adjust),
    screen: main_screen,
    loader: Loader::new(TIMEOUT),
});

/// The size of the main screen in pixels. The process is aware of each monitor's scale, so it is not scaled.
fn main_screen() -> Option<(u32, u32)> {
    // SAFETY: neither call takes a pointer.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    Some((u32::try_from(width).ok()?, u32::try_from(height).ok()?)).filter(|(width, height)| *width > 0 && *height > 0)
}

impl Host {
    fn prepare(&self, game: &GameConfig, program: Option<&Path>, options: &Options) -> Result<Plan> {
        let id = game.id();
        let profile = profile(&id).ok_or_else(|| failure("unsupported"))?;
        let program = program.filter(|file| file.is_file()).ok_or_else(|| failure("gameRequired"))?;
        // The XXMI Launcher writes into the same folder, for those who still open it.
        let others: Vec<&str> = profile.programs.iter().copied().chain(["XXMI Launcher.exe"]).collect();
        if let Some(name) = (self.running)(&others)? {
            bail!(t!("backend.importers.closeFirst", name = name));
        }
        let root = (self.root)(&id)?;
        if !files::is_installed(&root, &id) {
            (self.install)(&id)?;
        }
        let runtime = fs::read(root.join(RUNTIME)).ok();
        let tier = game.text("wuwaResourceTier");
        let start = (profile.start)(&StartOptions {
            program: options.replace.as_deref().unwrap_or(program),
            args: &options.args,
            parent: options.parent.as_deref(),
            backend: runtime.map_or(RuntimeBackend::Dx11, |bytes| mi_forks::runtime_backend(&bytes)),
            resource_tier: &tier,
        });
        let start = start.ok_or_else(|| failure("gameRequired"))?;
        let mut request = StartRequest { root, ..start.request };
        request.hook = options.hook.unwrap_or(request.hook);
        if options.manual {
            request.start = Some(StartWay::Manual);
        }
        files::prepare_config(&request.root, &id, &start.target, (self.screen)())?;
        let mut notice = None;
        if game.flag("adjustGameSettings", true)
            && let Err(error) = (self.adjust)(&id, program)
        {
            // The game starts all the same; its Mods may not look right until the settings are.
            warn!("[Importer] Game settings for Mods could not be set: {error:#}");
            let once = error_code(&error) == Some(game_settings::START_ONCE);
            notice = Some(t!(format!("{TEXTS}.{}", if once { "settingsStartOnce" } else { "settingsFailed" })));
        }
        Ok(Plan { request, notice })
    }
}

/// Everything up to the start. `program` is the game's as configured.
pub fn prepare_launch(game: &GameConfig, program: Option<&Path>, options: &Options) -> Result<Plan> {
    HOST.prepare(game, program, options)
}

/// `earlier` and `libraries` are DLLs of other tools to load before and after the runtime.
pub fn launch(plan: &Plan, earlier: Vec<PathBuf>, libraries: Vec<PathBuf>) -> Result<Launched> {
    HOST.loader.launch(TEXTS, &StartRequest { earlier, libraries, ..plan.request.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::{
        definitions::GENSHIN_IMPACT,
        importer_launch::tests::{Started, answering},
        test_files::write,
    };
    use std::sync::{Arc, Mutex};

    struct Fixture {
        folder: tempfile::TempDir,
        program: PathBuf,
        game: GameConfig,
        calls: Arc<Mutex<Vec<String>>>,
        started: Started,
        host: Host,
    }

    const LOADED: &str = r#"{"request":"REQUEST","state":"loaded","pid":7,"error":0}"#;

    fn fixture(running: Option<&'static str>, settings: Option<&'static str>) -> Fixture {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("GIMI");
        let program = write(folder.path(), "game/YuanShen.exe", "");
        let (loader, started) = answering(&write(folder.path(), "EFMRLoader.exe", ""), LOADED);
        let calls = Arc::<Mutex<Vec<String>>>::default();
        let host = Host {
            root: Box::new({
                let root = root.clone();
                move |_| Ok(root.clone())
            }),
            install: Box::new({
                let calls = calls.clone();
                move |_| {
                    calls.lock().unwrap().push("install".into());
                    for name in ["d3d11.dll", "Core/GIMI/main.ini"] {
                        write(&root, name, "");
                    }
                    write(&root, "d3dx.ini", "[Loader]\r\ntarget = other.exe\r\nloader = x\r\n");
                    Ok(())
                }
            }),
            running: Box::new(move |_| Ok(running.map(str::to_owned))),
            adjust: Box::new({
                let calls = calls.clone();
                move |id, _| {
                    calls.lock().unwrap().push(format!("adjust {id}"));
                    settings.map_or(Ok(()), |code| Err(coded(code, "no")))
                }
            }),
            screen: || None,
            loader,
        };
        let mut game = GameConfig::default();
        game.set("id", GENSHIN_IMPACT);
        Fixture { folder, program, game, calls, started, host }
    }

    #[test]
    fn a_start_installs_what_is_missing_names_the_game_and_hands_the_loader_its_way_in() {
        let mut f = fixture(None, None);
        let options = Options { args: vec!["-popupwindow".into()], ..Default::default() };
        let plan = f.host.prepare(&f.game, Some(&f.program), &options).unwrap();
        let config = fs::read_to_string(f.folder.path().join(r"GIMI\d3dx.ini")).unwrap();
        assert!(config.contains("target = YuanShen.exe\r\nloader = EFMRLoader.exe"));
        let request = StartRequest { earlier: vec![r"C:\first.dll".into()], ..plan.request };
        assert_eq!(f.host.loader.launch(TEXTS, &request).unwrap().pid, Some(7));
        assert_eq!(*f.calls.lock().unwrap(), ["install", "adjust genshin-impact"]);
        let words = f.started.lock().unwrap()[0].join("|");
        assert!(words.ends_with(r"|--method|hook|--start|shell|--before|C:\first.dll|--arg|-popupwindow"));

        // Genshin's own options: a copy of the game, a remote thread, or a start by hand.
        let copy = write(f.folder.path(), "game/g0123456789abcdef.exe", "");
        f.game.set("adjustGameSettings", false);
        let options = Options { replace: Some(copy.clone()), hook: Some(false), manual: true, ..Default::default() };
        let other = f.host.prepare(&f.game, Some(&f.program), &options).unwrap().request;
        assert_eq!((other.program, other.hook, other.start), (copy, false, Some(StartWay::Manual)));
        assert_eq!(f.calls.lock().unwrap().len(), 2, "installed once, and the switch keeps the game's settings");
    }

    #[test]
    fn a_running_game_stops_the_start_and_settings_that_cannot_be_changed_are_only_told() {
        let busy = fixture(Some("YuanShen.exe"), None);
        let error = busy.host.prepare(&busy.game, Some(&busy.program), &Options::default()).unwrap_err();
        assert_eq!(error.to_string(), t!("backend.importers.closeFirst", name = "YuanShen.exe"));
        assert!(busy.calls.lock().unwrap().is_empty());
        let f = fixture(None, Some(game_settings::START_ONCE));
        let plan = f.host.prepare(&f.game, Some(&f.program), &Options::default()).unwrap();
        assert_eq!(plan.notice, Some(t!("backend.importers.settingsStartOnce")));
    }
}
