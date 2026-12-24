use std::sync::{Arc, Mutex, atomic::AtomicUsize};

use super::*;
use crate::{
    games::endfield::{
        eff_packages::tests::archive,
        efmr::tests::{FakePackage, program_with_version},
    },
    install::mi_forks::sha256,
};

const PROXY: &[u8] = br"proxy plugin\applepie_manager_config.txt";
const ORIGINAL: &[u8] = b"the compiler shipped with the game";

struct State {
    game: PathBuf,
    running: AtomicBool,
    launches: Mutex<Vec<EffLaunch>>,
    trashed: Mutex<Vec<PathBuf>>,
}

struct Host(Arc<State>);

impl EffHost for Host {
    fn game_path(&self) -> Option<PathBuf> {
        Some(self.0.game.join("Endfield.exe"))
    }
    fn is_vulkan(&self) -> bool {
        false
    }
    fn assert_stopped(&self) -> Result<()> {
        ensure!(!self.0.running.load(Ordering::SeqCst), "game running");
        Ok(())
    }
    fn start_loader(&self, launch: &EffLaunch) -> Result<()> {
        self.0.launches.lock().unwrap().push(launch.clone());
        Ok(())
    }
    fn trash(&self, folder: &Path) -> Result<()> {
        self.0.trashed.lock().unwrap().push(folder.to_owned());
        Ok(fs::remove_dir_all(folder)?)
    }
    fn item_folder(&self, library: &Path, name: &str) -> Result<PathBuf> {
        Ok(library.join(name))
    }
    fn changed(&self) {}
}

struct Fixture {
    folder: tempfile::TempDir,
    state: Arc<State>,
    package: &'static FakePackage,
    /// Leaked, because the loader trait is implemented for the program's one service.
    service: &'static EffService,
}

fn build(revision: u16) -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("d3dcompiler_47.dll", PROXY.to_vec()),
        ("vulkan-1.dll", PROXY.to_vec()),
        ("plugin/eff.dll", program_with_version(b"eff EFF_ExternalData_v1 ", [2, 0, 12, revision])),
        ("plugin/package-protocol.json", b"{}".to_vec()),
        ("plugin/LICENSE", b"AGPL".to_vec()),
        ("plugin/eff.ini", b"[Hotkeys]\nreload=F10\n".to_vec()),
        (LOADER, b"loader".to_vec()),
    ]
}

impl Fixture {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let base = paths::resolve(folder.path());
        let game = base.join("game");
        let downloads = AtomicUsize::new(0);
        let package: &FakePackage = Box::leak(Box::new(FakePackage {
            folder: base.join("package"),
            repository: "EFF",
            released: Some("2.0.12.7"),
            downloads,
        }));
        FakePackage::write(&package.folder, "EFF", &"c".repeat(40), "2.0.12.6", &build(6));
        FakePackage::write(&package.release_folder(), "EFF", &"d".repeat(40), "2.0.12.7", &build(7));
        let state = Arc::new(State { game, running: AtomicBool::new(false), launches: Mutex::default(), trashed: Mutex::default() });
        let folders = EffFolders {
            root: base.join("data/EFF"),
            state_file: base.join("state/state.json"),
            backups: base.join("state/backup"),
            legacy_state_file: base.join("legacy/state.json"),
            legacy_backups: base.join("legacy/backup"),
        };
        // An upstream release that has to run from the game's folder.
        let official = archive(&[
            ("d3dcompiler_47.dll", PROXY),
            ("vulkan-1.dll", PROXY),
            ("plugin/eff.dll", b"upstream"),
            ("plugin/package-protocol.json", b"{}"),
        ]);
        let packages = EffPackages::new(base.join("packages"), Box::new(|_, _, _| bail!("offline")));
        let info = ReleaseInfo { version: "2.0.13".into(), sha256: sha256(&official) };
        fs::create_dir_all(base.join("packages/2.0.13")).unwrap();
        fs::write(base.join("packages/2.0.13/EFF_v2.0.13_dll.zip"), official).unwrap();
        packages.commit(&info).unwrap();
        let service: &EffService = Box::leak(Box::new(EffService::new(folders, packages, package, Host(state.clone()))));
        let fixture = Self { folder, state, package, service };
        fixture.write("game/Endfield.exe", b"never executed");
        fixture.write("game/d3dcompiler_47.dll", ORIGINAL);
        fixture
    }

    fn path(&self, file: &str) -> PathBuf {
        paths::resolve(self.folder.path()).join(file)
    }
    fn write(&self, file: &str, contents: impl AsRef<[u8]>) -> PathBuf {
        let file = self.path(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, contents).unwrap();
        file
    }
    fn text(&self, file: &str) -> Option<String> {
        fs::read_to_string(self.path(file)).ok()
    }
    fn running(&self, running: bool) {
        self.state.running.store(running, Ordering::SeqCst);
    }
    fn game_files(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(&self.state.game).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }
    fn item(&self, character: &str, name: &str) -> Option<LoaderMod> {
        self.service.resolve_character_mod(character, name, " (EFF)").unwrap()
    }

    /// EFF as it was put into the game's folder before, switched off.
    fn legacy(&self, backup: bool) {
        for (name, contents) in build(1).into_iter().filter(|file| file.0 != LOADER) {
            self.write(&format!("game/{name}"), contents);
        }
        self.write("game/plugin/applepie_manager_config.txt", "[plugins]\neff.dll=0\nother.dll=1\n");
        self.write("game/plugin/mods/佩丽卡/礼服/mod.ini.disable", "[Mod]\nformat=3\n");
        self.write("game/plugin/mods/佩丽卡/礼服/body.effres", "mesh");
        let key = game_key(&self.state.game);
        let mut games = Map::new();
        games.insert(key.clone(), json!({ "backups": { "d3dcompiler_47.dll": sha256(ORIGINAL) }, "future": 1 }));
        self.write("legacy/state.json", json!({ "games": games }).to_string());
        if backup {
            self.write(&format!("legacy/backup/{key}/d3dcompiler_47.dll"), ORIGINAL);
        }
    }
}

#[test]
fn the_old_switch_leaves_the_configuration_of_other_plugins() {
    let text = "[general]\nlang=zh\n\n[plugins]\nEFF.DLL = 0\nhide_uid.dll=1\n\n";
    assert!(is_switched_off(text) && !is_switched_off("[other]\neff.dll=0\n[plugins]\neff.dll=1\n"));
    assert_eq!(without_switch(text), "[general]\r\nlang=zh\r\n\r\n[plugins]\r\nhide_uid.dll=1\r\n");
    assert_eq!(without_switch("[plugins]\neff.dll=0\n"), "");
}

#[test]
fn mods_are_found_the_way_eff_finds_them() {
    let eff = Fixture::new();
    eff.write("mods/Laevatain/mod.ini", "\u{feff}[Mod]\r\nformat=3\r\nid=Lae\r\nkey_switch_enabled=0\r\n\r\n[KeyStyle]\r\nkey=F7 ; cycle\r\n[KeyOther]\r\nkey=F7\r\n");
    eff.write("mods/Laevatain/Hair/mod.ini.effmm-disabled", "[Mod]\nformat=3\n");
    eff.write("mods/Old/mod.ini.disable", "[Mod]\nformat=2\n");
    eff.write("mods/.hidden/mod.ini", "[Mod]\nformat=3\n");
    eff.write("mods/NotAMod/readme.txt", "nothing");
    let found = find_mods(&eff.path("mods"));
    let shown: Vec<_> = found.iter().map(|found| (found.id.as_str(), found.enabled, found.info.format.as_deref())).collect();
    assert_eq!(shown, [("Laevatain", true, Some("3")), ("Laevatain/Hair", false, Some("3")), ("Old", false, Some("2"))]);
    assert_eq!(found[0].info, EffMod { id: Some("Lae".into()), format: Some("3".into()), keys: vec!["F7".into()], key_switch: false });
    assert_eq!(runtime_version(&program_with_version(b"MZ", [2, 0, 12, 6])).as_deref(), Some("2.0.12.6"));
    assert_eq!(runtime_version(&program_with_version(b"MZ", [2, 0, 12, 0])).as_deref(), Some("2.0.12"));
}

#[test]
fn installing_launching_and_removing_leave_the_game_alone() {
    let eff = Fixture::new();
    let before = eff.game_files();
    assert!(!eff.service.prepare_launch(None).unwrap());
    eff.running(true);
    assert!(eff.service.set_installed(true).is_err());
    eff.running(false);
    let status = eff.service.set_installed(true).unwrap();
    assert_eq!((status.ready, status.channel, status.version.as_deref()), (true, Some(RuntimeChannel::Fork), Some("2.0.12.6")));
    let start = StartGame { launch_parent: PathBuf::from(r"C:\Games.exe") };
    assert_eq!([eff.service.prepare_launch(None).unwrap(), eff.service.prepare_launch(Some(&start)).unwrap()], [false, true]);
    let launches = eff.state.launches.lock().unwrap().clone();
    assert_eq!((launches[0].launch_parent.as_ref(), launches[1].launch_parent.as_ref()), (None, Some(&start.launch_parent)));
    assert_eq!(eff.text("data/EFF/.launch-request").as_ref(), Some(&launches[1].request));
    assert!(!eff.service.switch(false).unwrap().enabled && !eff.service.is_enabled());
    assert!(!eff.path("data/EFF/.launch-request").exists() && eff.path("data/EFF/disabled").exists());
    eff.service.prepare_launch(None).unwrap();
    assert_eq!(eff.state.launches.lock().unwrap().len(), 2);
    assert!(eff.service.set_menu_only(true).unwrap().menu_only);
    assert_eq!(eff.text("data/EFF/eff.ini").unwrap(), "[Hotkeys]\nreload=F10\nmenu_only=true\n");
    let status = eff.service.set_installed(false).unwrap();
    assert!(!status.installed && eff.path("data/EFF/eff.ini").exists() && !eff.path("data/EFF/EFFLoader.exe").exists());
    assert_eq!((eff.game_files(), eff.text("game/d3dcompiler_47.dll").unwrap().as_bytes()), (before, ORIGINAL));
}

#[test]
fn an_older_installation_moves_out_of_the_game() {
    let eff = Fixture::new();
    eff.legacy(true);
    assert!(eff.service.status().unwrap().migration_pending);
    eff.running(true);
    assert!(eff.service.sync().is_err());
    assert!(eff.path("game/plugin/mods/佩丽卡/礼服/mod.ini.disable").exists());
    eff.running(false);
    assert!(eff.service.sync().unwrap());
    let status = eff.service.status().unwrap();
    assert_eq!((status.installed, status.enabled, status.migration_pending), (true, false, false));
    assert_eq!(eff.game_files(), ["Endfield.exe", "d3dcompiler_47.dll", "plugin"]);
    assert_eq!(eff.text("game/plugin/applepie_manager_config.txt").as_deref(), Some("[plugins]\r\nother.dll=1\r\n"));
    assert_eq!(eff.text("game/d3dcompiler_47.dll").unwrap().as_bytes(), ORIGINAL);
    assert_eq!(eff.text("data/EFF/Mods/佩丽卡/礼服/body.effres").as_deref(), Some("mesh"));
    assert!(!eff.service.character_mods("佩丽卡").unwrap()[0].enabled);
    let state: Value = serde_json::from_str(&eff.text("state/state.json").unwrap()).unwrap();
    let saved = &state["games"][game_key(&eff.state.game)];
    assert_eq!((&saved["future"], &saved["installed"]["channel"]), (&json!(1), &json!("fork")));
    assert!(!eff.service.sync().unwrap());
}

#[test]
fn a_migration_that_would_lose_something_changes_nothing() {
    for (backup, extra, contents, expected) in [
        (false, "game/readme.txt", "x", "备份"),
        (true, "data/EFF/Mods/佩丽卡/礼服/body.effres", "newer mesh", "conflicts"),
        (true, "game/plugin/other.dll", "another plugin", "other.dll"),
    ] {
        let eff = Fixture::new();
        eff.legacy(backup);
        eff.write(extra, contents);
        let error = eff.service.sync().unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
        assert!(eff.path("game/plugin/mods/佩丽卡/礼服/mod.ini.disable").exists() && !eff.path("data/EFF/eff.dll").exists());
        assert_eq!(eff.text("game/d3dcompiler_47.dll").unwrap().as_bytes(), PROXY);
        assert_eq!(eff.text(extra).as_deref(), Some(contents));
    }
}

#[test]
fn builds_are_told_apart_and_the_forks_release_replaces_its_own() {
    let eff = Fixture::new();
    eff.service.set_installed(true).unwrap();
    let error = eff.service.set_channel(RuntimeChannel::Official).unwrap_err().to_string();
    assert!(error.contains("外部数据目录"), "{error}");
    eff.write("data/EFF/eff.dll", "an unknown build");
    let status = eff.service.status().unwrap();
    assert_eq!((status.channel, status.ready), (Some(RuntimeChannel::Other), false));
    eff.write("data/EFF/eff.ini", "player settings");
    eff.service.set_channel(RuntimeChannel::Fork).unwrap();
    eff.running(true);
    assert!(eff.service.update_fork().is_err());
    assert_eq!(eff.package.downloads.load(Ordering::SeqCst), 0);
    eff.running(false);
    let update = eff.service.update_fork().unwrap();
    assert_eq!((update.updated.as_str(), update.applied, update.status.version.as_deref()), ("2.0.12.7", true, Some("2.0.12.7")));
    assert_eq!(eff.text("data/EFF/eff.ini").as_deref(), Some("player settings"));

    let eff = Fixture::new();
    eff.running(true);
    let update = eff.service.update_fork().unwrap();
    assert_eq!((update.applied, update.status.installed, update.status.fork.unwrap().version.as_deref()), (false, false, Some("2.0.12.7")));
}

#[test]
fn a_character_has_its_own_folder_of_mods() {
    let eff = Fixture::new();
    eff.write("data/EFF/Mods/佩丽卡/泳装/mod.ini", "[Mod]\nformat=3\nid=Swim\n[KeyStyle]\nkey=F7\n");
    assert!(eff.service.character_mods("佩丽卡").unwrap().is_empty(), "EFF is not installed");
    eff.service.set_installed(true).unwrap();
    eff.write("data/EFF/Mods/佩丽卡/礼服/mod.ini.disable", "[Mod]\nformat=3\n");
    eff.write("data/EFF/Mods/佩丽卡/说明/readme.txt", "not a Mod");
    eff.write("data/EFF/Mods/佩丽卡/.staging/mod.ini", "[Mod]\nformat=3\n");
    eff.write("data/EFF/Mods/Loose/mod.ini", "[Mod]\nformat=3\n");
    let mut shown: Vec<_> = eff.service.character_mods("佩丽卡").unwrap().into_iter().map(|item| (item.folder, item.enabled)).collect();
    shown.sort();
    assert_eq!(shown, [("泳装".into(), true), ("礼服".into(), false)]);
    assert!(eff.service.character_mods("没有的角色").unwrap().is_empty() && eff.service.character_mods("../plugin").is_err());
    assert_eq!(eff.service.status().unwrap().unassigned_mods, ["Loose"]);
    assert_eq!(eff.item("佩丽卡", "泳装 (EFF)").unwrap().folder, "泳装");
    assert!(eff.item("佩丽卡", "..").is_none() && eff.item("佩丽卡", "说明").is_none());

    let swim = eff.item("佩丽卡", "泳装").unwrap();
    eff.service.set_character_mod_enabled(&swim, false).unwrap();
    assert!(eff.path("data/EFF/Mods/佩丽卡/泳装/DISABLED_mod.ini").exists() && !eff.item("佩丽卡", "泳装").unwrap().enabled);
    eff.service.set_character_mod_enabled(&swim, true).unwrap();
    eff.service.set_character_mod_enabled(&eff.item("佩丽卡", "礼服").unwrap(), true).unwrap();
    assert!(eff.path("data/EFF/Mods/佩丽卡/礼服/mod.ini").exists());
    let outside = LoaderMod { path: eff.path("game"), ..Default::default() };
    assert!(eff.service.remove_character_mod(&outside).is_err());
    eff.service.remove_character_mod(&swim).unwrap();
    assert_eq!(*eff.state.trashed.lock().unwrap(), [swim.path]);
}

#[test]
fn an_import_goes_to_eff_when_it_is_one_of_its_mods() {
    let eff = Fixture::new();
    let coat = eff.write("import/A/mod.ini", "[Mod]\nformat=3\n").parent().unwrap().to_owned();
    assert!(eff.service.adopt_imported("佩丽卡", &coat, "x").unwrap_err().to_string().contains("EFF"));
    assert!(coat.exists());
    eff.service.set_installed(true).unwrap();
    let other = eff.write("import/B/mod.ini", "[TextureOverrideBody]\nhash = 1\n").parent().unwrap().to_owned();
    assert_eq!(eff.service.adopt_imported("佩丽卡", &other, "B").unwrap(), None);
    eff.write("data/EFF/Mods/佩丽卡/泳装/mod.ini", "[Mod]\nformat=3\n");
    let adopted = eff.service.adopt_imported("佩丽卡", &coat, "泳装").unwrap().unwrap();
    assert_eq!(adopted, AdoptedMod { name: "泳装 (2)".into(), path: eff.path("data/EFF/Mods/佩丽卡/泳装 (2)") });
    assert!(!coat.exists() && adopted.path.join(MOD_FILE).exists());
    // A set of Mods that was switched off as a whole.
    eff.write("import/合集/A/mod.ini", "[Mod]\nformat=3\n");
    let set = eff.path("import/合集");
    let adopted = eff.service.adopt_imported("佩丽卡", &set, "disabled_合集").unwrap().unwrap();
    assert_eq!((adopted.name.as_str(), adopted.path.join("A/DISABLED_mod.ini").exists()), ("合集", true));
    assert_eq!(unique_name(&eff.path("none"), "..a<b>. "), "a_b_");
}

#[test]
fn values_are_recorded_as_text_and_restored_only_with_the_game_closed() {
    let eff = Fixture::new();
    eff.service.set_installed(true).unwrap();
    let base = "data/EFF/Mods/佩丽卡/泳装";
    eff.write(&format!("{base}/mod.ini"), "[Mod]\nformat=3\n");
    eff.write(&format!("{base}/state.ini"), "[Values]\nskirt=1\n");
    eff.write(&format!("{base}/props/伞/state.ini"), "[Values]\nopen=0\n");
    eff.write(&format!("{base}/.staging/state.ini"), "skipped");
    eff.write(&format!("{base}/binary/state.ini"), [0xff, 0xfe, 0]);
    eff.write("data/EFF/Mods/佩丽卡/礼服/mod.ini", "[Mod]\nformat=3\n");
    let item = eff.item("佩丽卡", "泳装").unwrap();
    let mut state = eff.service.read_mod_state(&item);
    assert_eq!(state.keys().map(String::as_str).collect::<Vec<_>>(), ["props/伞/state.ini", "state.ini"]);
    eff.write(&format!("{base}/state.ini"), "changed");
    // Paths that leave the Mod, name another file or a folder that is gone are ignored.
    for hostile in ["../礼服/state.ini", "mod.ini", "gone/state.ini"] {
        state.insert(hostile.into(), "x".into());
    }
    let states = [(item.clone(), state)];
    eff.running(true);
    assert_eq!(eff.service.restore_mod_states(&states).unwrap(), RestoredStates { restored: 0, skipped: 1 });
    assert_eq!(eff.text(&format!("{base}/state.ini")).as_deref(), Some("changed"));
    eff.running(false);
    assert_eq!(eff.service.restore_mod_states(&states).unwrap(), RestoredStates { restored: 1, skipped: 0 });
    assert_eq!(eff.text(&format!("{base}/state.ini")).as_deref(), Some("[Values]\nskirt=1\n"));
    assert_eq!(eff.text(&format!("{base}/mod.ini")).as_deref(), Some("[Mod]\nformat=3\n"));
    assert!(!eff.path("data/EFF/Mods/佩丽卡/礼服/state.ini").exists());
    assert!(fs::read_dir(&item.path).unwrap().all(|entry| !entry.unwrap().file_name().to_string_lossy().contains(".tmp")));
}

#[test]
fn the_loader_is_waited_for() {
    let folder = tempfile::tempdir().unwrap();
    let launch = EffLaunch { root: folder.path().into(), request: "r".into(), ..Default::default() };
    let answer = |status: Value| start_loader(&launch, |_, folder, _| Ok(fs::write(folder.join("loader-status.json"), status.to_string())?));
    answer(json!({ "request": "r", "state": "waiting" })).unwrap();
    assert!(answer(json!({ "request": "r", "state": "error", "error": 5 })).unwrap_err().to_string().contains('5'));
}
