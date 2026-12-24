//! Imports into the libraries of all loaders of a game, with real folders and configuration.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, OnceLock, PoisonError},
};

use qaqr_core::{
    api::imports::{
        ImportMode, ImportRequest, ImportResult, Installation, Preparation, ReviewItem, batch_add_mods, batch_scan_paths,
        batch_taken_names, expand,
    },
    archives,
    config::{self, Fields},
    games::endfield,
    imports::local::{self, LocalImport},
    mods::store,
};
use serde_json::json;

const EFF_MOD: &str = "[Mod]\nformat=3\nid=Demo\n";
const CHARACTER: &str = "Operator";

/// The folders of this process. They have to be known before anything asks for a path.
fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("import-routes");
        let _ = fs::remove_dir_all(&root);
        // SAFETY: every test comes through here before it starts a thread or reads a variable.
        unsafe {
            std::env::set_var("QAQR_USER_DATA", root.join("profile"));
            std::env::set_var("QAQR_DATA_DIR", root.join("data"));
        }
        fs::create_dir_all(root.join("profile")).unwrap();
        config::initialize().unwrap();
        endfield::service::initialize().unwrap();
        root
    })
}

/// An empty library with the current primary loader. Tests take turns.
struct Fixture(#[expect(dead_code)] MutexGuard<'static, ()>);

impl Fixture {
    fn new(primary_loader: &str) -> Self {
        static TURN: Mutex<()> = Mutex::new(());
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let fixture = Self(turn);
        for folder in ["data/EFMR", "data/EFF", "data/CustomEFMI", "data/CustomGIMI", "source"] {
            let _ = fs::remove_dir_all(root().join(folder));
        }
        fixture.write("data/EFF/eff.dll", "");
        config::update(|config| {
            config.set("activeGameId", "endfield");
            config.unset("hiddenCharactersByGame");
            config.set("games", json!([
                {
                    "id": "endfield", "primaryLoader": primary_loader, "loaderPicked": true, "efmrMigrated": true,
                    "modFolderPath": fixture.mods("efmi"),
                },
                { "id": "genshin-impact", "modFolderPath": root().join("data/CustomGIMI/Mods") },
            ]));
            Ok(())
        })
        .unwrap();
        fixture
    }

    fn mods(&self, loader: &str) -> PathBuf {
        root().join(match loader {
            "efmr" => "data/EFMR/Mods",
            "eff" => "data/EFF/Mods",
            "gimi" => "data/CustomGIMI/Mods",
            _ => "data/CustomEFMI/Mods",
        })
    }

    fn write(&self, name: &str, contents: &str) {
        let file = root().join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }

    fn source(&self, name: &str, contents: &str) {
        self.write(&format!("source/{name}"), contents);
    }

    /// A request for a folder of the source, as one Mod of its own name.
    fn request(&self, name: &str, loader: &str) -> ImportRequest {
        let source = root().join("source").join(name);
        ImportRequest {
            mod_name: source.file_name().unwrap().to_string_lossy().into_owned(),
            source,
            character_name: CHARACTER.into(),
            loader: loader.into(),
            ..Default::default()
        }
    }

    /// One of the Mods a folder of the source was split into.
    fn member(&self, root_name: &str, name: &str, loader: &str) -> ImportRequest {
        let plan_root = Some(root().join("source").join(root_name));
        ImportRequest { plan_root, ..self.request(&format!("{root_name}/{name}"), loader) }
    }

    fn names(&self, loader: &str, folder: &str) -> Vec<String> {
        let entries = fs::read_dir(self.mods(loader).join(folder)).unwrap();
        let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }
}

fn install(requests: Vec<ImportRequest>) -> Vec<ImportResult> {
    batch_add_mods(requests)
}

fn assert_all_succeeded(results: &[ImportResult]) {
    assert!(results.iter().all(|result| result.success), "{results:#?}");
}

#[test]
fn several_mods_and_their_shared_controller_follow_the_chosen_parked_loader() {
    let fixture = Fixture::new("efmr");
    fixture.source("multi/A/a.ini", "");
    fixture.source("multi/B/b.ini", "");
    fixture.source("set/C/c.ini", "[Present]\n$\\Shared\\enabled = 1");
    fixture.source("set/panel.ini", "namespace = Shared\n[Constants]\nglobal $enabled = 0");
    let several = ImportRequest { mode: ImportMode::Multiple, ..fixture.request("multi", "efmi") };
    let results = install(vec![several, fixture.member("set", "C", "efmi")]);
    assert_all_succeeded(&results);
    assert_eq!(results[0].mod_count, 2);
    for file in ["A/a.ini", "B/b.ini", "C/c.ini", "set/panel.ini"] {
        assert!(fixture.mods("efmi").join(CHARACTER).join(file).exists(), "{file}");
    }
    assert!(!fixture.mods("efmr").exists());
}

#[test]
fn a_pack_keeps_disabled_mods_and_loose_files() {
    let fixture = Fixture::new("efmi");
    config::update(|config| {
        config.set("hiddenCharactersByGame", json!({ "endfield": ["Hidden"] }));
        Ok(())
    })
    .unwrap();
    fixture.source("Pack/Mods/Hidden/H/h.ini", "");
    fixture.source("Pack/Mods/Operator/A/a.ini", "");
    fixture.source("Pack/Mods/Operator/DISABLED_B/b.ini", "");
    fixture.source("Pack/Mods/Operator/info.txt", "");
    let results = install(vec![ImportRequest { mode: ImportMode::Integrated, ..fixture.request("Pack", "efmr") }]);
    assert_all_succeeded(&results);
    assert_eq!(fixture.names("efmr", CHARACTER), ["A", "DISABLED_B", "info.txt"]);
    // Mods of a hidden character arrive switched off.
    assert_eq!(fixture.names("efmr", "Hidden"), ["DISABLED_H"]);
    assert!(!fixture.mods("efmi").exists());
    assert_eq!((results[0].mod_count, results[0].character_count), (3, 2));
    // The same pack again finds every name taken and changes nothing.
    let again = install(vec![ImportRequest { mode: ImportMode::Integrated, ..fixture.request("Pack", "efmr") }]);
    assert!(!again[0].success);
    assert_eq!(fixture.names("efmr", CHARACTER), ["A", "DISABLED_B", "info.txt"]);
}

#[test]
fn eff_refuses_a_group_before_the_first_of_it_is_installed() {
    let fixture = Fixture::new("efmr");
    for folder in ["multi", "Pack/Mods/Operator", "split"] {
        fixture.source(&format!("{folder}/A/mod.ini"), EFF_MOD);
        fixture.source(&format!("{folder}/B/script.ini"), "[Present]");
    }
    let results = install(vec![
        ImportRequest { mode: ImportMode::Multiple, ..fixture.request("multi", "eff") },
        ImportRequest { mode: ImportMode::Integrated, ..fixture.request("Pack", "eff") },
        fixture.member("split", "A", "eff"),
        fixture.member("split", "B", "eff"),
    ]);
    for result in &results {
        assert!(!result.success && result.error.as_ref().is_some_and(|error| error.contains("EFF")), "{result:#?}");
    }
    for loader in ["efmr", "efmi", "eff"] {
        assert!(!fixture.mods(loader).join(CHARACTER).exists(), "{loader}");
    }
}

#[test]
fn a_chosen_loader_ignores_names_taken_elsewhere_and_eff_mods_find_their_loader() {
    let fixture = Fixture::new("efmr");
    fixture.write("data/EFMR/Mods/Operator/One/old.ini", "");
    fixture.source("One/test.ini", "");
    fixture.source("Two/mod.ini", EFF_MOD);
    let results = install(vec![fixture.request("One", "efmi"), fixture.request("Two", "")]);
    assert_all_succeeded(&results);
    assert!(fixture.mods("efmi").join("Operator/One/test.ini").exists());
    assert!(fixture.mods("eff").join("Operator/Two/mod.ini").exists());
    assert_eq!(results[1].framework.as_deref(), Some("eff"));
    // In the library on screen a taken name is refused.
    let taken = install(vec![fixture.request("One", "")]);
    assert!(!taken[0].success);
}

#[test]
fn taken_names_are_known_before_anything_is_installed() {
    let fixture = Fixture::new("efmr");
    fixture.write("data/EFMR/Mods/Operator/One/old.ini", "");
    fixture.source("One/test.ini", "");
    fixture.source("Two/test.ini", "");
    let stranger = ImportRequest { character_name: "Nobody".into(), ..fixture.request("One", "") };
    let mut requests = vec![fixture.request("One", ""), fixture.request("One", ""), fixture.request("Two", ""), stranger];
    let names = batch_taken_names(&requests);
    assert_eq!(names, [Some("One (1)".to_owned()), Some("One (2)".to_owned()), None, None]);
    // Asking makes no folders.
    assert_eq!(fixture.names("efmr", ""), [CHARACTER]);
    for (request, name) in requests.iter_mut().zip(names) {
        request.mod_name = name.unwrap_or_else(|| request.mod_name.clone());
    }
    assert_all_succeeded(&install(requests));
    assert_eq!(fixture.names("efmr", CHARACTER), ["One", "One (1)", "One (2)", "Two"]);
}

#[test]
fn eff_takes_whole_groups() {
    let fixture = Fixture::new("efmr");
    fixture.source("multi/First/mod.ini", EFF_MOD);
    fixture.source("multi/Second/mod.ini", EFF_MOD);
    fixture.source("Pack/Mods/Operator/DISABLED_Third/mod.ini", EFF_MOD);
    let results = install(vec![
        ImportRequest { mode: ImportMode::Multiple, ..fixture.request("multi", "eff") },
        ImportRequest { mode: ImportMode::Integrated, ..fixture.request("Pack", "eff") },
    ]);
    assert_all_succeeded(&results);
    assert_eq!(fixture.names("eff", CHARACTER), ["First", "Second", "Third"]);
    assert!(fixture.mods("eff").join("Operator/Third/DISABLED_mod.ini").exists());
    assert!(results.iter().flat_map(|result| &result.installed_mod_dirs).all(|folder| folder.is_dir()));
    assert!(!fixture.mods("efmr").exists() && !fixture.mods("efmi").exists());
}

#[test]
fn the_chosen_current_loader_wins_and_missing_loaders_write_nothing() {
    let fixture = Fixture::new("efmr");
    for name in ["One", "Two", "Three"] {
        fixture.source(&format!("{name}/mod.ini"), EFF_MOD);
    }
    fs::remove_file(root().join("data/EFF/eff.dll")).unwrap();
    let results =
        install(vec![fixture.request("One", "efmr"), fixture.request("Two", "missing"), fixture.request("Three", "eff")]);
    assert_eq!(results.iter().map(|result| result.success).collect::<Vec<_>>(), [true, false, false], "{results:#?}");
    assert_eq!(fixture.names("efmr", CHARACTER), ["One"]);
    assert!(!fixture.mods("eff").exists());
}

#[test]
fn a_split_collection_gives_each_loader_its_shared_scripts_once() {
    let fixture = Fixture::new("efmr");
    let manifest = "version=1\nrequires=base-textures,entry-parts\nentry=menu.ini\npart=skin.efpart";
    fixture.source("outfits/Panel/ef-vulkan.mod", manifest);
    fixture.source("outfits/Panel/menu.efvk", "namespace=Menu\n[Present]");
    fixture.source("outfits/Panel/skin.efpart", "run = CommandList\\Button\\Open");
    fixture.source("outfits/Panel/menu.ini", "namespace=Menu\n[Present]");
    fixture.source("outfits/Button.vkini", "namespace=Button\n[CommandListOpen]");
    for name in ["A", "B", "C"] {
        fixture.source(&format!("outfits/{name}/asset.ini"), "[Present]\n$\\Menu\\enabled = 1");
    }
    let results = install(vec![
        fixture.member("outfits", "A", "efmi"),
        fixture.member("outfits", "B", "efmr"),
        fixture.member("outfits", "C", "efmr"),
    ]);
    assert_all_succeeded(&results);
    assert_eq!(results.iter().filter(|result| result.shared_namespace).count(), 2);
    assert_eq!(fixture.names("efmi", CHARACTER), ["A", "outfits"]);
    assert_eq!(fixture.names("efmr", CHARACTER), ["B", "C", "outfits"]);
    assert_eq!(fixture.names("efmi", "Operator/outfits/Panel"), ["menu.ini"]);
    assert_eq!(fixture.names("efmr", "Operator/outfits/Panel"), ["ef-vulkan.mod", "menu.efvk", "skin.efpart"]);
    assert!(fixture.mods("efmr").join("Operator/outfits/Button.vkini").exists());
}

#[test]
fn single_imports_go_to_the_chosen_loader_too() {
    let fixture = Fixture::new("efmr");
    fixture.source("One/single.ini", "");
    fixture.source("Pack/Mods/Operator/Two/second.ini", "");
    let import = |name: &str, integrated: bool| {
        local::import(&LocalImport {
            character_name: CHARACTER.into(),
            source: root().join("source").join(name),
            loader: "efmi".into(),
            integrated,
            ..Default::default()
        })
        .unwrap()
    };
    assert_eq!(import("One", false).mod_name, "One");
    assert!(import("Pack", true).integrated_package);
    assert_eq!(fixture.names("efmi", CHARACTER), ["One", "Two"]);
    assert!(!fixture.mods("efmr").exists());
}

#[test]
fn an_import_that_fails_or_is_stopped_leaves_nothing() {
    let fixture = Fixture::new("efmi");
    fixture.source("Empty/folder/.keep", "");
    fs::remove_file(root().join("source/Empty/folder/.keep")).unwrap();
    fixture.source("broken.zip", "not an archive");
    fixture.source("Mod/mod.ini", "");
    let results = install(vec![fixture.request("Empty", ""), fixture.request("broken.zip", "")]);
    assert!(results.iter().all(|result| !result.success), "{results:#?}");
    let stopped = Installation::new(vec![fixture.request("Mod", "")]);
    stopped.cancel_token().cancel();
    assert!(!stopped.run()[0].success);
    let library = fixture.mods("efmi");
    assert!(!library.join(CHARACTER).exists() || fixture.names("efmi", CHARACTER).is_empty());
    let left = fs::read_dir(library.parent().unwrap()).into_iter().flatten().flatten();
    assert!(left.map(|entry| entry.file_name()).all(|name| !name.to_string_lossy().starts_with(".qaqr-import")));
}

#[test]
fn a_locked_archive_goes_from_the_scan_to_the_library() {
    if !archives::zip::seven_zip().is_file() {
        return;
    }
    let fixture = Fixture::new("efmr");
    let source = root().join("source");
    fixture.source("Dress v2/mod.ini", "[Present]");
    fixture.source("Dress v2/Textures/a.dds", "dds");
    archives::disguised::pack(["a", "locked.7z", "Dress v2", "-p密码"], Some(&source)).unwrap();
    archives::disguised::pack(["a", "open.zip", "Dress v2"], Some(&source)).unwrap();

    let items = expand(&batch_scan_paths(&[source.join("locked.7z"), source.join("open.zip")]));
    let mut preparation = Preparation::new(items.clone());
    let questions = preparation.run();
    assert_eq!(questions.iter().map(|question| (question.index, question.wrong)).collect::<Vec<_>>(), [(0, false)]);
    assert_eq!(preparation.ready(), 1);
    preparation.answer([(0, "wrong".to_owned())].into());
    assert!(preparation.run()[0].wrong);
    preparation.answer([(0, "密码".to_owned())].into());
    assert!(preparation.run().is_empty());

    let prepared = preparation.finish();
    let unpacked: Vec<_> = prepared.iter().filter_map(|item| item.prepared.clone()).collect();
    assert!(unpacked.len() == 2 && unpacked.iter().all(|folder| folder.join("mod.ini").exists()));
    let rows = items.iter().zip(prepared).map(|(item, prepared)| ReviewItem::new(item, prepared, |_| CHARACTER.into()));
    let results = Installation::new(rows.map(|row| row.request()).collect()).run();
    assert_all_succeeded(&results);
    assert_eq!(fixture.names("efmr", CHARACTER), ["locked", "open"]);
    let installed = fixture.mods("efmr").join(CHARACTER);
    assert_eq!(fs::read(installed.join("locked/Textures/a.dds")).unwrap(), b"dds");
    // The password stays with the Mod it opened, and the unpacked copies are gone.
    let known = |name: &str| store::text(&store::owner(&installed.join(name)), "archive-info").unwrap();
    assert!(known("locked").is_some_and(|text| text.contains("密码") && text.contains("locked.7z")));
    assert_eq!(known("open"), None);
    assert!(unpacked.iter().all(|folder| !folder.exists()));
}

#[test]
fn a_game_with_one_loader_keeps_its_library() {
    let fixture = Fixture::new("efmr");
    config::update(|config| {
        config.set("activeGameId", "genshin-impact");
        Ok(())
    })
    .unwrap();
    fixture.source("A/skin.ini", "");
    fixture.source("B/skin.ini", "");
    let results = install(vec![fixture.request("A", ""), fixture.request("B", "gimi")]);
    assert_all_succeeded(&results);
    let character = results[0].target_path.as_ref().and_then(|path| path.parent()).unwrap();
    assert_eq!(character.parent(), Some(fixture.mods("gimi").as_path()));
    assert!(character.join("A/skin.ini").exists() && character.join("B/skin.ini").exists());
}
