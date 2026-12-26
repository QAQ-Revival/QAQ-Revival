//! The service with a real library, database, deployment and index of the running game. The tools
//! and the game are stand-ins.

use std::{
    collections::BTreeMap,
    fs,
    sync::{Arc, Mutex},
};

use super::{
    super::{
        GAME,
        deployment::{self, ModIds},
        files, layout, migration,
        names::{Names, Outfit},
        quality,
        reload::PATCH_SENT,
        testing::Library,
        worker::fake::{self, Tools},
    },
    *,
};
use crate::{
    mods::store,
    prelude::*,
};

const SKIN: &str = "skinpack/char_377_gdglow.ab";
const BASE: &str = "chararts/char_377_gdglow.ab";
const OPERATOR: &str = "澄闪";
const ART: &str = "夏卉 FA394 · 立绘";
const BATTLE: &str = "夏卉 FA394 · 战斗小人";
const STAGE: &str = "原皮 · 立绘 · 精二";
const PACK: [(&str, &str); 3] = [
    ("illust_char_377_gdglow_summer#12.png", SKIN),
    ("front_char_377_gdglow_summer#12.png", SKIN),
    ("front_char_377_gdglow_summer#12.skel", SKIN),
];

/// What the stand-ins do, and what they were asked.
#[derive(Default)]
struct Control {
    running: bool,
    protocol: u64,
    last_patch: String,
    reject_patch: bool,
    /// The patch is taken but its answer never arrives.
    lose_answer: bool,
    /// Changes this file while a patch is built.
    edit_while_building: Option<PathBuf>,
    reject_manifest: bool,
    skipped_mods: Vec<Value>,
    /// The bundles of every patch.
    patches: Vec<Vec<String>>,
    /// Every other request to the worker, and every call of the loader.
    builds: Vec<Value>,
    calls: Vec<Vec<String>>,
}

struct Stand(Mutex<Control>, PathBuf);

/// What each bundle is made of, by the binding documents below a folder.
fn routes(folder: &Path) -> Vec<Value> {
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let bindings = files::read_bindings(folder, files::ReadOptions::default()).unwrap().bindings;
    for (file, binding) in bindings.iter() {
        let below = file.strip_prefix(&folder.to_string_lossy().to_lowercase()).unwrap();
        found.entry(binding.bundle.clone()).or_default().push(files::slashed(below).trim_start_matches('/').to_owned());
    }
    found.into_iter().map(|(logical, inputs)| json!({ "logical": logical, "inputs": inputs })).collect()
}

fn text_list(value: &Value) -> Vec<String> {
    Deserialize::deserialize(value).unwrap_or_default()
}

impl Stand {
    fn build(&self, request: &Value) -> Value {
        let path = |name: &str| PathBuf::from(request[name].as_str().unwrap());
        let all = routes(&path("source"));
        if request["dryRun"] == true && request["probeBindings"].is_object() {
            let mut control = self.0.lock().unwrap();
            control.builds.push(request.clone());
            return json!({ "success": true, "probeBindingsRead": true, "bundleCount": 0, "skippedMods": control.skipped_mods });
        }
        if request["scopeSource"].is_null() && request["scopeSources"].is_null() {
            let mut control = self.0.lock().unwrap();
            control.builds.push(request.clone());
            fs::write(path("output").join("manifest.tsv"), "fixture").unwrap();
            let count = all.len();
            return json!({ "success": true, "bundles": all, "bundleCount": count, "resourceCount": 3, "skippedMods": control.skipped_mods });
        }
        let mut keys = text_list(&request["affectedBundles"]);
        let mut scopes = text_list(&request["scopeSources"]);
        scopes.extend(request["scopeSource"].as_str().map(str::to_owned));
        for route in scopes.iter().flat_map(|scope| routes(Path::new(scope))) {
            let logical = route["logical"].as_str().unwrap().to_owned();
            if !keys.contains(&logical) {
                keys.push(logical);
            }
        }
        let is_wanted = |route: &&Value| keys.iter().any(|key| route["logical"] == key.as_str());
        let bundles: Vec<_> = all.iter().filter(is_wanted).cloned().collect();
        let removed = keys.iter().filter(|key| !bundles.iter().any(|route| route["logical"] == key.as_str()));
        let removed: Vec<_> = removed.map(|key| json!({ "logical": key })).collect();
        fs::create_dir_all(path("output")).unwrap();
        fs::write(path("output").join("manifest.tsv"), "fixture").unwrap();
        let mut control = self.0.lock().unwrap();
        control.patches.push(keys);
        if let Some(file) = &control.edit_while_building {
            fs::write(file, "changed while building").unwrap();
        }
        let managed = if request["scopeBindings"].is_null() { Value::Null } else { json!(1) };
        json!({ "success": true, "bundles": bundles, "removedBundles": removed, "managedBindingsVersion": managed })
    }

    /// The analysis and the export of an unconverted bundle: two parts of one outfit.
    fn convert(&self, request: &Value) -> Value {
        let plan = |(id, (target, bundle)): (usize, &(&str, &str))| {
            json!({ "id": id.to_string(), "matched": true, "comparison": "different", "bundle": bundle, "target": target })
        };
        let plans: Vec<_> = PACK[..2].iter().enumerate().map(plan).collect();
        let written = if let Some(output) = request["output"].as_str() {
            let output = Path::new(output);
            fs::create_dir_all(output.join("resources")).unwrap();
            let resources = PACK[..2].iter().map(|(target, bundle)| {
                fs::write(output.join("resources").join(target), "converted").unwrap();
                json!({ "file": format!("resources/{target}"), "target": target, "bundle": bundle })
            });
            let manifest = json!({ "schemaVersion": 1, "resources": resources.collect::<Vec<_>>() });
            fs::write(output.join(files::RESOURCE_MANIFEST), manifest.to_string()).unwrap();
            plans.len()
        } else {
            0
        };
        json!({ "success": true, "kind": "bundle", "baselineFingerprint": "baseline", "plans": plans, "written": written })
    }
}

impl Tools for Stand {
    fn capabilities(&self) -> Vec<&'static str> {
        vec!["multi-mod-reload-v1", "manifest-error-v1", "in-place-bundle-build-v1", "incremental-bundle-build-v7"]
    }

    fn native(&self, arguments: &[&str]) -> Result<Value> {
        let mut control = self.0.lock().unwrap();
        control.calls.push(arguments.iter().map(|it| (*it).to_owned()).collect());
        let status = |control: &Control| {
            json!({ "success": true, "running": control.running, "protocol": control.protocol, "pid": 123,
                "manifest": self.1.join("manifest.tsv").to_string_lossy(), "lastPatch": control.last_patch })
        };
        match arguments[0] {
            "--reload" => {
                ensure!(!control.reject_patch, "rejected patch");
                control.last_patch = arguments[2].to_owned();
                ensure!(!control.lose_answer, "lost reply");
            }
            "--check" | "--launch" if control.reject_manifest => {
                control.reject_manifest = false;
                return Err(coded(super::super::component::INVALID_MANIFEST, "invalid manifest"));
            }
            _ => {}
        }
        Ok(status(&control))
    }

    fn worker(&self, request: &Value) -> Result<Value> {
        Ok(if request["action"] == "build-bundles" { self.build(request) } else { self.convert(request) })
    }
}

struct Fixture {
    library: Library,
    stand: Arc<Stand>,
    bundles: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        state::wait_for_library();
        fake::set(None);
    }
}

impl Fixture {
    /// The library is ready once [`ready`] was called.
    fn new() -> Self {
        let library = Library::new();
        let bundles = library.root.join("PC-Bundles");
        let game = library.root.parent().unwrap().join("game").join("Arknights.exe");
        fs::create_dir_all(game.parent().unwrap()).unwrap();
        fs::write(&game, "not executed").unwrap();
        let outfit = Outfit {
            name_zh: "夏卉 FA394".into(),
            aliases: vec!["char_377_gdglow_summer#12".into()],
            ..Outfit::default()
        };
        let names = Names {
            operators: [("char_377_gdglow".to_owned(), OPERATOR.to_owned())].into(),
            sections: [(OPERATOR.to_owned(), vec![outfit])].into(),
            index: None,
        };
        let stand = Arc::new(Stand(Mutex::new(Control { protocol: 2, ..Control::default() }), bundles.clone()));
        fake::set(Some((stand.clone(), Arc::new(names))));
        config::update(|config| {
            config.set("arknightsLegacyDataRoot", &library.root);
            config.set("games", json!([{ "id": GAME, "modFolderPath": library.mods, "gamePath": game }]));
            for field in ["pinnedMods", "modOrders", "markedMods", "modAddedAt"] {
                config.unset(field);
            }
            Ok(())
        })
        .unwrap();
        Self { library, stand, bundles }
    }

    fn started() -> Self {
        let fixture = Self::new();
        ready().unwrap();
        fixture
    }

    fn control<R>(&self, change: impl FnOnce(&mut Control) -> R) -> R {
        change(&mut self.stand.0.lock().unwrap())
    }

    /// A package as an import unpacks it, before it is filed.
    fn unpack(&self, title: &str, resources: &[(&str, &str)], character: &str) -> PathBuf {
        let folder = self.library.mods.join(layout::INCOMING).join(character).join(title);
        let place = folder.join("resources").join(&store::digest(title.as_bytes())[..16]);
        fs::create_dir_all(&place).unwrap();
        let row = |(target, bundle): &(&str, &str)| {
            fs::write(place.join(target), format!("{title}{target}")).unwrap();
            json!({ "file": target, "target": target, "bundle": bundle })
        };
        let manifest = json!({ "schemaVersion": 1, "resources": resources.iter().map(row).collect::<Vec<_>>() });
        fs::write(place.join(files::RESOURCE_MANIFEST), manifest.to_string()).unwrap();
        folder
    }

    fn import(&self, title: &str, resources: &[(&str, &str)], character: &str) -> Vec<ModName> {
        let imported = prepare_imported_mod(&self.unpack(title, resources, character), false).unwrap();
        let name = |folder: &PathBuf| layout::identify(&self.library.mods, folder).unwrap().name;
        imported.installed.iter().map(name).collect()
    }

    /// Both versions of the outfit, called A版 and B版.
    fn import_pair(&self, resources: &[(&str, &str)]) {
        for version in ["A", "B"] {
            self.import(&format!("澄闪 · 夏卉 FA394 · 立绘＋小人（{version}版）"), resources, OPERATOR);
        }
    }

    /// The game runs with what is deployed now.
    fn run(&self) {
        fs::create_dir_all(&self.bundles).unwrap();
        let index = json!({ "schemaVersion": 1, "bundles": routes(&paths().destination) });
        for (name, content) in
            [("manifest.tsv", "fixture"), (".qaqr-generated", "fixture"), ("bundle-index.json", &index.to_string())]
        {
            fs::write(self.bundles.join(name), content).unwrap();
        }
        self.control(|control| control.running = true);
    }

    fn on(&self) -> Vec<String> {
        let versions = layout::all_versions(&self.library.mods).unwrap();
        let mut names: Vec<_> = versions.into_iter().filter(|it| it.enabled).map(|it| it.mod_name).collect();
        names.sort();
        names
    }

    fn folder(&self, part: &str, version: &str) -> PathBuf {
        layout::character_root(&self.library.mods, OPERATOR).join(part).join(version)
    }

    fn is_deployed(&self, part: &str, version: &str) -> bool {
        paths().destination.join(ModIds::load(&self.library.mods).of(&self.folder(part, version))).exists()
    }
}

fn named(part: &str, version: &str) -> ModName {
    ModName::new(OPERATOR, format!("{part}›{version}"))
}

fn toggle(name: &ModName, enable: bool) -> ToggleRequest {
    let ModName { character_name, mod_name } = name.clone();
    ToggleRequest { character_name, mod_name, enable, auto_reload: true }
}

fn using(names: &[ModName]) -> UseVersions {
    UseVersions { r#use: names.to_vec(), ..UseVersions::default() }
}

fn assert_done(outcome: Result<UseOutcome>) {
    assert!(matches!(outcome.unwrap(), UseOutcome::Done { reload_error: None, .. }));
}

fn assert_confirm(outcome: Result<UseOutcome>) -> (String, Vec<SwitchedVersion>) {
    match outcome.unwrap() {
        UseOutcome::Confirm { approval, conflicts } => (approval, conflicts),
        done => panic!("no question: {done:?}"),
    }
}

#[test]
fn independent_skins_of_a_summon_are_used_together_and_only_real_overlaps_are_asked_about() {
    let fixture = Fixture::started();
    const BUNDLE: &str = "skinpack/token_10003_cgbird_bird.ab";
    let add = |title: &str, skin: &str| {
        let targets = ["png", "skel", "atlas"].map(|kind| format!("token_10003_cgbird_bird_{skin}#1.{kind}"));
        fixture.import(title, &targets.each_ref().map(|target| (target.as_str(), BUNDLE)), "其他").remove(0)
    };
    let (witch, summer, other) = (add("挽歌", "witch"), add("流辉", "sightseer"), add("另一份挽歌", "witch"));
    let others = vec![witch.clone(), summer.clone(), other.clone()];
    let pick = |choice: Option<&ModName>, approval: Option<&str>| {
        let approval = approval.map(str::to_owned);
        use_part(UsePart { choice: choice.cloned(), others: others.clone(), expected: None, approval })
    };
    let active = |names: &[&ModName]| {
        let mut names: Vec<_> = names.iter().map(|name| name.mod_name.clone()).collect();
        names.sort();
        assert_eq!(fixture.on(), names);
    };
    assert_done(pick(Some(&witch), None));
    assert_done(pick(Some(&summer), None));
    active(&[&witch, &summer]);
    fixture.run();
    let (approval, conflicts) = assert_confirm(pick(Some(&other), None));
    assert_eq!(conflicts, [SwitchedVersion { name: witch.clone(), enabled: true }]);
    active(&[&witch, &summer]);
    assert!(fixture.control(|control| control.patches.is_empty()), "no patch before the answer");
    assert_done(pick(Some(&other), Some(&approval)));
    active(&[&other, &summer]);
    assert_eq!(fixture.control(|control| control.patches.clone()), [[BUNDLE]]);
    // An approval is for the set it was given for.
    let (stale, _) = assert_confirm(pick(Some(&witch), None));
    assert_done(use_part(UsePart { others: vec![other.clone()], ..UsePart::default() }));
    assert!(pick(Some(&witch), Some(&stale)).is_err());
    active(&[&summer]);
    assert_done(use_versions(using(&[summer.clone(), witch.clone()])));
    active(&[&witch, &summer]);
    assert_done(pick(None, None));
    active(&[]);
    let (approval, conflicts) = assert_confirm(use_versions(using(&others)));
    assert_eq!(conflicts, [SwitchedVersion { name: witch.clone(), enabled: false }]);
    active(&[]);
    assert_done(use_versions(UseVersions { approval: Some(approval), ..using(&others) }));
    active(&[&summer, &other]);
}

#[test]
fn missing_import_is_kept_out_of_bulk_use_until_the_game_lists_it_again() {
    let fixture = Fixture::started();
    let game = paths().game.unwrap();
    let root = game.parent().unwrap().join("Arknights_Data/StreamingAssets/AB/Windows");
    fs::create_dir_all(&root).unwrap();
    let list = root.join("hot_update_list.json");
    let write = |names: &[&str]| {
        let ab = names.iter().map(|name| json!({"name": name})).collect::<Vec<_>>();
        fs::write(&list, json!({"versionId": "test", "abInfos": ab}).to_string()).unwrap();
    };
    write(&[BASE]);
    fixture.control(|control| control.skipped_mods = vec![json!({"missing": [PACK[0].0]})]);
    let item = fixture.unpack("missing", &PACK[..1], OPERATOR);
    let filed = prepare_imported_mod(&item, false).unwrap();
    assert_eq!(filed.unavailable, filed.installed);
    assert_eq!(filed.installed.len(), 1);
    assert!(filed.installed[0].exists());
    let names = describe_versions(&filed.installed);
    assert!(use_versions(using(&names)).is_err());
    assert!(fixture.on().is_empty());
    write(&[BASE, "skinpack/char_377_gdglow.aa11bb.ab"]);
    fixture.control(|control| control.skipped_mods.clear());
    assert_done(use_versions(using(&names)));
    assert_eq!(fixture.on().len(), 1);
}

#[test]
fn an_import_is_cut_by_part_and_a_raw_bundle_is_converted_and_filed_by_what_it_holds() {
    let fixture = Fixture::started();
    let mut names = fixture.import("澄闪 · 夏卉 FA394 · 立绘＋小人（A版）", &PACK, OPERATOR);
    names.sort();
    assert_eq!(names, [named(BATTLE, "A版"), named(ART, "A版")]);
    let raw = fixture.library.mods.join(layout::INCOMING).join("其他").join("下载的包");
    fs::create_dir_all(&raw).unwrap();
    fs::write(raw.join("char_377_gdglow.ab"), "UnityFS").unwrap();
    let imported = prepare_imported_mod(&raw, false).unwrap().installed;
    let mut names: Vec<_> = describe_versions(&imported).into_iter().map(|it| it.mod_name).collect();
    names.sort();
    assert_eq!(names, [format!("{BATTLE}›下载的包"), format!("{ART}›下载的包")]);
    let conversion: Value = store::json(&store::owner(&imported[0]), "conversion").unwrap();
    let original = fixture.library.root.join(conversion["original"].as_str().unwrap());
    assert_eq!(fs::read_to_string(original).unwrap(), "UnityFS");
    assert!(fixture.on().is_empty());
    let mut top: Vec<_> = fs::read_dir(&fixture.library.mods).unwrap().map(|it| it.unwrap().file_name()).collect();
    top.retain(|name| *name != "干员" && !layout::is_category_folder(&name.to_string_lossy()));
    assert_eq!(top, [layout::MARKER]);
    assert!(toggle_mod(&toggle(&named(ART, "没有"), true)).is_err());
    // What cannot be filed leaves nothing behind.
    let empty = fixture.library.mods.join(layout::INCOMING).join("其他").join("空的");
    fs::create_dir_all(&empty).unwrap();
    fs::write(empty.join("说明.md"), "").unwrap();
    assert!(prepare_imported_mod(&empty, false).is_err() && !empty.exists());
}

#[test]
fn switching_a_version_on_takes_the_part_and_the_running_game_gets_that_bundle_alone() {
    let fixture = Fixture::started();
    let picture = [("illust_char_377_gdglow_2.png", BASE)];
    fixture.import_pair(&[&PACK[..], &picture].concat());
    assert_done(use_versions(using(&[named(ART, "A版"), named(BATTLE, "A版"), named(STAGE, "A版")])));
    let before = [named(STAGE, "A版"), named(BATTLE, "A版"), named(ART, "A版")].map(|name| name.mod_name);
    assert_eq!(fixture.on(), before);
    fixture.run();
    let result = toggle_mod(&toggle(&named(STAGE, "B版"), true)).unwrap();
    assert_eq!(result.displaced, [format!("{STAGE}›A版")]);
    assert!(result.auto_reloaded && result.reload_error.is_none());
    assert_eq!(fixture.control(|control| control.patches.clone()), [[BASE]]);
    let after = [named(STAGE, "B版"), named(BATTLE, "A版"), named(ART, "A版")].map(|name| name.mod_name);
    assert_eq!(fixture.on(), after);
    assert!(fixture.is_deployed(STAGE, "B版") && !fixture.is_deployed(STAGE, "A版"));
    assert_eq!(last_reports().len(), 3);
    // A page that still shows the older state is refused.
    let others = vec![named(STAGE, "A版"), named(STAGE, "B版")];
    let pick = |expected: Option<BTreeMap<String, bool>>, approval| {
        use_part(UsePart { choice: Some(others[0].clone()), others: others.clone(), expected, approval })
    };
    assert!(pick(Some([(others[0].id(), true)].into()), None).is_err());
    // A failed live patch puts every folder back.
    fixture.control(|control| control.reject_patch = true);
    let (approval, _) = assert_confirm(pick(None, None));
    assert!(pick(None, Some(approval)).is_err());
    assert_eq!(fixture.on(), after);
    assert!(fixture.is_deployed(STAGE, "B版"));
    // A single switch stays, and says that the game did not take it.
    let result = toggle_mod(&toggle(&others[1], false)).unwrap();
    assert_eq!(result.reload_error.as_deref(), Some("rejected patch"));
    fixture.control(|control| control.reject_patch = false);
    assert_done(use_part(UsePart { others, ..UsePart::default() }));
    assert_eq!(fixture.on(), [named(BATTLE, "A版"), named(ART, "A版")].map(|name| name.mod_name));
}

#[test]
fn a_batch_is_deployed_once_and_a_failing_switch_does_not_stop_the_others() {
    let fixture = Fixture::started();
    fixture.import_pair(&PACK);
    let mut batch = ToggleBatch::default();
    for version in ["A版", "没有", "B版"] {
        batch.stage(toggle(&named(ART, version), true));
    }
    // Nothing else starts while folders are renamed but not deployed.
    assert!(is_busy() && sync_all().is_err());
    let done = batch.commit();
    assert!(!is_busy());
    assert_eq!(done.results.iter().map(Result::is_ok).collect::<Vec<_>>(), [true, false, true]);
    assert_eq!(done.results[2].as_ref().unwrap().displaced, [format!("{ART}›A版")]);
    assert_eq!(fixture.on(), [format!("{ART}›B版")]);
    assert_eq!(done.changed.len(), 3);
    assert!(toggle_mod(&toggle(&named(ART, "B版"), true)).unwrap().already_in_state);
    // A set of a preset is applied as a whole.
    let set = vec![toggle(&named(ART, "A版"), true), toggle(&named(BATTLE, "A版"), true), toggle(&named(ART, "B版"), false)];
    apply_preset_toggles(set).unwrap();
    assert_eq!(fixture.on(), [format!("{BATTLE}›A版"), format!("{ART}›A版")]);
    let set = vec![toggle(&named(ART, "A版"), false), toggle(&named(ART, "没有"), true)];
    assert!(apply_preset_toggles(set).is_err());
    assert_eq!(fixture.on(), [format!("{BATTLE}›A版"), format!("{ART}›A版")]);
}

#[test]
fn an_older_library_is_brought_over_with_its_presets_and_dates() {
    let fixture = Fixture::new();
    let title = |version: &str| format!("澄闪 · 夏卉 FA394 · 立绘＋小人（{version}版）");
    fixture.library.add(&format!("{OPERATOR}/{}", title("A")), &PACK);
    fixture.library.add(&format!("{OPERATOR}/DISABLED_{}", title("B")), &PACK);
    let presets = paths::profile_dir().join("presets.json");
    let entry = |version: &str, keys: Value| json!({ "characterName": OPERATOR, "modName": title(version), "enabled": true, "bundleKeys": keys });
    let battle = format!("{SKIN}::battle::char_377_gdglow_summer#12");
    let preset = json!({ "id": "one", "name": "混搭", "mods": [entry("A", Value::Null), entry("B", json!([battle]))] });
    crate::json_store::write(&presets, &json!({ "presetsByGame": { "arknights": { "presets": [preset] } } })).unwrap();
    let former = format!("{OPERATOR}/{}", title("A"));
    config::update(|config| {
        config.set("modAddedAt", json!({ "game:arknights": { former.clone(): 42 } }));
        Ok(())
    })
    .unwrap();
    initialize();
    ready().unwrap();
    assert_eq!(fixture.on(), [format!("{BATTLE}›A版"), format!("{ART}›A版")]);
    let dates = config::read(|config| config.value("modAddedAt")["game:arknights"].clone());
    assert_eq!(dates[format!("{OPERATOR}/{ART}›A版")], 42);
    assert_eq!(dates[&former], Value::Null);
    let presets: Value = crate::json_store::read(&presets).unwrap();
    let mods = presets["presetsByGame"]["arknights"]["presets"][0]["mods"].as_array().unwrap();
    let mut mods: Vec<_> = mods.iter().map(|it| it["modName"].as_str().unwrap().to_owned()).collect();
    mods.sort();
    assert_eq!(mods, [format!("{BATTLE}›B版"), format!("{ART}›A版")]);
    assert!(status().layout.backup.unwrap().bytes > 0);
    assert!(change_layout_backup(BackupAction::Remove).unwrap().is_none());
    assert!(status().layout.backup.is_none());
    assert!(!migration::is_needed(&fixture.library.mods));
}

#[test]
fn a_renamed_version_keeps_its_place_in_the_lists_wherever_it_was_renamed() {
    let fixture = Fixture::started();
    fixture.import("澄闪 · 夏卉 FA394 · 立绘＋小人（A版）", &PACK, OPERATOR);
    assert_done(use_versions(using(&[named(ART, "A版"), named(BATTLE, "A版")])));
    config::update(|config| {
        config.set("pinnedMods", json!({ OPERATOR: [format!("{ART}›A版"), format!("{BATTLE}›A版")] }));
        Ok(())
    })
    .unwrap();
    let renamed = rename_version(&named(ART, "A版"), "红/色").unwrap();
    assert_eq!(renamed.mod_name, format!("{ART}›红_色"));
    let metadata: Value = store::json(&store::owner(&renamed.path), "metadata").unwrap();
    assert_eq!(metadata["displayName"], "红/色");
    fs::rename(fixture.folder(BATTLE, "A版"), fixture.folder(BATTLE, "我的 Chibi")).unwrap();
    assert!(tend());
    assert!(!tend());
    assert_eq!(fixture.on(), [format!("{BATTLE}›我的 Chibi"), format!("{ART}›红_色")]);
    assert!(fixture.is_deployed(ART, "红_色") && fixture.is_deployed(BATTLE, "我的 Chibi"));
    assert!(!fixture.is_deployed(BATTLE, "A版"));
    let pinned = config::read(|config| config.value("pinnedMods")[OPERATOR].clone());
    assert_eq!(pinned, json!([format!("{ART}›红_色"), format!("{BATTLE}›我的 Chibi")]));
}

#[test]
fn a_reload_keeps_unrelated_bundles_and_survives_a_lost_answer() {
    let fixture = Fixture::started();
    fixture.import("澄闪 · 夏卉 FA394 · 立绘（A版）", &PACK[..1], OPERATOR);
    fixture.import("澄闪 · 原皮 · 立绘（C版）", &[("illust_char_377_gdglow_2.png", BASE)], OPERATOR);
    let art = named(ART, "A版");
    assert!(reload_mod(&art).is_err(), "the game does not run");
    let base = fixture.on();
    assert!(base.is_empty());
    let versions = layout::all_versions(&fixture.library.mods).unwrap();
    let other = versions.iter().find(|it| it.mod_name.starts_with(STAGE)).unwrap().mod_name.clone();
    assert_done(use_versions(using(&[art.clone(), ModName::new(OPERATOR, other)])));
    fixture.run();
    fixture.control(|control| control.lose_answer = true);
    let result = reload_mod(&art).unwrap();
    assert!(result.auto_reloaded && result.refresh_required);
    assert_eq!(result.bundle_count, 1);
    fixture.control(|control| {
        assert_eq!(control.patches, [[SKIN]]);
        control.lose_answer = false;
    });
    let patch = PathBuf::from(fixture.control(|control| control.last_patch.clone()));
    assert!(patch.exists(), "the runtime still reads an accepted patch");
    let index: Value = serde_json::from_slice(&fs::read(patch.with_file_name("bundle-index.json")).unwrap()).unwrap();
    let bundles: Vec<_> = index["bundles"].as_array().unwrap().iter().map(|it| it["logical"].as_str().unwrap()).collect();
    assert_eq!(bundles, [BASE, SKIN]);
    let folders = || fs::read_dir(fixture.bundles.join("reloads")).unwrap().count();
    assert_eq!(folders(), 1, "the scope of a patch is removed");
    // Files that change while the patch is built are not handed over, nor does an old runtime get one.
    let file = versions.iter().find(|it| it.mod_name == art.mod_name).unwrap().path.with_file_name("A版");
    let file = files::inspect(&file).unwrap().resources[0].path.clone();
    fixture.control(|control| control.edit_while_building = Some(file));
    assert_eq!(error_code(&reload_mod(&art).unwrap_err()), None);
    fixture.control(|control| {
        control.edit_while_building = None;
        control.protocol = 1;
    });
    assert!(reload_mod(&art).is_err());
    assert_eq!((folders(), PathBuf::from(fixture.control(|control| control.last_patch.clone()))), (1, patch));
    // A patch the game may have taken is told apart from one that was never sent.
    fixture.control(|control| {
        control.protocol = 2;
        control.reject_patch = true;
    });
    assert_eq!(error_code(&reload_mod(&art).unwrap_err()), Some(PATCH_SENT));
}

#[test]
fn a_launch_does_the_work_of_what_changed() {
    let fixture = Fixture::started();
    fixture.import_pair(&PACK);
    assert_done(use_versions(using(&[named(ART, "A版"), named(BATTLE, "A版")])));
    let id = ModIds::load(&fixture.library.mods).of(&fixture.folder(ART, "A版"));
    fixture.control(|control| control.skipped_mods = vec![json!({ "mod": id, "missing": ["x.png"] })]);
    let builds = || fixture.control(|control| control.builds.len());
    let first = prepare_loader().unwrap();
    assert!(!first.cached && first.notice.unwrap().contains(ART));
    assert_eq!((builds(), first.bundle_count, first.resource_count), (1, 1, 3));
    let state: Value = serde_json::from_slice(&fs::read(fixture.bundles.join(".qaqr-build-state.json")).unwrap()).unwrap();
    assert_eq!(state["schemaVersion"], 3);
    assert_eq!(state["buildGeneration"], "incremental-bundle-build-v7");
    assert_eq!(state["resourceFingerprint"], deployment::fingerprint(&paths().destination));
    assert_eq!(state["skippedMods"][0]["missing"], json!(["x.png"]));
    assert!(state.get("building").is_none());
    let request = fixture.control(|control| control.builds[0].clone());
    assert_eq!(request["skipUnboundMods"], true);
    assert_eq!(request["quality"]["enabled"], true);
    assert_eq!(request["characterIds"], json!(["char_377_gdglow"]));
    // Mods that were left out are tried again only for another version of the game.
    fixture.control(|control| control.skipped_mods.clear());
    launch().unwrap();
    let version = paths().game.unwrap().with_file_name("Arknights_Data").join("PersistentData").join("Bundles");
    fs::create_dir_all(&version).unwrap();
    fs::write(version.join("hot_update_list.json"), r#"{"versionId":"26-12-05","x":[]}"#).unwrap();
    let count = builds();
    launch().unwrap();
    assert_eq!(builds(), count + 1);
    // Nothing changed: the loader starts what is there, and no worker runs.
    fixture.control(|control| control.calls.clear());
    let launched = launch().unwrap();
    assert_eq!((builds(), launched.notice), (count + 1, None));
    let calls = fixture.control(|control| control.calls.iter().map(|call| call[0].clone()).collect::<Vec<_>>());
    assert_eq!(calls, ["--status", "--launch"]);
    assert!(prepare_loader().unwrap().cached);
    // A build the loader refuses is made again before anything is started.
    fixture.control(|control| control.reject_manifest = true);
    launch().unwrap();
    assert_eq!(builds(), count + 2);
    // Another version in use, another choice of enhancement.
    let (approval, _) = assert_confirm(use_versions(using(&[named(ART, "B版")])));
    assert_done(use_versions(UseVersions { approval: Some(approval), ..using(&[named(ART, "B版")]) }));
    assert!(!prepare_loader().unwrap().cached);
    let change = Some(quality::QualityChange::Global { enabled: false });
    quality::state(&quality::QualityRequest { change, ..Default::default() }).unwrap();
    assert!(!prepare_loader().unwrap().cached);
    assert_eq!(builds(), count + 4);
    fixture.control(|control| control.running = true);
    assert!(prepare_loader().is_err());
}
