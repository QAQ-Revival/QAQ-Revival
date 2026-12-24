//! A library of characters from its first listing to a deleted character, with the files and the
//! configuration of a profile made for the test.

use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    path::Path,
};

use qaqr_core::{
    api::characters::*,
    config::{self, Fields},
    desktop::notifications::MODS_CHANGED,
    prelude::*,
    support::prefs,
    view::categories::LibraryLayout,
};

const GAME: &str = "zzz";

fn make_mod(library: &Path, path: &str) {
    let folder = library.join(path);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("mod.ini"), path).unwrap();
}

fn listed() -> HashMap<String, CharacterSummary> {
    let list = get_characters().unwrap().characters;
    list.into_iter().map(|character| (character.name.clone(), character)).collect()
}

#[test]
fn a_library_is_listed_tidied_and_edited() {
    let root = tempfile::tempdir().unwrap();
    let library = root.path().join("ZZMI").join("Mods");
    let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../runtime-resources");
    // SAFETY: nothing else runs in this process yet.
    unsafe {
        env::set_var("QAQR_USER_DATA", root.path().join("user"));
        env::set_var("QAQR_DATA_DIR", root.path().join("data"));
        env::set_var("QAQR_RESOURCES_DIR", resources);
    }
    assert_eq!(error_code(&get_characters().unwrap_err()), Some("MODS_PATH_NOT_SET"));
    config::update(|config| {
        config.set("activeGameId", GAME);
        config.set("games", json!([{ "id": GAME, "name": "绝区零", "modFolderPath": library }]));
        // Saved under the English name by an older manager.
        config.set("pinnedMods", json!({ "Ellen": ["泳装"] }));
        Ok(())
    })
    .unwrap();
    assert_eq!(error_code(&get_characters().unwrap_err()), Some("MODS_PATH_NOT_FOUND"));

    for path in ["艾莲/泳装", "艾莲/DISABLED_校服", "Nekomata/A", "我的角色/B", "洛茜/.empty", "艾莲/柳 和服"]
    {
        make_mod(&library, path);
    }
    fs::create_dir_all(library.join("佩丽卡")).unwrap();
    fs::write(library.join("艾莲/preview.png"), "").unwrap();
    fs::create_dir_all(library.join("NPC")).unwrap();
    // A folder in use cannot be moved, so the library keeps its flat layout until the next start.
    let in_use = File::open(library.join("艾莲/泳装/mod.ini")).unwrap();

    // Folders carry the names of the catalogue, and empty ones of another game's characters are left out.
    let characters = listed();
    assert_eq!(characters["艾莲"].counts, ModCounts { mod_count: 3, enabled_count: 2 });
    assert_eq!(characters["猫又"].counts.mod_count, 1);
    assert!(characters["猫又"].search_terms.contains(&"Nekomata".to_owned()));
    assert!(characters.contains_key("洛茜") && !characters.contains_key("佩丽卡"));
    assert!(matches!(characters["艾莲"].cover, Some(ImageSource::Remote { .. })));
    // It already shows the tabs it will have, without the folders that only stood for one.
    assert_eq!(characters["艾莲"].place, Some(Place::tab("角色")));
    assert!(!characters.contains_key("NPC") && library.join("NPC").exists());
    let shelves = get_characters().unwrap().library.unwrap();
    let names: Vec<_> = shelves.tabs.iter().map(|tab| tab.name.as_str()).collect();
    assert_eq!((shelves.sorted, names), (false, vec!["角色", "NPC", "武器", "场景与载具", "界面", "功能", "其他"]));
    assert!(set_character_place("艾莲", &Place::tab("武器")).is_err());
    assert!(!library.join(".qaqr-sorting").exists() && library.join("艾莲/泳装/mod.ini").exists());

    let preview = preview_character_organization().unwrap();
    assert_eq!(preview.legacy_import.target_characters, ["猫又"]);
    assert_eq!(
        preview.loose_root_folders.root_folders.iter().map(|item| &*item.name).collect::<Vec<_>>(),
        ["我的角色", "洛茜"]
    );
    assert_eq!(preview.misplaced_mod_folders.groups[0].target_character_name, "柳");
    // The plan is only good for the folders it was shown for.
    make_mod(&library, "Nekomata/C");
    assert!(migrate_legacy_import(&preview.legacy_import.token).is_err());
    let token = scan_legacy_import().unwrap().token;
    assert_eq!(migrate_legacy_import(&token).unwrap().summary.migrated_mod_count, 2);
    assert!(library.join("猫又/C/mod.ini").exists() && !library.join("Nekomata").exists());
    assert_eq!(move_misplaced_mod_folders(None).unwrap().moved.len(), 1);
    assert!(library.join("柳/柳 和服/mod.ini").exists());
    let groups = &preview.loose_root_folders.character_groups;
    let loose = groups.iter().find(|group| group.character_name == "艾莲").unwrap().items[0].id.clone();
    let tidied = quarantine_loose_root_folders(Some(&[loose])).unwrap();
    assert!(tidied.moved[0].target_path.exists() && !library.join("艾莲/preview.png").exists());

    // Somewhere else it is a library that was not tried yet, and it is sorted when it is opened.
    drop(in_use);
    let flat = library;
    let library = root.path().join("Sorted").join("Mods");
    fs::create_dir_all(library.parent().unwrap()).unwrap();
    fs::rename(&flat, &library).unwrap();
    config::update(|config| {
        config.set("games", json!([{ "id": GAME, "name": "绝区零", "modFolderPath": library }]));
        config.set("hiddenCharactersByGame", json!({ GAME: ["NPC"] }));
        Ok(())
    })
    .unwrap();
    // What the page had filed by hand goes to the folder of that place once.
    prefs::set("qaqr.library.categories.zzz", r#"{"我的角色":"weapons"}"#);
    let found = get_characters().unwrap();
    assert!(found.library.as_ref().unwrap().sorted && found.hidden_count == 0);
    assert!(library.join("角色/艾莲/泳装/mod.ini").exists() && library.join("武器/我的角色/B/mod.ini").exists());
    assert_eq!(prefs::get("qaqr.library.categories.zzz"), None);
    let layout = LibraryLayout::new(found.library.as_ref().unwrap());
    let weapons = layout.groups("武器", &found.characters);
    assert_eq!(found.characters[weapons[0].1[0]].name, "我的角色");
    let characters = library.join("角色");

    let mut changes = MODS_CHANGED.stream();
    let picture = NewImage::Bytes { mime: "image/png".into(), bytes: b"picture".to_vec() };
    let place = Place::tab("其他");
    add_character("新角色", Some(picture), Some(place.clone())).unwrap();
    assert!(add_character("新角色", None, None).is_err() && add_character("a/b", None, None).is_err());
    assert!(add_character("外面", None, Some(Place::tab(".."))).is_err());
    let added = &listed()["新角色"];
    assert_eq!(
        (added.place.as_ref(), added.cover.as_ref().unwrap().load().unwrap()),
        (Some(&place), b"picture".to_vec())
    );
    set_character_place("新角色", &Place::tab("NPC")).unwrap();
    assert!(library.join("NPC/新角色").is_dir() && !library.join("其他/新角色").exists());
    // The name is taken there.
    fs::create_dir_all(library.join("其他/新角色")).unwrap();
    assert!(set_character_place("新角色", &place).is_err());
    fs::remove_dir(library.join("其他/新角色")).unwrap();

    // What was saved by name goes along with a rename, and the character keeps its catalogue names.
    save_character_order(vec!["艾莲".into(), "柳".into()]).unwrap();
    save_mod_order("Ellen", vec!["校服".into(), "泳装".into()]).unwrap();
    rename_character("艾莲", "艾莲本人").unwrap();
    let saved = config::current();
    assert_eq!(saved.value("pinnedMods"), &json!({ "艾莲本人": ["泳装"] }));
    assert_eq!(saved.value("modOrders"), &json!({ "艾莲本人": ["校服", "泳装"] }));
    assert_eq!(saved.value("characterOrdersByGame")[GAME], json!(["艾莲本人", "柳"]));
    let list = get_characters().unwrap().characters;
    assert_eq!(list[0].name, "艾莲本人");
    assert!(list[0].skin_count > 0 && list[0].search_terms.contains(&"艾莲".to_owned()));
    assert!(rename_character("柳", "猫又").is_err());

    assert!(characters.join("艾莲本人/泳装/mod.ini").exists());
    delete_character("艾莲本人").unwrap();
    assert!(!characters.join("艾莲本人").exists());
    let saved = config::current();
    assert_eq!(saved.value("pinnedMods"), &json!({}));
    assert_eq!(saved.value("characterOrdersByGame")[GAME], json!(["柳"]));

    let change = set_character_hidden("Yanagi", true, None).unwrap();
    assert_eq!(change.disabled_count, 1);
    assert!(characters.join("柳/DISABLED_柳 和服").exists());
    assert_eq!(get_hidden_characters(None).unwrap()[0].name, "柳");
    let shown = get_characters().unwrap();
    assert!(shown.hidden_count == 1 && shown.characters.iter().all(|character| character.name != "柳"));
    set_character_hidden("柳", false, None).unwrap();
    assert_eq!(listed()["柳"].counts, ModCounts { mod_count: 1, enabled_count: 0 });

    let mut names = Vec::new();
    while let Some(Some(change)) = now(changes.next()) {
        assert!(change.full_refresh && change.game_id == GAME);
        names.extend(change.changed_character);
    }
    assert_eq!(names, ["新角色", "新角色", "艾莲本人", "艾莲本人", "柳", "柳"]);
}

/// The value of a future that is ready.
fn now<T>(future: impl Future<Output = T>) -> Option<T> {
    use std::task::{Context, Poll, Waker};
    match std::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => Some(value),
        Poll::Pending => None,
    }
}
