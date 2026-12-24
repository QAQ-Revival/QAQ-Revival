//! APMI, the 3DMigoto importer of Azur Promilia. This holds what is particular to the game: which client it is, the
//! arguments it wants, and when it cannot be started.

use std::{sync::LazyLock, time::Duration};

use super::paths::{self as client, Client, EXECUTABLES, LAUNCHERS, Region};
pub use crate::games::importer_launch::ComponentVersion;
use crate::{
    games::{
        definitions::AZUR_PROMILIA,
        importer_launch::{ImporterFolder, Launched, Loader, StartRequest},
        pak::Check,
        running_programs::{RunningProgram, running_programs},
        settings,
    },
    install::{
        component_packages::{Component, component_package},
        mi_forks,
    },
    prelude::*,
    support::task::Solo,
};

const TEXTS: &str = "backend.apmi";
/// APMI is a Direct3D 11 loader. Without the second word the game asks to be opened from its launcher and quits.
const ARGUMENTS: [&str; 2] = ["-dx11", "-start=azurpromilia_launcher"];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApmiPaths {
    pub root: PathBuf,
    pub mods: PathBuf,
    pub game: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApmiStatus {
    pub installed: bool,
    /// The files differ from the packages the manager ships.
    pub outdated: bool,
    pub runtime: ComponentVersion,
    pub core: ComponentVersion,
    pub paths: ApmiPaths,
    pub checks: Vec<Check>,
}

/// Where the game and its Mods are, as configured.
#[derive(Clone, Debug, Default)]
struct Configured {
    game: Option<PathBuf>,
    mods: Option<PathBuf>,
}

struct Service {
    folder: ImporterFolder,
    loader: Loader,
    configured: Box<dyn Fn() -> Configured + Send + Sync>,
    running: Box<dyn Fn(&[&str]) -> Result<Vec<RunningProgram>> + Send + Sync>,
}

static SERVICE: LazyLock<Service> = LazyLock::new(|| Service {
    folder: ImporterFolder {
        root: paths::data_root().join("APMI"),
        runtime: Box::new(|| component_package(Component::XxmiRuntime).active()),
        core: Box::new(|| {
            let directory = mi_forks::bundle_directory("apmi-core")?;
            mi_forks::load_package(&directory, "https://github.com/myparsleycat/APMI-Package")
        }),
        core_script: "Core/APMI/main.ini",
        // The package leaves shader hunting on, which writes its own text over the picture. It starts off here; a Mod
        // author sets it again in d3dx.ini.
        defaults: vec![("Hunting", "hunting", "0".into())],
        texts: TEXTS,
        operation: Solo::new(),
    },
    loader: Loader::new(Duration::from_secs(30)),
    configured: Box::new(|| {
        let paths = settings::game_paths(AZUR_PROMILIA);
        Configured { game: paths.game, mods: paths.mods }
    }),
    running: Box::new(running_programs),
});

fn failure(key: &str) -> Error {
    Error::msg(t!(format!("{TEXTS}.{key}")))
}

/// The user's own words after the two the game needs. None may pick another renderer or name another launcher.
fn game_arguments(args: &[String]) -> Vec<String> {
    let taken = |word: &str| {
        let word = word.to_ascii_lowercase();
        let Some(word) = word.strip_prefix(['-', '/']) else { return false };
        matches!(word, "dx11" | "dx12" | "d3d11" | "d3d12" | "start")
            || word.starts_with("force-")
            || word.starts_with("start=")
    };
    let own = args.iter().filter(|word| !taken(word)).cloned();
    ARGUMENTS.map(str::to_owned).into_iter().chain(own).collect()
}

/// Which client this is, or the text that says why it cannot be started with Mods.
fn read_client(game: Option<&Path>) -> Result<Client, &'static str> {
    let client = game.and_then(client::describe_client).ok_or("gameRequired")?;
    match client.region {
        Some(Region::WeGame) => Err("wegameOnly"),
        Some(Region::Korea) => Err("nexonOnly"),
        _ => Ok(client),
    }
}

impl Service {
    fn mods(&self) -> PathBuf {
        self.folder.root.join("Mods")
    }

    fn assert_game_closed(&self) -> Result<()> {
        ensure!((self.running)(&EXECUTABLES)?.is_empty(), failure("gameRunning"));
        Ok(())
    }

    /// APMI reads its own folder only.
    fn mods_elsewhere(&self, configured: &Configured) -> bool {
        configured.mods.as_ref().is_some_and(|mods| !paths::same(mods, self.mods()))
    }

    fn status(&self) -> ApmiStatus {
        let configured = (self.configured)();
        let client = read_client(configured.game.as_deref());
        let files = self.folder.inspect();
        let elsewhere = self.mods_elsewhere(&configured);
        let (root, mods) = (self.folder.root.display(), self.mods());
        let check = |id: &str, ok: bool, message: String| Check {
            id: id.into(),
            title: t!(format!("{TEXTS}.{id}Title")),
            ok,
            message,
        };
        let state = match (files.installed, files.outdated) {
            (false, _) => "notInstalled",
            (true, true) => "filesOutdated",
            (true, false) => "filesReady",
        };
        let found = match &client {
            Ok(client) => client.executable.display().to_string(),
            Err(problem) => t!(format!("{TEXTS}.{problem}")),
        };
        let folder = if elsewhere {
            t!("backend.apmi.modsElsewhere", path = mods.display())
        } else {
            mods.display().to_string()
        };
        ApmiStatus {
            installed: files.installed,
            outdated: files.outdated,
            runtime: files.runtime,
            core: files.core,
            checks: vec![
                check("game", client.is_ok(), found),
                check("files", files.installed && !files.outdated, t!(format!("{TEXTS}.{state}"), path = root)),
                check("mods", !elsewhere, folder),
            ],
            paths: ApmiPaths {
                root: self.folder.root.clone(),
                mods,
                game: client.map(|client| client.executable).ok().or(configured.game).unwrap_or_default(),
            },
        }
    }

    /// The client to start, once nothing stands in the way. The official launcher has to be closed as well: it starts
    /// a game of its own, without APMI, next to this one.
    fn startable(&self) -> Result<Client> {
        let configured = (self.configured)();
        let client = read_client(configured.game.as_deref()).map_err(failure)?;
        ensure!(!self.mods_elsewhere(&configured), t!("backend.apmi.modsElsewhere", path = self.mods().display()));
        self.assert_game_closed()?;
        let running = (self.running)(&LAUNCHERS)?;
        if !running.is_empty() {
            let launchers = client::official_launchers(&client.executable);
            let own = |program: &RunningProgram| {
                program.file.as_ref().is_some_and(|file| launchers.iter().any(|launcher| paths::same(launcher, file)))
            };
            ensure!(!running.iter().any(own), failure("launcherRunning"));
        }
        Ok(client)
    }

    fn prepare_launch(&self) -> Result<()> {
        let client = self.startable()?;
        let program = client.executable.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.folder.prepare_launch(&program, || self.assert_game_closed())
    }

    fn launch(&self, args: &[String]) -> Result<Launched> {
        let client = self.startable()?;
        self.loader.launch(
            TEXTS,
            &StartRequest {
                root: self.folder.root.clone(),
                program: client.executable,
                args: game_arguments(args),
                ..Default::default()
            },
        )
    }
}

pub fn status() -> ApmiStatus {
    SERVICE.status()
}

pub fn install() -> Result<ApmiStatus> {
    SERVICE.folder.install(|| SERVICE.assert_game_closed())?;
    settings::notify_games_changed();
    Ok(SERVICE.status())
}

/// Installs or updates the folder and names the game in it. The bridges write into the folder after this.
pub fn prepare_launch() -> Result<()> {
    SERVICE.prepare_launch()
}

/// Starts the game. `args` are the user's own words for it.
pub fn launch(args: &[String]) -> Result<Launched> {
    SERVICE.launch(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::{
        importer_launch::tests::{Started, answering},
        test_files::write,
    };
    use std::{
        fs,
        os::windows::fs::MetadataExt as _,
        sync::{Arc, Mutex},
    };

    const D3DX: &str = "[Loader]\n; Target process:\ntarget = AzurPromilia.exe\nmodule = d3d11.dll\n\n[Include]\ninclude = Core\\APMI\\main.ini\ninclude_recursive = Mods\n\n[Hunting]\nhunting = 1\n";
    const SOURCE: &str = "https://github.com/example/package";

    struct Fixture {
        _folder: tempfile::TempDir,
        root: PathBuf,
        data: PathBuf,
        game: PathBuf,
        configured: Arc<Mutex<Configured>>,
        running: Arc<Mutex<Vec<RunningProgram>>>,
        started: Started,
        service: Service,
    }

    fn package(root: &Path, name: &str, contents: &[(&str, &str)]) -> Box<dyn Fn() -> Result<mi_forks::Bundle> + Send + Sync> {
        let directory = root.join("packages").join(name);
        let mut files = Map::new();
        for (file, text) in contents {
            write(&directory, file, text);
            files.insert(file.to_string(), mi_forks::sha256(text.as_bytes()).into());
        }
        let manifest = json!({ "source": SOURCE, "sourceCommit": "a".repeat(40), "version": "0.5.0", "files": files });
        write(&directory, "component.json", manifest.to_string());
        Box::new(move || mi_forks::load_package(&directory, SOURCE))
    }

    fn fixture(game: &str) -> Fixture {
        let folder = tempfile::tempdir().unwrap();
        let root = paths::resolve(folder.path());
        let data = root.join(r"data\APMI");
        let game = write(&root, game, "game");
        let configured = Arc::new(Mutex::new(Configured { game: Some(game.clone()), mods: Some(data.join("Mods")) }));
        let running = Arc::new(Mutex::new(Vec::<RunningProgram>::new()));
        let loader = write(&root, "EFMRLoader.exe", "");
        let (loader, started) = answering(&loader, r#"{"request":"REQUEST","state":"loaded","pid":42,"error":0}"#);
        let core = [
            ("Core/APMI/main.ini", "global $version = 0.50\n"),
            ("Core/APMI/API.ini", "api"),
            ("d3dx.ini", D3DX),
            ("licenses/APMI-Package.txt", "GPL"),
        ];
        let service = Service {
            folder: ImporterFolder {
                root: data.clone(),
                runtime: package(&root, "runtime", &[("d3d11.dll", "runtime 1"), ("source.zip", "source")]),
                core: package(&root, "core", &core),
                core_script: "Core/APMI/main.ini",
                defaults: vec![("Hunting", "hunting", "0".into())],
                texts: TEXTS,
                operation: Solo::new(),
            },
            loader,
            configured: Box::new({
                let configured = configured.clone();
                move || configured.lock().unwrap().clone()
            }),
            running: Box::new({
                let running = running.clone();
                move |names| {
                    let programs = running.lock().unwrap();
                    Ok(programs.iter().filter(|program| names.contains(&&*program.name)).cloned().collect())
                }
            }),
        };
        Fixture { _folder: folder, root, data, game, configured, running, started, service }
    }

    fn program(name: &str, file: Option<&Path>) -> Vec<RunningProgram> {
        vec![RunningProgram { name: name.into(), pid: 1, file: file.map(Path::to_path_buf) }]
    }

    #[test]
    fn installing_and_repairing_write_the_packages_files_and_leave_the_users_alone() {
        let f = fixture("YostarGames/AZUPRO_JP/AzurPromiliaJP.exe");
        let install = || f.service.folder.install(|| f.service.assert_game_closed());
        let read = |name: &str| fs::read_to_string(f.data.join(name)).unwrap();
        assert_eq!(f.service.status().checks.iter().map(|check| check.ok).collect::<Vec<_>>(), [true, false, true]);
        install().unwrap();
        let state = f.service.status();
        assert!(state.installed && !state.outdated && state.checks.iter().all(|check| check.ok));
        let build = Some("a".repeat(12));
        assert_eq!(state.core, ComponentVersion { version: Some("0.5.0".into()), build: build.clone() });
        assert_eq!(state.runtime.build, build);
        assert_eq!(state.paths, ApmiPaths { root: f.data.clone(), mods: f.data.join("Mods"), game: f.game.clone() });
        assert_eq!(read("d3dx.ini"), D3DX.replace("hunting = 1", "hunting = 0"));
        assert!(!f.data.join("source.zip").exists(), "of the runtime package only the DLL");

        let edited = "; mine\r\n[Loader]\r\ntarget = AzurPromilia.exe\r\n[Include]\r\ninclude = qaqm\\qaqm_includer.ini\r\n";
        write(&f.data, "d3dx.ini", edited);
        let kept = [("Mods/Tia/DISABLED_Dress/mod.ini", "mod"), ("d3dx_user.ini", "$x = 1"), ("qaqm/qaqm_includer.ini", "b")];
        for (name, text) in kept {
            write(&f.data, name, text);
        }
        write(&f.data, "Core/APMI/API.ini", "damaged");
        let written = fs::metadata(f.data.join("d3d11.dll")).unwrap().creation_time();
        let damaged = f.service.status();
        assert_eq!((damaged.outdated, damaged.core.build), (true, None));
        *f.running.lock().unwrap() = program("AzurPromiliaJP.exe", None);
        assert!(install().is_err());
        assert_eq!(read("Core/APMI/API.ini"), "damaged");
        f.running.lock().unwrap().clear();
        install().unwrap();
        assert_eq!((read("Core/APMI/API.ini").as_str(), read("d3dx.ini").as_str()), ("api", edited));
        for (name, text) in kept {
            assert_eq!(read(name), text);
        }
        assert_eq!(fs::metadata(f.data.join("d3d11.dll")).unwrap().creation_time(), written, "an intact file stays");
        f.service.prepare_launch().unwrap();
        assert_eq!(read("d3dx.ini"), edited.replace("AzurPromilia.exe", "AzurPromiliaJP.exe"));
        // A package that fails its own digests is as good as missing, and what is installed stays.
        write(&f.root, "packages/core/Core/APMI/API.ini", "tampered");
        assert_eq!(install().unwrap_err().to_string(), t!("backend.apmi.packageMissing"));
        assert_eq!(read("Core/APMI/API.ini"), "api");
    }

    #[test]
    fn the_game_gets_its_two_words_first_and_none_that_picks_another_renderer() {
        let words = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let given = words("-dx12 -DX11 -force-d3d12 -force-vulkan -start=other -popupwindow -screen-width 1920 dx11");
        let expected = words("-dx11 -start=azurpromilia_launcher -popupwindow -screen-width 1920 dx11");
        assert_eq!(game_arguments(&given), expected);
        let f = fixture("AzurPromilia/AzurPromilia_Game/AzurPromilia.exe");
        f.service.prepare_launch().unwrap();
        assert_eq!(f.service.launch(&["-x y".into()]).unwrap().pid, Some(42));
        let started = f.started.lock().unwrap();
        assert!(started[0].join("|").ends_with("--arg|-dx11|--arg|-start=azurpromilia_launcher|--arg|-x y"));
    }

    #[test]
    fn nothing_is_written_or_started_while_something_stands_in_the_way() {
        let refused = |f: &Fixture, key: &str| {
            let expected = t!(format!("backend.apmi.{key}"), path = f.data.join("Mods").display());
            assert_eq!(f.service.prepare_launch().unwrap_err().to_string(), expected);
            assert_eq!(f.service.launch(&[]).unwrap_err().to_string(), expected);
            assert!(f.started.lock().unwrap().is_empty() && !f.data.exists());
        };
        let f = fixture("AzurPromilia/AzurPromilia_Game/AzurPromilia.exe");
        let launcher = write(&f.root, "AzurPromilia/1.0.1.1/launcher.exe", "");
        *f.running.lock().unwrap() = program("AzurPromilia.exe", None);
        refused(&f, "gameRunning");
        *f.running.lock().unwrap() = program("launcher.exe", Some(Path::new(&launcher.to_string_lossy().to_uppercase())));
        refused(&f, "launcherRunning");
        f.running.lock().unwrap().clear();
        f.configured.lock().unwrap().mods = Some(f.root.join(r"elsewhere\Mods"));
        refused(&f, "modsElsewhere");
        f.configured.lock().unwrap().game = None;
        refused(&f, "gameRequired");
        refused(&fixture("WeGameApps/rail_apps/AzurPromilia(1)/AzurPromilia.exe"), "wegameOnly");
        // Every other launcher.exe is somebody else's.
        let free = fixture("AzurPromilia/AzurPromilia_Game/AzurPromilia.exe");
        *free.running.lock().unwrap() = program("launcher.exe", Some(Path::new(r"C:\Other\launcher.exe")));
        free.service.prepare_launch().unwrap();
        assert!(free.service.launch(&[]).is_ok());
    }
}
