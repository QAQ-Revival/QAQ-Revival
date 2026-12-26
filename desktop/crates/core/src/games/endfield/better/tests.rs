use super::*;
use crate::{
    imports::{batch_scan, local},
    support::testing,
};

fn package(path: &Path, id: &str) {
    let body = json!({
        "package_id":id, "schema":1, "name":"summer",
        "target":{"character_id":"perlica", "platform":"windows-x64", "world_resource":"chr_one", "ui_resource":"ui_one"}
    }).to_string();
    let header = *b"BEM\0PKG\0\x01\0\0\0\x28\0\0\0";
    let mut bytes = header.to_vec();
    bytes.extend((40 + body.len() as u64).to_le_bytes());
    bytes.extend((body.len() as u64).to_le_bytes());
    bytes.extend([0; 8]);
    bytes.extend(body.as_bytes());
    fs::write(path, bytes).unwrap();
}

#[test]
fn only_mira_packages_are_published_and_external_choices_survive() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let library = root.join("Mods");
    let folder = library.join("佩丽卡").join("夏装");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("a.bem");
    package(&path, "example.summer");
    let file = root.join("runtime.ini");
    let original = "[CustomModel]\nhot_switch=true\n[Mod.other]\nenabled=true\npackage=packages/other.bem\n";
    fs::write(&file, original).unwrap();
    let packages = active(&library).unwrap();
    assert_eq!(packages.len(), 1);
    catalog::sync(&file, &library, &packages).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.starts_with(original));
    let package = text.split_once("[Mod.example.summer]\nenabled=true\npackage=").unwrap().1.trim();
    assert!(paths::same(package, &path));
    catalog::sync(&file, &library, &packages).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    fs::write(&file, format!("{text}appearance=white\n")).unwrap();
    fs::rename(&folder, folder.with_file_name("DISABLED_夏装")).unwrap();
    catalog::sync(&file, &library, &active(&library).unwrap()).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("[Mod.example.summer]\nenabled=false"));
    assert!(text.contains("appearance=white"));
    let other = "[Mod.example.summer]\npackage=packages/summer.bem\nenabled=true\n";
    fs::write(&file, other).unwrap();
    assert!(catalog::sync(&file, &library, &packages).is_err());
    assert_eq!(fs::read_to_string(file).unwrap(), other);
}

#[test]
fn invalid_and_overlapping_packages_are_refused() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("a.bem");
    fs::write(&path, b"invalid").unwrap();
    assert!(is_package(temp.path()).is_err());
    package(&path, "id]\n[CustomModel");
    assert!(is_package(temp.path()).is_err());
    package(&path, "safe");
    assert!(is_package(temp.path()).unwrap());
    package(&temp.path().join("b.bem"), "other");
    assert!(is_package(temp.path()).is_err());
}

#[test]
fn a_recognised_installation_and_bem_import_never_turn_the_loader_on() {
    let _guard = testing::exclusive();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for part in [EXE, HOST, HELPER, "modules/test", "Endfield.exe"] {
        let file = root.join(part);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, []).unwrap();
    }
    let primary = root.join("EFMI/Mods");
    fs::create_dir_all(primary.join("佩丽卡")).unwrap();
    config::update(|config| {
        config.set("activeGameId", ENDFIELD);
        config.set("games", json!([{"id":ENDFIELD,"modFolderPath":primary,"primaryLoader":"efmi","gamePath":root.join("Endfield.exe")}]));
        Ok(())
    }).unwrap();
    loaders::register(ENDFIELD, ID, Better::new().unwrap()).unwrap();
    select(Some(&root.join(EXE))).unwrap();
    assert!(!enabled());
    assert!(prepare(&root.join("Endfield.exe")).unwrap().is_none());
    let source = root.join("夏装.bem");
    package(&source, "summer");
    assert_eq!(batch_scan::scan_paths(std::slice::from_ref(&source)).len(), 1);
    let wrong = local::LocalImport {
        character_name: "佩丽卡".into(), source: source.clone(), loader: "efmi".into(), game_id: ENDFIELD.into(),
        ..Default::default()
    };
    assert!(local::import(&wrong).is_err());
    let install = |loader: &str, source: PathBuf| {
        local::import(&local::LocalImport {
            character_name: "佩丽卡".into(),
            source,
            loader: loader.into(),
            game_id: ENDFIELD.into(),
            ..Default::default()
        })
        .unwrap()
    };
    let first = install("", source);
    assert_eq!(first.framework.as_deref(), Some(ID));
    assert!(first.target_path.unwrap().join("夏装.bem").is_file());
    let second = root.join("冬装.bem");
    package(&second, "winter");
    assert!(install(ID, second).target_path.unwrap().ends_with("DISABLED_冬装"));
    assert!(!enabled());
    loaders::set_enabled(ENDFIELD, ID, true).unwrap();
    assert!(enabled());
    assert_eq!(settings::primary_loader(ENDFIELD).unwrap().id, "efmi");
    let snapshot = loaders::snapshot_preset_loaders(ENDFIELD);
    assert_eq!(snapshot[ID].mods.len(), 1);
    let mut other = snapshot.clone();
    other.get_mut(ID).unwrap().mods[0].mod_name = "冬装".into();
    for selected in [&other, &snapshot] {
        let result = loaders::apply_preset_loaders(ENDFIELD, Some(selected), &|_| false, false).unwrap();
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!((result.enabled, result.disabled), (1, 1));
        assert_eq!(loaders::snapshot_preset_loaders(ENDFIELD)[ID], selected[ID]);
    }
    loaders::set_enabled(ENDFIELD, ID, false).unwrap();
    assert!(!enabled());
    for name in ["夏装", "DISABLED_冬装"] {
        let folder = loaders::item_folder(ENDFIELD, &mods(), "佩丽卡").unwrap().join(name);
        fs::remove_file(folder.join(format!("{}.bem", name.trim_start_matches("DISABLED_")))).unwrap();
        fs::remove_dir(folder).unwrap();
    }
    select(None).unwrap();
}
