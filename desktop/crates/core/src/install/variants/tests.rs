use std::sync::{Arc, Mutex};

use super::*;
use crate::games::definitions::{ENDFIELD, GENSHIN_IMPACT, STAR_RAIL, WUTHERING_WAVES, ZENLESS_ZONE_ZERO};

fn official(index: usize) -> String {
    format!("official core {index}\r\n")
}

/// Enough of a DLL to carry a version resource. Never loaded.
pub fn numbered(name: &str, version: [u32; 3]) -> Vec<u8> {
    let info = [0xfeef04bd, 0, version[0] << 16 | version[1], version[2] << 16];
    [name.as_bytes(), &info.into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>()].concat()
}

fn write(file: &Path, contents: impl AsRef<[u8]>) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, contents).unwrap();
}

/// A package with its files on disk, as the component packages hand it over.
pub fn bundle(folder: &Path, version: Option<&str>, files: &[(String, Vec<u8>)], extra: Value) -> Bundle {
    let mut bundle = Bundle::default();
    bundle.manifest.version = version.map(str::to_owned);
    bundle.manifest.source_commit = "a".repeat(40);
    bundle.manifest.other = extra.as_object().unwrap().clone();
    for (name, bytes) in files {
        write(&folder.join(name), bytes);
        bundle.files.insert(name.clone(), folder.join(name));
    }
    bundle
}

/// The repair of a Core 1.4.8, `repaired core <index>` in place of `official core <index>`.
pub fn core_repair(folder: &Path) -> Bundle {
    let mut files: Vec<_> =
        CORE_FILES.iter().enumerate().map(|(index, name)| (name.to_string(), format!("repaired core {index}").into_bytes())).collect();
    files.extend((0..2).map(|index| (format!("official/{}", CORE_FILES[index]), official(index).into_bytes())));
    let earlier = |index: usize| json!([sha256(format!("earlier fix {index}").as_bytes()), null]);
    let compatible: Map<String, Value> =
        CORE_FILES.iter().enumerate().map(|(index, name)| (name.to_string(), earlier(index))).collect();
    let extra = json!({ "compatibleFiles": compatible, "official": { "version": "1.4.8", "files": CORE_FILES[..2] } });
    bundle(folder, Some("1.4.8.2"), &files, extra)
}

struct Fixture {
    root: PathBuf,
    variants: Variants,
    /// The official runtime at hand.
    download: Arc<Mutex<Option<(&'static str, Vec<u8>)>>>,
    /// The official builds the repaired runtime's package lists, and whether there is one.
    listed: Arc<Mutex<Option<Vec<String>>>>,
    folder: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let folder = tempfile::tempdir().unwrap();
    let (root, packages) = (paths::resolve(folder.path()).join("EFMI"), folder.path().join("packages"));
    for (name, contents) in [(CONFIG, "[Constants]\n"), (RUNTIME, "official"), ("d3dx_user.ini", "state"), ("Mods/kept.ini", "mod")] {
        write(&root.join(name), contents);
    }
    for index in 0..2 {
        write(&root.join(CORE_FILES[index]), official(index));
    }
    let core = core_repair(&packages.join("core"));
    let download = Arc::new(Mutex::new(Some(("1.2.2", b"official".to_vec()))));
    let listed = Arc::new(Mutex::new(Some(vec![sha256(b"official")])));
    let variants = Variants {
        installation: Box::new({
            let root = root.clone();
            move |_| Some(root.clone())
        }),
        official_runtime: Box::new({
            let download = download.clone();
            move || download.lock().unwrap().clone().map(|(version, bytes)| OfficialRuntime { version: version.into(), bytes })
        }),
        runtime: Box::new({
            let (listed, folder) = (listed.clone(), packages.join("runtime"));
            move || {
                let hashes = listed.lock().unwrap().clone().ok_or_else(mi_forks::missing_bundle)?;
                let files = [(RUNTIME.to_owned(), b"repaired runtime".to_vec())];
                Ok(bundle(&folder, None, &files, json!({ "activityProtocol": 1, "compatibleRuntimeHashes": hashes })))
            }
        }),
        core: Box::new(move || Ok(core.clone())),
    };
    Fixture { root, variants, download, listed, folder }
}

impl Fixture {
    fn part(&self, part: ImporterPart) -> ImporterComponent {
        self.variants.components(ENDFIELD).unwrap().into_iter().find(|component| component.id == part).unwrap()
    }
    fn local(&self, part: ImporterPart) -> (LocalKind, Option<String>) {
        let local = self.part(part).local;
        (local.kind, local.version)
    }
    fn change(&self, part: ImporterPart, variant: Variant, confirmed: bool) -> Result<()> {
        self.variants.change(ENDFIELD, part, variant, confirmed)
    }
    fn refusal(&self, part: ImporterPart, variant: Variant) -> Option<&'static str> {
        error_code(&self.change(part, variant, false).unwrap_err())
    }
    fn text(&self, name: &str) -> String {
        fs::read_to_string(self.root.join(name)).unwrap()
    }
}

fn some(version: &str) -> Option<String> {
    Some(version.to_owned())
}

use ImporterPart::{Core, Runtime};

#[test]
fn a_new_installation_prefers_the_repairs_and_keeps_a_file_nobody_knows() {
    let test = fixture();
    assert_eq!(test.variants.prefer_forks(ENDFIELD, false).unwrap(), [Core]);
    assert_eq!(test.local(Runtime).0, LocalKind::Official);
    assert_eq!(test.variants.prefer_forks(ENDFIELD, true).unwrap(), [Runtime]);
    assert_eq!(test.variants.prefer_forks(ENDFIELD, true).unwrap(), []);
    write(&test.root.join(RUNTIME), "hand placed");
    assert_eq!(test.variants.prefer_forks(ENDFIELD, true).unwrap(), []);
    assert_eq!(test.text(RUNTIME), "hand placed");
}

#[test]
fn both_parts_switch_by_themselves_and_leave_everything_else_alone() {
    let test = fixture();
    assert_eq!(test.local(Runtime), (LocalKind::Official, some("1.2.2")));
    assert_eq!(test.local(Core), (LocalKind::Official, some("1.4.8")));
    test.change(Runtime, Variant::Fork, false).unwrap();
    assert_eq!((test.local(Runtime).0, test.local(Core).0), (LocalKind::Fork, LocalKind::Official));

    test.change(Core, Variant::Fork, false).unwrap();
    let core = test.part(Core);
    assert_eq!(core.local, LocalBuild { kind: LocalKind::Fork, version: some("1.4.8.2"), build: Some("a".repeat(12)) });
    assert_eq!((core.official, core.can_use_official, core.can_use_fork), (some("1.4.8"), true, false));
    for (index, name) in CORE_FILES.iter().enumerate() {
        assert_eq!(test.text(name), format!("repaired core {index}"));
    }

    test.change(Runtime, Variant::Official, false).unwrap();
    test.change(Core, Variant::Official, false).unwrap();
    assert_eq!((test.text(RUNTIME), test.text(CORE_FILES[0])), ("official".into(), official(0)));
    assert!(!test.root.join(CORE_FILES[2]).exists(), "the compiled shader of the repair would go on being used");
    assert_eq!((test.text("d3dx_user.ini"), test.text("Mods/kept.ini")), ("state".into(), "mod".into()));
    let left = walkdir::WalkDir::new(&test.root).into_iter().flatten().filter(|entry| entry.file_type().is_file()).count();
    assert_eq!(left, 6, "no backups are left");
}

#[test]
fn newer_official_files_never_keep_the_repair_out() {
    let test = fixture();
    test.change(Runtime, Variant::Fork, false).unwrap();
    test.change(Core, Variant::Fork, false).unwrap();
    // One the repair's package does not list.
    *test.download.lock().unwrap() = Some(("1.2.3", b"official next".to_vec()));
    assert_eq!(test.part(Runtime).official, some("1.2.3"));
    test.change(Runtime, Variant::Official, false).unwrap();
    let runtime = test.part(Runtime);
    assert_eq!((runtime.local.kind, runtime.local.version), (LocalKind::Official, some("1.2.3")));
    assert_eq!((runtime.can_use_fork, runtime.confirm_replace, runtime.reason), (true, false, None));

    // A new Core brings files of its own. They are in no version the manager holds, so nothing replaces them before
    // the user has agreed to lose them.
    write(&test.root.join(CORE_FILES[0]), "official next ini");
    write(&test.root.join(CORE_FILES[1]), "official next hlsl");
    write(&test.root.join("Core/EFMI/main.ini"), "[Constants]\nglobal $version = 1.49\n");
    let core = test.part(Core);
    assert_eq!((core.local.kind, core.local.version), (LocalKind::Official, some("1.4.9")));
    assert!(core.can_use_fork && core.confirm_replace);
    assert_eq!(test.variants.prefer_forks(ENDFIELD, false).unwrap(), []);
    assert_eq!(test.refusal(Core, Variant::Fork), Some(CONFIRM_REQUIRED));
    assert_eq!(test.text(CORE_FILES[0]), "official next ini");
    test.change(Core, Variant::Fork, true).unwrap();
    assert_eq!(test.local(Core).0, LocalKind::Fork);
}

#[test]
fn a_core_of_another_version_takes_the_repair_and_only_says_that_they_differ() {
    let test = fixture();
    write(&test.root.join("Core/EFMI/main.ini"), "[Constants]\nglobal $version = 1.49\n");
    let core = test.part(Core);
    assert_eq!((core.local.version, core.confirm_replace, core.reason), (some("1.4.9"), false, None));
    assert_eq!(core.note, Some(t!("settings.mi.fork.coreMismatch", fork = "1.4.8", version = "1.4.9")));
    test.change(Core, Variant::Fork, false).unwrap();
    let core = test.part(Core);
    assert_eq!((core.local.version, core.official), (some("1.4.8.2"), some("1.4.9")));
    test.change(Core, Variant::Official, false).unwrap();
    assert_eq!(test.local(Core), (LocalKind::Official, some("1.4.9")));
    write(&test.root.join("Core/EFMI/main.ini"), "[Constants]\nglobal $version = 1.48\n");
    assert_eq!(test.part(Core).note, None);
}

#[test]
fn every_importer_has_two_parts_and_only_efmi_a_repaired_core() {
    let test = fixture();
    for (game, importer, script, runtime) in [
        (ENDFIELD, "EFMI", "main.ini", true),
        (WUTHERING_WAVES, "WWMI", "WuWa-Model-Importer.ini", true),
        (GENSHIN_IMPACT, "GIMI", "main.ini", true),
        (ZENLESS_ZONE_ZERO, "ZZMI", "main.ini", false),
        (STAR_RAIL, "SRMI", "main.ini", false),
    ] {
        let name = if importer == "WWMI" { "wwmi_version" } else { "version" };
        write(&test.root.join("Core").join(importer).join(script), format!("global ${name} = 1.48\n"));
        let [first, core]: [ImporterComponent; 2] = test.variants.components(game).unwrap().try_into().unwrap();
        assert!(first.can_update_official && core.can_update_official);
        assert_eq!((first.switchable, core.switchable), (runtime, game == ENDFIELD), "{importer}");
        assert_eq!((core.local.version, core.name), (some("1.4.8"), format!("{importer}-Package")));
        if game != ENDFIELD {
            let refused = test.variants.change(game, Core, Variant::Fork, false).unwrap_err();
            assert_eq!(error_code(&refused), Some(UNSUPPORTED));
            assert!(core.source.ends_with(&format!("/{importer}-Package")), "{}", core.source);
        }
    }
    assert!(test.variants.components("arknights").is_err());
}

#[test]
fn an_earlier_repair_moves_either_way_and_unknown_files_only_when_confirmed() {
    let test = fixture();
    write(&test.root.join(CORE_FILES[0]), "earlier fix 0");
    write(&test.root.join(CORE_FILES[1]), "earlier fix 1");
    let core = test.part(Core);
    assert_eq!((core.local.kind, core.can_use_fork, core.can_use_official), (LocalKind::Outdated, true, true));
    test.change(Core, Variant::Fork, false).unwrap();

    write(&test.root.join(CORE_FILES[0]), "hand edit");
    assert_eq!(test.local(Core).0, LocalKind::Other);
    assert_eq!(test.refusal(Core, Variant::Fork), Some(UNKNOWN_CORE));
    assert_eq!(test.refusal(Core, Variant::Official), Some(CONFIRM_REQUIRED));
    assert_eq!(test.text(CORE_FILES[0]), "hand edit");
    test.change(Core, Variant::Official, true).unwrap();
    assert_eq!(test.local(Core).0, LocalKind::Official);

    write(&test.root.join(RUNTIME), "unknown runtime");
    assert_eq!(test.local(Runtime).0, LocalKind::Other);
    for variant in [Variant::Fork, Variant::Official] {
        assert_eq!(test.refusal(Runtime, variant), Some(CONFIRM_REQUIRED));
    }
    test.change(Runtime, Variant::Fork, true).unwrap();
    assert_eq!(test.local(Runtime).0, LocalKind::Fork);
}

#[test]
fn a_build_of_the_fork_with_its_mark_is_an_older_one_and_vulkan_belongs_to_the_renderer_switch() {
    let test = fixture();
    let wide = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    write(&test.root.join(RUNTIME), [wide(mi_forks::FORK_MARK), numbered("", [1, 3, 3])].concat());
    assert_eq!(test.local(Runtime), (LocalKind::Outdated, some("1.3.3.0")));
    write(&test.root.join(RUNTIME), [wide(mi_forks::FORK_MARK), wide(mi_forks::VULKAN_MARK)].concat());
    let runtime = test.part(Runtime);
    assert_eq!((runtime.local.kind, runtime.can_use_fork, runtime.can_use_official), (LocalKind::Vulkan, false, false));
    assert_eq!(runtime.reason, Some(t!("settings.mi.fork.vulkanActive")));
    assert_eq!(test.refusal(Runtime, Variant::Fork), Some(VULKAN_ACTIVE));
}

#[test]
fn without_a_download_the_way_back_to_the_official_runtime_asks_for_one() {
    let test = fixture();
    let dll = numbered("official", [1, 4, 6]);
    *test.download.lock().unwrap() = None;
    *test.listed.lock().unwrap() = Some(vec![sha256(&dll)]);
    write(&test.root.join(RUNTIME), dll);
    let runtime = test.part(Runtime);
    assert_eq!((runtime.local.kind, runtime.local.version), (LocalKind::Official, some("1.4.6")));
    assert_eq!((runtime.official, runtime.confirm_replace), (None, false));
    test.change(Runtime, Variant::Fork, false).unwrap();
    assert!(test.part(Runtime).can_use_official, "the switch stays open");
    assert_eq!(test.refusal(Runtime, Variant::Official), Some(OFFICIAL_MISSING));

    // Leaving Vulkan takes the build that is wanted, or whichever there is.
    let leave = |variant| test.variants.dx11_runtime(ENDFIELD, variant);
    assert_eq!(leave(Variant::Official).unwrap().0, Variant::Fork);
    *test.download.lock().unwrap() = Some(("1.2.2", b"official".to_vec()));
    assert_eq!(leave(Variant::Official).unwrap(), (Variant::Official, b"official".to_vec()));
    *test.listed.lock().unwrap() = None;
    assert_eq!(leave(Variant::Fork).unwrap().0, Variant::Official);
    *test.download.lock().unwrap() = None;
    assert_eq!(error_code(&leave(Variant::Fork).unwrap_err()), Some(OFFICIAL_MISSING));
}

#[test]
fn a_failed_switch_puts_back_what_it_wrote() {
    use std::os::windows::fs::OpenOptionsExt;
    let test = fixture();
    // A program that has a file open keeps it from being replaced.
    let held = fs::OpenOptions::new().read(true).share_mode(1).open(test.root.join(CORE_FILES[1])).unwrap();
    assert_eq!(test.refusal(Core, Variant::Fork), Some(mi_forks::WRITE_FAILED));
    assert_eq!(test.text(CORE_FILES[0]), official(0));
    drop(held);
    assert_eq!(test.local(Core).0, LocalKind::Official);
    assert!(test.folder.path().exists());
}
