use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
};

use super::*;
use crate::{
    games::endfield::vulkan::tests::{FakePackage, dll, write},
    install::mi_forks::{EFMR_MARK, VULKAN_MARK},
};

struct Fake {
    root: PathBuf,
    package: FakePackage,
    preference: Mutex<Option<String>>,
    running: AtomicBool,
    refuse_preference: AtomicBool,
}

struct Shared(Arc<Fake>);

const ORIGINAL: &str = "GpuPreference=2;SwapEffectUpgradeEnable=1;AutoHDREnable=2097;";

impl Environment for Shared {
    fn importer(&self) -> Option<PathBuf> {
        Some(self.0.root.join("EFMI"))
    }
    fn game(&self) -> Option<PathBuf> {
        Some(self.0.root.join("game/Endfield.exe"))
    }
    fn package(&self) -> &dyn ComponentPackage {
        &self.0.package
    }
    fn preferences(&self, _: &Path) -> Result<Preferences> {
        Ok(Preferences { app: self.0.preference.lock().unwrap().clone(), global: Some("AutoHDREnable=1;".into()) })
    }
    fn set_preference(&self, _: &Path, preference: Option<&str>) -> Result<()> {
        ensure!(!self.0.refuse_preference.load(SeqCst), "registry denied");
        *self.0.preference.lock().unwrap() = preference.map(str::to_owned);
        Ok(())
    }
    fn assert_stopped(&self) -> Result<()> {
        ensure!(!self.0.running.load(SeqCst), "game running");
        Ok(())
    }
}

struct Fixture {
    folder: tempfile::TempDir,
    fake: Arc<Fake>,
    service: Service,
}

impl Fixture {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let root = paths::resolve(folder.path());
        write(&root.join("game/Endfield.exe"), b"game");
        write(&root.join("EFMI/d3d11.dll"), b"DX11");
        let package = |name: &str, version: &str| {
            let files = [
                (DLL, format!("ReShade {name}").into_bytes()),
                (ADDON, format!("RenoDX {name}").into_bytes()),
                ("licenses/ReShade.txt", b"license".to_vec()),
            ];
            FakePackage::write(&root.join(name), "renodx", version, &files, json!({}))
        };
        let package = FakePackage {
            repository: "renodx",
            shipped: package("shipped", "0.1.0.0"),
            released: package("released", "0.1.0.4"),
            downloads: AtomicU32::new(0),
        };
        let fake = Arc::new(Fake {
            root: root.clone(),
            package,
            preference: Mutex::new(Some(ORIGINAL.into())),
            running: AtomicBool::new(false),
            refuse_preference: AtomicBool::new(false),
        });
        let service = Service {
            root: root.join("data/RenoDX/Endfield"),
            efmr: root.join("data/EFMR"),
            environment: Box::new(Shared(fake.clone())),
            busy: Mutex::new(()),
        };
        Self { folder, fake, service }
    }
    fn at(&self, path: &str) -> PathBuf {
        self.folder.path().join(path)
    }
    fn text(&self, path: &str) -> String {
        fs::read_to_string(self.at(path)).unwrap()
    }
    fn preference(&self) -> String {
        self.fake.preference.lock().unwrap().clone().unwrap_or_default()
    }
    fn install_efmr(&self, revision: u32) {
        let mut bytes = dll("efmr", &[EFMR_MARK]);
        for word in [0xfeef04bd_u32, 0x10000, 0x10001, revision, 0, 0] {
            bytes.extend(word.to_le_bytes());
        }
        write(&self.at("data/EFMR/efmr.dll"), &bytes);
        write(&self.at("data/EFMR/EFMRLoader.exe"), b"loader");
    }
}

const HDR_INI: &str = "data/EFMR/efmr-hdr.ini";

#[test]
fn opening_the_page_reads_only_and_tells_an_inherited_auto_hdr() {
    let f = Fixture::new();
    *f.fake.preference.lock().unwrap() = None;
    let status = f.service.status().unwrap();
    assert_eq!((status.mode, status.can_use_native, status.local.is_some()), (HdrMode::Auto, true, false));
    assert!(!f.service.root.exists());
    assert_eq!(*f.fake.preference.lock().unwrap(), None);
}

#[test]
fn renodx_and_auto_hdr_exclude_each_other_and_keep_the_users_tuning() {
    let f = Fixture::new();
    let status = f.service.set_mode(HdrMode::Native).unwrap();
    assert_eq!((status.mode, status.auto, status.conflict, status.local.is_some()), (HdrMode::Native, false, false, true));
    assert_eq!(f.preference(), "GpuPreference=2;SwapEffectUpgradeEnable=1;AutoHDREnable=2096;");
    assert_eq!(fs::read_dir(f.at("game")).unwrap().count(), 1, "nothing is put beside the game");
    write(&f.at("data/RenoDX/Endfield/ReShade.ini"), b"[renodx]\nPeakNits=700\n");
    f.service.install().unwrap();
    assert_eq!(f.service.set_mode(HdrMode::Auto).unwrap().mode, HdrMode::Auto);
    assert_eq!(f.text("data/RenoDX/Endfield/ReShade.ini"), "[renodx]\nPeakNits=700\n");
    assert_eq!(f.preference(), ORIGINAL);
    fs::remove_file(f.at("game/Endfield.exe")).unwrap();
    assert!(f.service.set_mode(HdrMode::Native).is_err());
    assert_eq!(f.service.set_mode(HdrMode::Off).unwrap().mode, HdrMode::Off, "also after the game is gone");
}

#[test]
fn a_running_game_vulkan_and_another_reshade_keep_renodx_out() {
    let f = Fixture::new();
    f.fake.running.store(true, SeqCst);
    assert!(f.service.set_mode(HdrMode::Native).is_err());
    f.fake.running.store(false, SeqCst);
    write(&f.at("EFMI/d3d11.dll"), &dll("bridge", &[VULKAN_MARK]));
    assert!(f.service.set_mode(HdrMode::Native).is_err());
    assert!(!f.service.status().unwrap().can_use_native);
    write(&f.at("EFMI/d3d11.dll"), b"DX11");
    write(&f.at("game/d3d12.dll"), b"the user's ReShade");
    assert!(f.service.set_mode(HdrMode::Native).is_err());
    assert_eq!((f.preference().as_str(), f.service.root.exists()), (ORIGINAL, false));
}

#[test]
fn a_place_that_refuses_puts_the_others_back() {
    let f = Fixture::new();
    f.install_efmr(300);
    f.fake.refuse_preference.store(true, SeqCst);
    assert!(f.service.set_mode(HdrMode::Vulkan).is_err());
    assert!(!f.at(HDR_INI).exists());
    f.fake.refuse_preference.store(false, SeqCst);
    // The record cannot be written while a folder has its name.
    fs::create_dir_all(f.at("data/RenoDX/Endfield")).unwrap();
    let state = f.at("data/RenoDX/Endfield/state.json");
    f.service.save_state(HdrMode::Off, Path::new("x"), LauncherRecord::default()).unwrap();
    let mut permissions = fs::metadata(&state).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&state, permissions.clone()).unwrap();
    let result = f.service.set_mode(HdrMode::Vulkan);
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    if fs::set_permissions(&state, permissions).is_ok() && result.is_err() {
        assert!(!f.at(HDR_INI).exists());
        assert_eq!(f.preference(), ORIGINAL);
    }
}

#[test]
fn efmrs_output_belongs_to_efmr_and_keeps_what_was_tuned_by_hand() {
    let f = Fixture::new();
    assert!(f.service.set_mode(HdrMode::Vulkan).is_err());
    f.install_efmr(5);
    let ready = f.service.status().unwrap();
    assert_eq!(ready.vulkan_hdr.version.as_deref(), Some("1.1.0.5"));
    assert!(ready.vulkan_hdr.can_use && ready.can_use_native && !ready.vulkan);
    write(&f.at(HDR_INI), b"; tuned by hand\r\n[hdr]\r\npaper_white = 300\r\n");
    let on = f.service.set_mode(HdrMode::Vulkan).unwrap();
    assert_eq!((on.mode, on.auto, on.conflict), (HdrMode::Vulkan, false, false));
    assert_eq!(f.text(HDR_INI), "; tuned by hand\r\n[hdr]\r\npaper_white = 300\r\nenabled=on\r\n");
    let skipped = [Launcher::Efmr, Launcher::Efmi, Launcher::Other].map(|by| f.service.skipped(by).unwrap().is_some());
    assert_eq!(skipped, [false, true, true]);
    *f.fake.preference.lock().unwrap() = Some("AutoHDREnable=2097;".into());
    assert!(f.service.status().unwrap().conflict);
    f.fake.running.store(true, SeqCst);
    let peak = VulkanHdrChange { highlights: Some(0.5), ..Default::default() };
    assert_eq!(f.service.set_vulkan(&peak).unwrap().highlights, 0.5, "tuning works while the game runs");
    assert!(f.service.set_vulkan(&VulkanHdrChange { enabled: Some(false), ..Default::default() }).is_err());
    f.fake.running.store(false, SeqCst);
    assert_eq!(f.service.set_mode(HdrMode::Off).unwrap().mode, HdrMode::Off);
    assert!(f.text(HDR_INI).contains("enabled=off"));
}

#[test]
fn an_unknown_settings_file_is_never_replaced() {
    let f = Fixture::new();
    f.install_efmr(5);
    write(&f.at(HDR_INI), b"[hdr]\nenabled=on\nbrightness=2\n");
    let status = f.service.status().unwrap();
    assert!(!status.vulkan && !status.vulkan_hdr.can_use && status.vulkan_hdr.settings.unwrap().read_only);
    assert!(f.service.set_mode(HdrMode::Vulkan).is_err());
    assert_eq!(f.preference(), ORIGINAL);
    f.service.set_mode(HdrMode::Off).unwrap();
    assert_eq!(f.text(HDR_INI), "[hdr]\nenabled=on\nbrightness=2\n");
}

#[test]
fn a_launch_is_stopped_when_renodx_could_not_work() {
    let f = Fixture::new();
    f.service.prepare_launch(Launcher::Other).unwrap();
    f.service.set_mode(HdrMode::Native).unwrap();
    f.service.prepare_launch(Launcher::Efmi).unwrap();
    f.service.prepare_launch(Launcher::Efmr).unwrap();
    assert!(f.service.prepare_launch(Launcher::Other).is_err());
    let skipped = [Launcher::Efmr, Launcher::Other, Launcher::Efmi].map(|by| f.service.skipped(by).unwrap().is_some());
    assert_eq!(skipped, [true, true, false]);
    *f.fake.preference.lock().unwrap() = Some("AutoHDREnable=2097;".into());
    assert!(f.service.prepare_launch(Launcher::Efmi).is_err());
    f.service.set_mode(HdrMode::Native).unwrap();
    write(&f.service.root.join(ADDON), b"modified");
    assert!(f.service.prepare_launch(Launcher::Efmi).is_err());
    f.service.install().unwrap();
    f.service.prepare_launch(Launcher::Efmi).unwrap();
}

#[test]
fn a_released_build_replaces_installed_files_and_waits_for_the_game_to_close() {
    let f = Fixture::new();
    f.fake.running.store(true, SeqCst);
    let kept = f.service.update_fork().unwrap();
    assert_eq!((kept.updated.as_str(), kept.applied, f.service.root.exists()), ("0.1.0.4", false, false));

    let f = Fixture::new();
    f.service.set_mode(HdrMode::Native).unwrap();
    write(&f.service.root.join("ReShade.ini"), b"player tuning");
    f.fake.running.store(true, SeqCst);
    assert!(f.service.update_fork().is_err());
    assert_eq!(f.fake.package.downloads.load(SeqCst), 0);
    f.fake.running.store(false, SeqCst);
    let result = f.service.update_fork().unwrap();
    assert_eq!((result.applied, result.status.mode), (true, HdrMode::Native));
    assert_eq!(result.status.local.unwrap().version.as_deref(), Some("0.1.0.4"));
    assert_eq!(f.text("data/RenoDX/Endfield/dxgi.dll"), "ReShade released");
    assert_eq!(f.text("data/RenoDX/Endfield/ReShade.ini"), "player tuning");
}

#[test]
fn the_launchers_library_list_goes_back_to_what_it_was() {
    let launcher = |list: &str| {
        let f = Fixture::new();
        let applied = format!("{}\n{}", f.at(r"data\dxgi.dll").display(), f.at(r"EFMI\d3d11.dll").display());
        let list = list.replace("RESPELLED", &applied.replace('\\', "/").replace('\n', "\r\n")).replace("APPLIED", &applied);
        let importer = json!({ "extra_libraries": list, "extra_libraries_enabled": true, "xxmi_dll_inject_mode": "DIRECT", "launch_count": 42 });
        let file = f.at("XXMI/XXMI Launcher Config.json");
        write(&file, json!({ "Launcher": { "keep": 1 }, "Importers": { "EFMI": { "Importer": importer } } }).to_string().as_bytes());
        let state = json!({ "protocol": 1, "mode": "native", "gamePath": "x", "launcherConfig": file,
            "previous": { "extra_libraries": "custom.dll", "extra_libraries_enabled": false, "xxmi_dll_inject_mode": "HOOK" },
            "applied": { "extra_libraries": applied, "extra_libraries_enabled": true, "xxmi_dll_inject_mode": "DIRECT" } });
        write(&f.service.state_file(), state.to_string().as_bytes());
        // Choosing a mode meanwhile does not lose what there is to put back.
        f.service.set_mode(HdrMode::Native).unwrap();
        f.service.leave_launcher().unwrap();
        let left: Map<String, Value> = json_store::read(&f.service.state_file()).unwrap();
        assert_eq!(left.keys().collect::<Vec<_>>(), ["protocol", "mode", "gamePath"]);
        let config: Value = json_store::read(&file).unwrap();
        config["Importers"]["EFMI"]["Importer"].clone()
    };
    let restored = json!({ "extra_libraries": "custom.dll", "extra_libraries_enabled": false, "xxmi_dll_inject_mode": "HOOK", "launch_count": 42 });
    assert_eq!(launcher("APPLIED"), restored);
    assert_eq!(launcher("RESPELLED"), restored);
    assert_eq!(launcher("APPLIED\nnew-addon.dll")["extra_libraries"], "new-addon.dll");
}
