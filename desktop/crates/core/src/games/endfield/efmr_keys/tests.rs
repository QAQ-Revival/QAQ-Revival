use std::{cell::Cell, fs};

use super::*;
use crate::games::endfield::{control_pipe::{Failure, Listed}, efmr_control::SPEC};

const CURRENT: Option<&str> = Some("1.1.0.260");

fn group(id: &str) -> KeyGroup {
    KeyGroup { id: id.into(), title: id.replace('\\', " / "), core: false }
}

fn script(group_id: &str, section: &str, forward: &[&str], back: &[&str]) -> ScriptBinding {
    let texts = |chords: &[&str]| chords.iter().map(|chord| (*chord).to_owned()).collect();
    ScriptBinding {
        origin: Origin { group: group(group_id), file: None, section: section.into(), index: 0 },
        trigger: KeyTrigger::Toggle,
        forward: texts(forward),
        back: texts(back),
        state: None,
    }
}

fn options(changes: &[(OptionField, &str)]) -> NativeOptions {
    let mut values = vec![
        (OptionField::Shortcut(Shortcut::HudKey), "off"),
        (OptionField::Shortcut(Shortcut::ModsKey), "f11"),
        (OptionField::Shortcut(Shortcut::OutlineKey), "off"),
        (OptionField::Outline, "off"),
        (OptionField::Menu, "on"),
        (OptionField::MenuOnly, "off"),
    ];
    values.extend(changes);
    NativeOptions::with(&values)
}

const HUD: OptionField = OptionField::Shortcut(Shortcut::HudKey);
const MODS: OptionField = OptionField::Shortcut(Shortcut::ModsKey);
const OUTLINE: OptionField = OptionField::Shortcut(Shortcut::OutlineKey);

struct Page(Vec<KeyRow>, Vec<KeyConflict>);

impl Page {
    fn new(facts: Facts) -> Self {
        let (rows, conflicts) = summarize(&facts);
        Self(rows, conflicts)
    }
    fn row(&self, id: &str) -> &KeyRow {
        self.0.iter().find(|row| row.id == id).unwrap_or_else(|| panic!("no row {id}"))
    }
    fn lost_to(&self, id: &str) -> Option<&str> {
        self.row(id).disabled_by.as_deref()
    }
    fn conflict(&self, key: &str) -> (Vec<&str>, Vec<&str>) {
        let conflict = self.1.iter().find(|conflict| conflict.key == key).unwrap_or_else(|| panic!("no conflict on {key}"));
        let texts = |ids: &[String]| -> Vec<&'static str> { ids.iter().map(|id| &*id.clone().leak()).collect() };
        (texts(&conflict.disabled), texts(&conflict.together))
    }
}

fn chords(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

#[test]
fn buttons_of_other_controllers_follow_by_place() {
    for (given, expected) in [
        (&["ps_cross"][..], &["ps_cross", "xb_a", "ns_b"][..]),
        (&["ps_cross", "xb_b"], &["ps_cross", "xb_b", "ns_b"]),
        (&["xb_a"], &["xb_a", "ps_cross", "ns_b"]),
        (&["ps_touchpad"], &["ps_touchpad"]),
        (&["ctrl ps_share"], &["ctrl ps_share", "ctrl xb_back", "ctrl ns_minus"]),
    ] {
        assert_eq!(follow_pad_layout(&chords(given)), chords(expected));
    }
    let layout = KeyLayout::new(&chords(&["f7", "ps_options"]));
    assert_eq!((layout.keyboard, layout.ps, layout.xb, layout.ns), (chords(&["f7"]), chords(&["ps_options"]), chords(&["xb_start"]), chords(&["ns_plus"])));
}

#[test]
fn chords_meet_when_one_press_satisfies_both() {
    let meet = |left: &str, right: &str| {
        let (left, right) = (ChordShape::new(left), ChordShape::new(right));
        left.keys.iter().any(|key| right.keys.contains(key)) && left.is_compatible(&right)
    };
    assert!(meet("f8", "f8 no_modifiers") && meet("ctrl f8", "f8") && meet("vk_f8", "control f8"));
    assert!(!meet("ctrl f8", "f8 no_modifiers") && !meet("no_shift f8", "shift f8") && !meet("f7", "f8") && !meet("a no_b", "b a"));
}

#[test]
fn shortcuts_give_way_to_mods_and_to_each_other_in_order() {
    let facts = |changes: &[(OptionField, &str)], chord: &str| Facts {
        options: options(changes),
        scripts: vec![script(r"a\b", "keyswap", &[chord], &[])],
        ..Default::default()
    };
    let page = Page::new(facts(&[(MODS, "f8")], "f8"));
    assert_eq!(page.lost_to("framework:mods_key"), Some(r"mod:a\b:keyswap"));
    assert_eq!(page.conflict("f8"), (vec!["framework:mods_key"], vec![r"mod:a\b:keyswap"]));
    // A chord with a modifier claims nothing and is not pressed by the key alone.
    let page = Page::new(facts(&[(MODS, "f8")], "ctrl f8"));
    assert!(page.lost_to("framework:mods_key").is_none() && page.1.is_empty());
    let page = Page::new(Facts { menu_only: true, ..facts(&[(MODS, "f8")], "f8") });
    assert_eq!(page.row(r"mod:a\b:keyswap").inactive, Some(Inactive::MenuOnly));
    assert!(page.lost_to("framework:mods_key").is_none() && page.1.is_empty());
    let page = Page::new(facts(&[(HUD, "f7"), (MODS, "f7"), (OptionField::Outline, "on"), (OUTLINE, "f7")], "f1"));
    assert_eq!(page.lost_to("framework:hud_key"), None);
    assert_eq!([page.lost_to("framework:mods_key"), page.lost_to("framework:outline_key")], [Some("framework:hud_key"); 2]);
    assert_eq!(page.row("framework:hud_escape").chords, ["escape"]);
}

#[test]
fn the_camera_gives_way_except_for_movement() {
    let key = |key: &str, active| native_camera::CameraKey { key: key.into(), active };
    let camera = |enabled| CameraKeys {
        exists: true,
        enabled,
        pad_toggle: true,
        actions: [
            (CameraAction::Toggle, key("f7", true)),
            (CameraAction::Hold, key("f9", true)),
            (CameraAction::Forward, key("w", true)),
            (CameraAction::FocusCloser, key("prior", false)),
        ]
        .into(),
        ..Default::default()
    };
    let page = |options, enabled| {
        Page::new(Facts { options, camera: camera(enabled), scripts: vec![script(r"a\b", "keyw", &["w"], &[])], ..Default::default() })
    };
    let on = page(options(&[(OptionField::Outline, "on"), (OUTLINE, "f9")]), true);
    assert_eq!(on.lost_to("camera:hold"), Some("framework:outline_key"));
    assert_eq!(on.row("camera:focus_closer").inactive, Some(Inactive::Dof));
    assert_eq!(on.conflict("w"), (vec![], vec![r"mod:a\b:keyw", "camera:forward"]));
    assert_eq!(page(options(&[(OUTLINE, "f9")]), true).lost_to("camera:hold"), None);
    // Where the key also switches the outline on it is taken either way.
    let mut saves = options(&[(OUTLINE, "f9")]);
    saves.outline_saved = true;
    let saved = page(saves, true);
    assert_eq!((saved.row("framework:outline_key").inactive, saved.lost_to("camera:hold")), (None, Some("framework:outline_key")));
    assert!(matches!(saved.row("framework:outline_key").subject, KeySubject::Framework { persists: true, .. }));
    let off = page(options(&[]), false);
    assert!(off.1.is_empty() && off.row("camera:pad:pad_toggle").inactive == Some(Inactive::CameraOff));
}

#[test]
fn reload_stays_beside_a_mod_and_captures_show_with_hunting() {
    let toggle = Binding { event: "toggle".into(), chords: chords(&["f6", "ps_options"]), ..Default::default() };
    let facts = |menu| Facts {
        options: options(&[(HUD, "f6"), (OptionField::Menu, menu)]),
        scripts: vec![script(r"a\b", "keyone", &["f5"], &[]), script("c", "keytwo", &["f5"], &["f10"])],
        menus: vec![MenuBindings {
            origin: Origin { group: group(r"a\b"), file: None, section: "nativemenuwardrobe".into(), index: 0 },
            bindings: vec![toggle.clone()],
            state: None,
        }],
        ..Default::default()
    };
    let page = Page::new(facts("on"));
    assert_eq!(page.conflict("f5"), (vec![], vec![r"mod:a\b:keyone", "mod:c:keytwo"]));
    assert_eq!(page.conflict("f10"), (vec![], vec!["mod:c:keytwo", "framework:reload"]));
    let menu = r"menu:a\b:nativemenuwardrobe:0";
    assert_eq!((page.lost_to("framework:hud_key"), &page.row(menu).layout.xb), (Some(menu), &chords(&["xb_start"])));
    let page = Page::new(facts("off"));
    assert_eq!((page.lost_to("framework:hud_key"), page.row(menu).inactive), (None, Some(Inactive::MenuOff)));
    assert!(page.0.iter().all(|row| row.id != "framework:capture"));
    let hunting = Facts { options: options(&[]), hunting: true, scripts: vec![script(r"a\b", "keyf8", &["f8"], &[])], ..Default::default() };
    assert_eq!(Page::new(hunting).conflict("f8"), (vec![], vec![r"mod:a\b:keyf8", "framework:capture"]));
}

#[test]
fn a_second_section_of_a_name_has_its_own_row() {
    let scripts = vec![script("a", "keyx", &["f1"], &[]), script("a", "keyx", &["f2"], &[]), script("a", "keyx", &["f3"], &[])];
    let page = Page::new(Facts { options: options(&[]), scripts, ..Default::default() });
    assert_eq!(page.0[..3].iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["mod:a:keyx", "mod:a:keyx#2", "mod:a:keyx#3"]);
}

struct Folder(tempfile::TempDir);

impl Folder {
    fn new() -> Self {
        // The real path: what a link leads out of the folder is not loaded.
        let real = fs::canonicalize(std::env::temp_dir()).unwrap();
        Self(tempfile::tempdir_in(real.to_string_lossy().trim_start_matches(r"\\?\")).unwrap())
    }
    fn root(&self) -> &Path {
        self.0.path()
    }
    fn write(&self, file: &str, text: &str) {
        let file = self.root().join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    fn sections(&self) -> Vec<String> {
        let mut names: Vec<_> = disk_keys(self.root()).0.into_iter().map(|script| script.origin.section).collect();
        names.sort();
        names
    }
}

#[test]
fn scripts_on_disk_are_read_as_the_runtime_loads_them() {
    let folder = Folder::new();
    folder.write("d3dx.ini", "[Include]\ninclude_recursive = Mods\nexclude_recursive = DISABLED*\n");
    folder.write("Mods/佩丽卡/Coat/coat.ini", "namespace = Coat\\Main\n[KeySwap]\nkey = VK_F5\nback = f4\ntype = cycle\n$swap = 0,1\n[KeyNothing]\n$a=1\n[PresetA]\nkey=f3\n");
    folder.write("Mods/佩丽卡/Coat/ef-vulkan.mod", "version=1\nrequires=base-textures,menu\nentry=menu.ini\n");
    folder.write("Mods/佩丽卡/Coat/menu.efvk", "[NativeMenuWardrobe]\nactive=1\ntoggle = f7, ps_options\nshortcut = 2, ctrl 1\nmove = -20, 0, ps_dpad_left\n");
    folder.write("Mods/佩丽卡/Coat/menu.ini", "[KeyOld]\nkey = f2\n");
    folder.write("Mods/佩丽卡/DISABLED_Old/old.ini", "[KeyGone]\nkey = f1\n");
    folder.write("Mods/佩丽卡/Coat/legacy.ini", "[NativeMenuIgnored]\ntoggle = f8\n");
    folder.write("Core/EFMI/library.ini", "[KeyLibrary]\nkey = no_modifiers f12\n");
    let (scripts, menus, namespaces) = disk_keys(folder.root());
    let shown: Vec<_> = scripts.iter().map(|item| (item.origin.group.title.as_str(), item.origin.section.as_str(), item.trigger, item.forward.join("|"), item.back.join("|"))).collect();
    assert_eq!(shown, [
        ("佩丽卡 / Coat", "keyswap", KeyTrigger::Cycle, "vk_f5".into(), "f4".into()),
        (r"Core\EFMI", "keylibrary", KeyTrigger::Activate, "no_modifiers f12".into(), String::new()),
    ]);
    let bindings: Vec<_> = menus[0].bindings.iter().map(|item| (item.event.as_str(), item.chords.join("|"), item.page.as_ref().and_then(page_text), item.dx.zip(item.dy))).collect();
    assert_eq!((menus.len(), bindings), (1, vec![
        ("toggle", "f7|ps_options".into(), None, None),
        ("shortcut", "ctrl 1".into(), Some("2".into()), None),
        ("move", "ps_dpad_left".into(), None, Some((-20., 0.))),
        ("primary", "lbutton".into(), None, None),
        ("secondary", "rbutton".into(), None, None),
        ("close", "escape".into(), None, None),
    ]));
    let key = |index, scope: &str| ScriptKey { index, scope: scope.into(), section: "keyx".into(), current: Some(0), ..Default::default() };
    let live = live_scripts(Groups::of(folder.root()), &[key(0, r"coat\main"), key(1, r"mods\佩丽卡\other\x.ini"), key(2, "elsewhere")], &[], &namespaces);
    assert_eq!(live.iter().map(|item| item.origin.group.title.as_str()).collect::<Vec<_>>(), ["佩丽卡 / Coat", "佩丽卡 / other", "elsewhere"]);
}

#[test]
fn a_library_sorted_into_tabs_names_the_mod_without_its_tab() {
    let folder = Folder::new();
    folder.write("Mods/.qaqr-layout.json", "{\"version\":3}");
    let groups = Groups::of(folder.root());
    let group = groups.of_file(r"Mods\角色\佩丽卡\Coat\coat.ini");
    assert_eq!((group.id.as_str(), group.title.as_str()), (r"角色\佩丽卡\coat", "佩丽卡 / Coat"));
    assert_eq!(groups.of_file(r"mods\_场景与载具_\载具\船\Red\a.ini").title, "船 / Red");
    assert_eq!(groups.of_file(r"Mods\角色\loose.ini").title, "loose.ini");
}

#[test]
fn one_bad_member_keeps_a_whole_package_from_loading() {
    let folder = Folder::new();
    let put = |name: &str, text: &str| folder.write(&format!("Mods/A/Pack/{name}"), text);
    let manifest = "version=1\nrequires=base-textures,entry-parts,menu,menu-input\nentry=a.ini\npart=pieces/z.efpart\npart=pieces/a.efpart\nentry=b.ini\n";
    folder.write("d3dx.ini", "[Include]\nexclude_recursive=legacy.vkini\nexclude_recursive=archive[12].ini\n");
    for (name, text) in [
        ("a.ini", "[KeyOld]\nkey=f2"),
        ("a.vkini", "[KeyVk]\nkey=f3"),
        ("a.efvk", "namespace=Pack\n[KeyFromEntry]"),
        ("pieces/z.efpart", "\u{feff}key=f4 ; inline\n[NativeMenuPanel]\nactive=1"),
        ("pieces/a.efpart", "active_shortcut=0, ctrl f5\nprimary=space\n[KeyFromPart]\nkey=f6"),
        ("pieces/unused.efpart", "[KeyOrphan]\nkey=f7"),
        ("b.ini", "[KeySecond]\nkey=f8"),
        ("b.efvk", "[KeyNew]\nkey=f9"),
        ("orphan.efvk", "[KeyOrphan]\nkey=f7"),
        ("legacy.ini", "[KeyLegacy]\nkey=f1"),
        ("legacy.vkini", "[KeySkipped]\nkey=f2"),
        ("ARCHIVE1.ini", "[KeySkipped]\nkey=f2"),
        ("DISABLED-pack/x.ini", "[KeySkipped]\nkey=f2"),
        (".hidden/x.ini", "[KeySkipped]\nkey=f2"),
        ("off.ini", "condition = 0\n[KeySkipped]\nkey=f2"),
        ("nested/ef-vulkan.mod", "invalid"),
        ("nested/x.efpart", "[KeyNested]\nkey=f3"),
        ("pieces/invalid.efpart", "namespace=other\n[KeyInvalid]\nkey=f3"),
    ] {
        put(name, text);
    }
    let fallback = ["keylegacy", "keysecond", "keyvk"];
    assert_eq!(folder.sections(), fallback);
    for bad in ["missing.efpart", "nested/x.efpart", "pieces/invalid.efpart", "pieces/a.efpart", "../away.efpart"] {
        put("ef-vulkan.mod", &format!("{manifest}part={bad}"));
        assert_eq!(folder.sections(), fallback, "{bad}");
    }
    for replaced in [("entry-parts", "unknown"), ("entry-parts,", "")] {
        put("ef-vulkan.mod", &manifest.replace(replaced.0, replaced.1));
        assert_eq!(folder.sections(), fallback);
    }
    put("ef-vulkan.mod", manifest);
    assert_eq!(folder.sections(), ["keyfromentry", "keyfrompart", "keylegacy", "keynew"]);
    let (scripts, menus, _) = disk_keys(folder.root());
    let find = |name: &str| scripts.iter().find(|script| script.origin.section == name).unwrap();
    assert_eq!(find("keyfromentry").forward, ["f4"]);
    assert_eq!(find("keyfrompart").origin.file.as_deref(), Some(r"Mods\A\Pack\pieces\a.efpart"));
    assert_eq!(menus[0].bindings.iter().map(|item| item.chords.join("|")).collect::<Vec<_>>(), ["ctrl f5", "space", "rbutton", "escape"]);
}

#[test]
fn an_include_loads_once_and_can_name_what_a_search_skips() {
    let folder = Folder::new();
    folder.write("d3dx.ini", "[Include]\ninclude_recursive=Mods/Pack\ninclude=Mods/Pack/pinned.ini\nexclude_recursive=pinned.*");
    folder.write("Mods/other.ini", "[KeyOther]\nkey=f4");
    folder.write("Mods/Pack/pinned.ini", "[KeyOld]\nkey=f5");
    folder.write("Mods/Pack/pinned.vkini", "[KeyExplicit]\nkey=f6");
    folder.write("Mods/Pack/add.ini", "[IncludeMore]\ninclude_recursive=../../extra\ninclude=base.efpart");
    folder.write("Mods/Pack/base.efpart", "[KeyPart]\nkey=f9");
    folder.write("extra/file.ini", "[Include]\ninclude_recursive=../Mods/Pack\n[KeyExtra]\nkey=f8");
    let scripts = disk_keys(folder.root()).0;
    assert_eq!(scripts.iter().map(|script| script.origin.section.as_str()).collect::<Vec<_>>(), ["keyexplicit", "keyextra"]);
}

type Answered<T> = std::result::Result<T, Failure>;

struct Game {
    hotkeys: Answered<Value>,
    list: Answered<Value>,
    listed: Cell<usize>,
}

impl Game {
    fn new(hotkeys: Answered<Value>, list: Answered<Value>) -> Self {
        Self { hotkeys, list, listed: Cell::new(0) }
    }
}

fn remote(error: &str) -> Failure {
    Failure::Remote { error: error.into(), reason: None, detail: None }
}

impl LiveKeys for Game {
    fn hotkeys(&self) -> std::result::Result<Option<HotkeySnapshot>, ControlError> {
        self.hotkeys.clone().map(|reply| serde_json::from_value(reply).ok()).map_err(|failure| SPEC.error(failure))
    }
    fn list(&self) -> std::result::Result<Listed, ControlError> {
        self.listed.set(self.listed.get() + 1);
        let status = serde_json::from_value(json!({ "menuOnly": true, "hidden": true })).unwrap();
        self.list.clone().map(|list| Listed { status, list: serde_json::from_value(list).unwrap() }).map_err(|failure| SPEC.error(failure))
    }
}

fn snapshot() -> Value {
    let key = |index: u32| json!({ "index": index, "scope": "shared", "section": "keyswap", "file": index, "type": "cycle", "keys": ["f7"], "back": [], "current": 0, "steps": 2, "on": false });
    json!({
        "generation": 42, "hidden": false, "menuOnly": false, "menu": true, "outline": true,
        "camera": { "present": true, "enabled": true, "padToggle": true, "dof": false, "path": false },
        "files": [r"Mods\A\New\Parts\a.efpart", r"Mods\A\New\b.efvk", r"Mods\B\Panel\menu.efpart"],
        "keys": [key(0), key(1)],
        "menus": [{ "index": 0, "scope": "shared", "section": "nativemenufoo", "file": 2, "active": false, "open": false, "page": 1, "bindings": [
            { "event": "active_shortcut", "page": 0, "chords": ["f6", "ps_options", "xb_start", "ns_plus"], "enabled": false },
            { "event": "move", "chords": ["ctrl right"], "dx": 25, "dy": 0, "enabled": false },
        ] }],
        "shortcuts": [
            { "id": "framework:hud_key", "key": "f6", "disabledBy": { "menu": 0, "binding": 0 } },
            { "id": "framework:mods_key", "key": "f7", "disabledBy": { "key": 1 } },
            { "id": "framework:outline_key", "key": "f9", "disabledBy": null },
            { "id": "camera:hold", "key": "f9", "disabledBy": { "row": "framework:outline_key" } },
            { "id": "camera:toggle", "key": "f7", "disabledBy": null },
        ],
    })
}

fn saved(row: &KeyRow) -> &str {
    row.edit.as_ref().unwrap().value()
}

#[test]
fn a_running_game_tells_its_keys_beside_the_saved_ones() {
    let folder = Folder::new();
    folder.write("efmr-options.ini", "[native]\nmenu_only=on\nmenu=off\nhud_key=f8");
    folder.write("efmr-camera.ini", "[camera]\nenabled=on\nhold=f6");
    folder.write("Mods/A/Old/mod.ini", "namespace=shared\n[KeyGhost]\nkey=f6");
    let game = Game::new(Ok(snapshot()), Err(Failure::NotRunning));
    let data = read_hotkeys(folder.root(), Some("1.1.0.258"), &game);
    assert_eq!((data.source, data.generation, data.menu_only, data.runtime_menu_only, game.listed.get()), (KeyOrigin::Game, Some(42), true, Some(false), 0));
    let page = Page(data.rows, data.conflicts);
    let mods: Vec<_> = page.0.iter().filter(|row| row.source() == KeySource::Mod).collect();
    assert_eq!(mods.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), [r"mod:a\new:keyswap", r"mod:a\new:keyswap#2", r"menu:b\panel:nativemenufoo:0", r"menu:b\panel:nativemenufoo:1"]);
    let KeySubject::Mod { file, group, key: ModKeyKind::Menu { page: opens, state, .. }, .. } = &mods[2].subject else { unreachable!() };
    assert_eq!((file.as_deref(), group.title.as_str(), opens.as_deref()), (Some(r"Mods\B\Panel\menu.efpart"), "B / Panel", Some("0")));
    assert_eq!((state.as_ref().unwrap().enabled, mods[2].is_active()), (Some(false), true));
    let hud = page.row("framework:hud_key");
    assert_eq!((hud.chords.as_slice(), saved(hud), hud.disabled_by.as_deref()), (&chords(&["f6 no_modifiers"])[..], "f8", Some(mods[2].id.as_str())));
    let hold = page.row("camera:hold");
    assert_eq!((hold.chords.as_slice(), saved(hold), hold.disabled_by.as_deref()), (&chords(&["f9"])[..], "f6", Some("framework:outline_key")));
    assert_eq!((page.lost_to("framework:mods_key"), page.lost_to("camera:toggle")), (Some(mods[1].id.as_str()), None));
    assert_eq!(page.conflict("f6").0, ["framework:hud_key"]);
}

#[test]
fn an_older_game_gives_its_script_keys_and_an_unreachable_one_is_asked_once() {
    let folder = Folder::new();
    folder.write("Mods/A/B/old.ini", "namespace=custom\n[KeyFile]\nkey=f6");
    folder.write("Mods/A/B/ef-vulkan.mod", "version=1\nrequires=base-textures,menu\nentry=menu.ini");
    folder.write("Mods/A/B/menu.efvk", "[NativeMenuA]\nactive=1\ntoggle=f5");
    let list = json!({ "keys": [{ "index": 0, "scope": "custom", "section": "keygame", "type": "toggle", "keys": ["f9"], "back": [], "on": true }] });
    let load = |game: &Game| read_hotkeys(folder.root(), Some("1.1.0.257"), game);
    let data = load(&Game::new(Err(remote("unknown_command")), Ok(list.clone())));
    assert_eq!((data.source, data.generation, data.hidden), (KeyOrigin::List, None, true));
    let page = Page(data.rows, data.conflicts);
    assert_eq!(page.row(r"mod:a\b:keygame").inactive, Some(Inactive::MenuOnly));
    assert!(matches!(&page.row(r"menu:a\b:nativemenua:0").subject, KeySubject::Mod { file: Some(file), .. } if file == r"Mods\A\B\menu.efvk"));
    let data = load(&Game::new(Err(remote("unknown_command")), Err(remote("too_large"))));
    assert_eq!((data.source, data.too_large), (KeyOrigin::Disk, true));
    assert!(data.rows.iter().any(|row| row.id == r"mod:a\b:keyfile"));
    let mut partial = list;
    partial["truncated"] = json!(true);
    partial["totalKeys"] = json!(2);
    assert_eq!(load(&Game::new(Err(remote("too_large")), Ok(partial))).source, KeyOrigin::Disk);
    let gone = Game::new(Err(Failure::NotRunning), Err(Failure::NotRunning));
    assert_eq!((load(&gone).source, gone.listed.get()), (KeyOrigin::Disk, 0));
}

#[test]
fn gamepad_rows_show_what_the_game_uses_and_what_is_saved() {
    let folder = Folder::new();
    folder.write("efmr-camera.ini", "[camera]\npad_toggle=off\npad_chord=x+y\npad_rise=b\npad_move=right\npad_turn=left\n");
    let mut info = snapshot();
    let mut pad: Map<String, Value> = PadField::ALL.map(|field| (field.name().to_owned(), json!(field.default_value()))).into_iter().collect();
    for (field, value) in [("pad_chord", "a+rt"), ("pad_rise", "a"), ("pad_zoom_out", "off")] {
        pad.insert(field.into(), json!(value));
    }
    info["camera"]["pad"] = Value::Object(pad);
    let load = |info: &Value, version| {
        let data = read_hotkeys(folder.root(), Some(version), &Game::new(Ok(info.clone()), Err(Failure::NotRunning)));
        Page(data.rows, data.conflicts)
    };
    let page = load(&info, "1.1.0.261");
    let shown = |page: &Page, id: &str| {
        let row = page.row(&format!("camera:pad:{id}"));
        (row.key.clone().unwrap(), saved(row).to_owned())
    };
    assert_eq!(shown(&page, "pad_toggle"), ("on".into(), "off".into()));
    assert_eq!(shown(&page, "chord"), ("a+rt".into(), "x+y".into()));
    assert_eq!(shown(&page, "zoom_out"), ("off".into(), "down".into()));
    assert_eq!(page.row("camera:pad:chord").layout.ns, ["ns_b ns_zr"]);
    assert!(page.1.iter().all(|conflict| conflict.rows.iter().all(|id| !id.starts_with("camera:pad:"))));
    // The game was started with a version that has no settings for the pad.
    info["camera"].as_object_mut().unwrap().remove("pad");
    let page = load(&info, "1.1.0.261");
    assert_eq!(shown(&page, "chord"), ("l3+r3".into(), "x+y".into()));
    assert!(matches!(page.row("camera:pad:chord").subject, KeySubject::Pad { legacy: true, .. }));
    let page = load(&info, "1.1.0.260");
    assert_eq!(page.row("camera:pad:pad_toggle").layout.ps, ["ps_l3 ps_r3"]);
    assert_eq!((page.row("camera:pad:rise").fixed, page.row("camera:pad:rise").edit.is_none()), (Some(FixedBy::Game), true));
}

#[test]
fn the_reload_key_of_a_running_older_version_is_its_fixed_one() {
    let folder = Folder::new();
    folder.write("efmr-options.ini", "[native]\nreload_key=r\n");
    let mut info = snapshot();
    info["shortcuts"] = json!([]);
    let load = |info: &Value| {
        let data = read_hotkeys(folder.root(), CURRENT, &Game::new(Ok(info.clone()), Err(Failure::NotRunning)));
        let row = data.rows.into_iter().find(|row| row.id == "framework:reload").unwrap();
        (row.key.clone().unwrap(), saved(&row).to_owned())
    };
    assert_eq!(load(&info), ("f10".into(), "r".into()));
    info["shortcuts"] = json!([{ "id": "framework:reload", "key": "p", "disabledBy": null }]);
    assert_eq!(load(&info), ("p".into(), "r".into()));
}
