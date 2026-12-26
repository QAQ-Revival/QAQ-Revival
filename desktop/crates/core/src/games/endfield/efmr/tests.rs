use std::{
    collections::BTreeMap,
    sync::{Arc, atomic::AtomicUsize},
};

use super::*;
use crate::{
    games::endfield::native_settings::{Place, Visibility},
    install::component_updates::InstalledPackage,
};

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// A program with the fixed part of a version resource, both versions alike.
pub(in crate::games::endfield) fn program_with_version(contents: &[u8], version: [u16; 4]) -> Vec<u8> {
    let mut bytes = [contents, &[0xbd, 0x04, 0xef, 0xfe, 0, 0, 1, 0]].concat();
    for part in [version[1], version[0], version[3], version[2]].repeat(2) {
        bytes.extend(part.to_le_bytes());
    }
    bytes
}

/// A package on disk, and the release that can take its place.
pub(in crate::games::endfield) struct FakePackage {
    pub folder: PathBuf,
    pub repository: &'static str,
    pub released: Option<&'static str>,
    pub downloads: AtomicUsize,
}

impl FakePackage {
    pub fn write(folder: &Path, repository: &str, commit: &str, version: &str, files: &[(&str, Vec<u8>)]) {
        let _ = fs::remove_dir_all(folder);
        let mut digests = BTreeMap::new();
        for (name, contents) in files {
            let file = folder.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, contents).unwrap();
            digests.insert(*name, mi_forks::sha256(contents));
        }
        let source = format!("https://github.com/QAQ-Revival/{repository}");
        let manifest = json!({ "source": source, "sourceCommit": commit, "version": version, "files": digests });
        fs::write(folder.join("component.json"), manifest.to_string()).unwrap();
    }

    /// Where [`ComponentPackage::update`] finds the release.
    pub fn release_folder(&self) -> PathBuf {
        self.folder.with_extension("released")
    }
}

impl ComponentPackage for FakePackage {
    fn active(&self) -> Result<Bundle> {
        let released = self.downloads.load(Ordering::SeqCst) > 0;
        mi_forks::load_bundle_at(&if released { self.release_folder() } else { self.folder.clone() }, self.repository)
    }
    fn check(&self, _force: bool) {}
    fn state(&self, current: Option<&str>) -> PackageUpdates {
        let latest = self.released.map(str::to_owned);
        PackageUpdates { update_available: latest.is_some() && latest.as_deref() != current, latest, ..Default::default() }
    }
    fn update(&self, _current: Option<&str>) -> Result<InstalledPackage> {
        self.downloads.fetch_add(1, Ordering::SeqCst);
        Ok(InstalledPackage { version: self.released.unwrap().into(), source_commit: "d".repeat(40) })
    }
}

type Answer = Box<dyn Fn(&str) -> Result<Option<Value>> + Send + Sync>;

struct State {
    root: PathBuf,
    game: PathBuf,
    running: AtomicBool,
    legacy: AtomicBool,
    present: Mutex<PresentMethod>,
    started: Mutex<Vec<Vec<String>>>,
    answer: Mutex<Answer>,
}

struct Host(Arc<State>);

impl EfmrHost for Host {
    fn game_path(&self) -> Option<PathBuf> {
        Some(self.0.game.clone())
    }
    fn graphics(&self) -> PresentMethod {
        self.0.present.lock().unwrap().clone()
    }
    fn assert_stopped(&self) -> Result<()> {
        ensure!(!self.0.running.load(Ordering::SeqCst), "game running");
        Ok(())
    }
    fn start_loader(&self, program: &Path, folder: &Path, arguments: &[String]) -> Result<()> {
        assert_eq!((program, folder), (self.0.root.join(LOADER).as_path(), self.0.root.as_path()));
        self.0.started.lock().unwrap().push(arguments.to_vec());
        let request = arguments.iter().skip_while(|word| *word != "--request").nth(1).unwrap();
        if let Some(status) = (self.0.answer.lock().unwrap())(request)? {
            fs::write(self.0.root.join(STATUS), status.to_string()).unwrap();
        }
        Ok(())
    }
    fn has_legacy_runtime(&self) -> bool {
        self.0.legacy.load(Ordering::SeqCst)
    }
    fn is_current(&self) -> bool {
        true
    }
    fn is_enabled(&self) -> bool {
        true
    }
    fn changed(&self) {}
}

struct Fixture {
    folder: tempfile::TempDir,
    state: Arc<State>,
    package: &'static FakePackage,
    service: EfmrService,
}

fn runtime(revision: u16) -> Vec<u8> {
    program_with_version(b"efmr", [1, 1, 0, revision])
}

fn contents(revision: u16, configuration: &str) -> Vec<(&'static str, Vec<u8>)> {
    vec![
        (RUNTIME, runtime(revision)),
        (LOADER, wide("loader --with")),
        (ROOT_CONFIG, configuration.into()),
        ("Core/EFMI/main.ini", b"core".to_vec()),
    ]
}

impl Fixture {
    fn new(released: Option<&'static str>) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let base = paths::resolve(folder.path());
        let game = base.join("game/Endfield.exe");
        fs::create_dir_all(game.parent().unwrap()).unwrap();
        fs::write(&game, "never executed").unwrap();
        let downloads = AtomicUsize::new(0);
        let package: &FakePackage =
            Box::leak(Box::new(FakePackage { folder: base.join("package"), repository: "EFMR", released, downloads }));
        let root = base.join("data/EFMR");
        let state = Arc::new(State {
            root: root.clone(),
            game,
            running: AtomicBool::new(false),
            legacy: AtomicBool::new(false),
            present: Mutex::new(PresentMethod { vendor: Vendor::Nvidia, ..Default::default() }),
            started: Mutex::default(),
            answer: Mutex::new(Box::new(|request| Ok(Some(json!({ "request": request, "state": "loaded", "pid": 42, "error": 0 }))))),
        });
        let service = EfmrService { launch_timeout: Duration::from_millis(150), ..EfmrService::new(root, package, Host(state.clone())) };
        let fixture = Self { folder, state, package, service };
        fixture.pack(5, "[Include]\n", "c");
        fixture
    }

    fn pack(&self, revision: u16, configuration: &str, commit: &str) {
        let version = format!("1.1.0.{revision}");
        FakePackage::write(&self.package.folder, "EFMR", &commit.repeat(40), &version, &contents(revision, configuration));
    }

    fn running(&self, running: bool) {
        self.state.running.store(running, Ordering::SeqCst);
    }

    fn text(&self, name: &str) -> String {
        fs::read_to_string(self.service.at(name)).unwrap()
    }
}

fn failed(status: &EfmrStatus) -> Vec<&str> {
    status.checks.iter().filter(|check| !check.ok).map(|check| check.id.as_str()).collect()
}

#[test]
fn a_new_installation_has_the_manager_settings_before_the_first_launch() {
    use crate::games::endfield::{
        efmr_shortcuts::Shortcut,
        efmr_weather::{self, Snow, Water},
        native_camera::CameraAction,
    };

    let efmr = Fixture::new(None);
    efmr.pack(288, "[Include]\n", "c");
    efmr.service.prepare_launch().unwrap();
    let status = efmr.service.status();
    assert!(status.enabled && status.ready);
    let options = status.options.unwrap();
    for field in [
        OptionField::Menu, OptionField::Proportions, OptionField::Lod0, OptionField::NoFade, OptionField::Glow,
        OptionField::Rain, OptionField::Translucency, OptionField::RadialBlur, OptionField::Outline,
    ] {
        assert!(options.is_on(field), "{field}");
    }
    assert_eq!(options.get(OptionField::TextureMaxSize), Some("off"));
    assert_eq!(options.get(OptionField::OutlineColor), Some("FFFFFF"));
    assert_eq!(options.get(OptionField::OutlineWidth), Some("0.02"));
    assert_eq!(options.shortcut(Shortcut::OutlineKey), Some("subtract"));
    assert_eq!(options.shortcut(Shortcut::HudKey), Some("add"));
    assert_eq!(efmr_weather::water(&options), (Water::Running, 1.));
    assert_eq!(options.get(OptionField::SquadWetGlobal), Some("1"));
    assert_eq!(efmr_weather::snow(&options), (Snow::Game, 1.));
    let uid = status.uid.unwrap();
    let names = status.names.unwrap();
    assert_eq!([uid.watermark, uid.menu, uid.card, names.menu, names.card], [Visibility::Hide; 5]);

    let camera = status.camera.unwrap();
    assert!(camera.is_on(CameraField::Enabled) && camera.is_on(CameraField::PadToggle));
    assert_eq!(camera.word(CameraField::Action(CameraAction::Toggle)), Some("f7"));
    assert_eq!(camera.word(CameraField::Action(CameraAction::Hold)), Some("f6"));
    assert_eq!(camera.number(CameraField::MoveSpeed), Some(10.));
    assert_eq!(camera.number(CameraField::MouseTurn), Some(0.1));
    for field in [CameraField::Follow, CameraField::Fov, CameraField::Dof, CameraField::Path] {
        assert_eq!(camera.word(field), Some("off"));
    }
}

#[test]
fn installation_preserves_existing_settings_and_leaves_room_for_migration() {
    let efmr = Fixture::new(None);
    let service = &efmr.service;
    fs::create_dir_all(&service.root).unwrap();
    let custom = "[native]\n; user setting\nmenu=off\n";
    fs::write(service.at("efmr-options.ini"), custom).unwrap();
    service.install().unwrap();
    assert_eq!(efmr.text("efmr-options.ini"), custom);
    fs::remove_file(service.at("efmr-camera.ini")).unwrap();
    efmr.pack(288, "[Include]\n", "d");
    service.prepare_launch().unwrap();
    assert_eq!(efmr.text("efmr-options.ini"), custom);
    assert!(!service.at("efmr-camera.ini").exists());

    let migrating = Fixture::new(None);
    migrating.state.legacy.store(true, Ordering::SeqCst);
    migrating.service.prepare_launch().unwrap();
    for file in ["efmr-options.ini", "efmr-camera.ini", "efmr-uid.ini", "efmr-names.ini"] {
        assert!(!migrating.service.at(file).exists());
    }
}

#[test]
fn the_folder_follows_the_package_and_keeps_its_root_configuration() {
    let efmr = Fixture::new(None);
    let status = efmr.service.status();
    assert_eq!((status.installed, status.ready, status.uid.is_none(), failed(&status)), (false, false, true, vec!["files"]));
    assert_eq!(status.package, Some(ForkBuild { version: Some("1.1.0.5".into()), build: "c".repeat(12) }));
    efmr.running(true);
    assert_eq!(efmr.service.install().unwrap_err().to_string(), "game running");
    assert!(!efmr.service.at(RUNTIME).exists());
    efmr.running(false);
    let status = efmr.service.install().unwrap();
    assert_eq!((status.ready, status.outdated, status.version.as_deref()), (true, false, Some("1.1.0.5")));
    assert_eq!(status.build, Some("c".repeat(12)));
    assert!(status.options.unwrap().is_on(OptionField::Glow) && efmr.service.at("Mods").is_dir());

    let included = "[Include]\ninclude = qaqm\\qaqm_includer.ini\n";
    fs::write(efmr.service.at(ROOT_CONFIG), included).unwrap();
    efmr.pack(6, "[Include]\n; new default\n", "d");
    let status = efmr.service.status();
    assert_eq!((status.outdated, status.build.as_deref(), failed(&status)), (true, None, vec!["files"]));
    efmr.service.prepare_launch().unwrap();
    assert_eq!(efmr.text(ROOT_CONFIG), included);
    assert_eq!(efmr.service.status().version.as_deref(), Some("1.1.0.6"));

    // Nothing to bring up to date: the game may even be running.
    efmr.running(true);
    efmr.service.prepare_launch().unwrap();
    fs::remove_file(efmr.service.at(ROOT_CONFIG)).unwrap();
    fs::write(efmr.service.at(LOADER), "changed").unwrap();
    assert!(efmr.service.prepare_launch().is_err());
    efmr.running(false);
    efmr.service.prepare_launch().unwrap();
    assert_eq!(efmr.text(ROOT_CONFIG), "[Include]\n; new default\n");
    for (vendor, ok) in [(Vendor::Other, false), (Vendor::Unknown, false), (Vendor::Nvidia, true)] {
        efmr.state.present.lock().unwrap().vendor = vendor;
        assert_eq!(efmr.service.status().ready, ok);
    }
    assert!(efmr.folder.path().exists());
}

#[test]
fn an_update_downloads_only_with_the_game_closed_and_replaces_what_is_installed() {
    let efmr = Fixture::new(Some("1.1.0.7"));
    let release = efmr.package.release_folder();
    FakePackage::write(&release, "EFMR", &"d".repeat(40), "1.1.0.7", &contents(7, "[Include]\n"));
    efmr.service.install().unwrap();
    efmr.running(true);
    assert!(efmr.service.update().is_err());
    assert_eq!(efmr.package.downloads.load(Ordering::SeqCst), 0);
    efmr.running(false);
    let update = efmr.service.update().unwrap();
    assert_eq!((update.updated.as_deref(), update.applied, update.status.version.as_deref()), (Some("1.1.0.7"), true, Some("1.1.0.7")));
    assert!(efmr.service.update().is_err(), "nothing newer");
}

#[test]
fn a_launch_passes_everything_to_the_loader_and_waits_for_its_report() {
    let efmr = Fixture::new(None);
    efmr.service.install().unwrap();
    let mut launch = EfmrLaunch {
        game_path: efmr.state.game.clone(),
        launch_parent: Some(PathBuf::from(r"C:\launcher\Games.exe")),
        arguments: ["-force-D3D11", "-popupwindow", "a b"].map(str::to_owned).to_vec(),
        libraries: vec![PathBuf::from(r"C:\tools\x.dll")],
    };
    assert_eq!(efmr.service.launch(&launch).unwrap(), EfmrLaunched { pid: Some(42), skipped: None });
    let started = efmr.state.started.lock().unwrap().remove(0);
    let (game, runtime) = (efmr.state.game.to_string_lossy(), efmr.service.at(RUNTIME));
    let expected = [
        "--game", &game, "--dll", &runtime.to_string_lossy(), "--request", &started[5], "--launch", r"C:\launcher\Games.exe",
        "--with", r"C:\tools\x.dll", "--arg", "-popupwindow", "--arg", "a b",
    ];
    assert_eq!(started, expected);
    // A loader from before companions gets none.
    fs::write(efmr.service.at(LOADER), "older loader").unwrap();
    launch.launch_parent = None;
    assert_eq!(efmr.service.launch(&launch).unwrap().skipped.as_deref(), Some("EFMRLoader"));
    let started = efmr.state.started.lock().unwrap().remove(0);
    assert!(!started.iter().any(|word| word == "--with" || word == "--launch"));

    let answers: [(Answer, &str); 5] = [
        (Box::new(|request| Ok(Some(json!({ "request": request, "state": "error", "pid": 0, "error": 740 })))), "管理员"),
        (Box::new(|request| Ok(Some(json!({ "request": request, "state": "error", "pid": 0, "error": 87 })))), "87"),
        (Box::new(|_| Ok(Some(json!({ "request": "other", "state": "loaded", "pid": 1, "error": 0 })))), "timeout"),
        (Box::new(|_| Ok(None)), "timeout"),
        (Box::new(|_| bail!("cancelled")), "cancelled"),
    ];
    for (answer, expected) in answers {
        *efmr.state.answer.lock().unwrap() = answer;
        let error = efmr.service.launch(&launch).unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
    }
    launch.game_path = efmr.state.game.with_file_name("missing.exe");
    assert!(efmr.service.launch(&launch).is_err());
}

#[test]
fn settings_can_be_saved_while_the_game_runs_but_need_an_installation() {
    let efmr = Fixture::new(None);
    let hide = ProfileChange::Uid(Place::Card, Visibility::Hide);
    assert!(efmr.service.set_profile(hide).is_err() && efmr.service.hotkeys().is_err() && efmr.service.runtime().is_none());
    efmr.service.install().unwrap();
    efmr.running(true);
    assert_eq!(efmr.service.set_profile(hide).unwrap().uid.card, Visibility::Hide);
    let options = efmr.service.set_options(&[(OptionField::Rain, "off".into())]).unwrap();
    assert!(!options.is_on(OptionField::Rain) && options.is_on(OptionField::Glow));
    let camera = efmr.service.set_camera(&[(CameraField::Enabled, true.into())]).unwrap();
    assert!(camera.exists && camera.is_on(CameraField::Enabled));
    fs::write(efmr.service.at("efmr.log"), "EFMR ready 1.1.0.5 cccccccccccc\nscripts=1 nativeEntries=1 fallbackPacks=0\n").unwrap();
    let runtime = efmr.service.runtime().unwrap();
    assert_eq!((runtime.comparison, runtime.scripts.unwrap().native_entries), (super::super::native_runtime::Comparison::Match, 1));
}
