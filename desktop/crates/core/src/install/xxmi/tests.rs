use std::sync::{Arc, Mutex, atomic::{AtomicBool, AtomicUsize, Ordering}};

use super::*;
use crate::install::{
    component_updates::InstalledPackage,
    mi_forks::FORK_MARK,
    official_packages::tests::offline_package,
    variants::tests::{bundle, core_repair, numbered},
};
use ImporterPart::{Core, Runtime};

/// The repaired builds of one part. An update brings the next one.
struct Fork {
    held: Mutex<Bundle>,
    next: Bundle,
}

impl ComponentPackage for Fork {
    fn active(&self) -> Result<Bundle> {
        Ok(self.held.lock().unwrap().clone())
    }
    fn check(&self, _force: bool) {}
    fn state(&self, _current: Option<&str>) -> PackageUpdates {
        PackageUpdates { latest: self.next.manifest.version.clone(), update_available: true, ..Default::default() }
    }
    fn update(&self, _current: Option<&str>) -> Result<InstalledPackage> {
        *self.held.lock().unwrap() = self.next.clone();
        let version = self.next.manifest.version.clone().unwrap();
        Ok(InstalledPackage { version, source_commit: self.next.manifest.source_commit.clone() })
    }
}

struct Fixture {
    importers: Importers,
    root: PathBuf,
    running: Arc<AtomicBool>,
    _folder: tempfile::TempDir,
}

fn repaired(version: u32) -> Vec<u8> {
    let mark: Vec<u8> = FORK_MARK.encode_utf16().flat_map(u16::to_le_bytes).collect();
    [mark, numbered("", [1, 4, version])].concat()
}

/// `core` is the version of the official Core that is already downloaded. The repair is made for 1.4.8.
fn fixture(core: &'static str) -> Fixture {
    let folder = tempfile::tempdir().unwrap();
    let base = paths::resolve(folder.path());
    let root = base.join("EFMI");
    let runtime = |version: u32| {
        let files = [(RUNTIME.to_owned(), repaired(version))];
        let extra = json!({ "activityProtocol": 1, "compatibleRuntimeHashes": [] });
        bundle(&base.join(format!("fork/{version}")), Some(&format!("1.4.{version}.0")), &files, extra)
    };
    let fork = |held: Bundle, next: Bundle| -> &'static Fork { Box::leak(Box::new(Fork { held: Mutex::new(held), next })) };
    let core_fork = core_repair(&base.join("fork/core"));
    let forks = [fork(runtime(6), runtime(7)), fork(core_fork.clone(), core_fork)];

    let script = format!("[Constants]\nglobal $version = {}\n", core.replacen('.', "_", 1).replace('.', "").replace('_', "."));
    let shaders = "Core/EFMI/Shaders/MergedSkeleton_InstanceConfigOverrider_ConstantBuffer.hlsl";
    let files: [(&str, &[u8]); 4] = [
        ("d3dx.ini", b"[Loader]\r\n"),
        ("Core/EFMI/main.ini", script.as_bytes()),
        ("Core/EFMI/MergedSkeleton.ini", b"official core 0\r\n"),
        (shaders, b"official core 1\r\n"),
    ];
    let leak = |package: OfficialPackage| -> &'static OfficialPackage { Box::leak(Box::new(package)) };
    let official = [
        leak(offline_package("XXMI", &base.join("official"), &[("1.4.6", &[(RUNTIME, &numbered("official", [1, 4, 6]))])])),
        leak(offline_package("EFMI", &base.join("official"), &[(core, &files)])),
    ];
    let running = Arc::new(AtomicBool::new(false));
    let importers = Importers {
        root: Box::new({
            let root = root.clone();
            move |_| Ok(root.clone())
        }),
        official: Box::new(move |name| official.into_iter().find(|package| package.name() == name)),
        fork: Box::new(move |part| forks[usize::from(part == Core)]),
        running: Box::new({
            let running = running.clone();
            move |_| Ok(running.load(Ordering::SeqCst).then(|| "Endfield.exe".into()))
        }),
        variants: Variants {
            installation: Box::new({
                let root = root.clone();
                move |game_id| installed_in(root.clone(), game_id)
            }),
            official_runtime: Box::new(move || downloaded_runtime(official[0])),
            runtime: Box::new(move || forks[0].active()),
            core: Box::new(move || forks[1].active()),
        },
    };
    Fixture { importers, root, running, _folder: folder }
}

impl Fixture {
    fn local(&self, part: ImporterPart) -> (LocalKind, String) {
        let local = self.importers.entry(ENDFIELD, part).unwrap().local;
        (local.kind, local.version.unwrap_or_default())
    }
    fn entry(&self, part: ImporterPart) -> ImporterComponent {
        self.importers.entry(ENDFIELD, part).unwrap()
    }
    fn change(&self, part: ImporterPart, variant: Variant) {
        self.importers.change(ENDFIELD, part, variant, false).unwrap();
    }
}

#[test]
fn an_importer_is_installed_with_the_repairs_and_an_existing_one_keeps_its_variants() {
    let _alone = crate::support::testing::exclusive();
    let test = fixture("1.4.8");
    let status = test.importers.read(ENDFIELD).unwrap();
    assert_eq!((status.installed, status.components.len(), status.root.as_ref()), (false, 0, Some(&test.root)));
    test.importers.install(ENDFIELD).unwrap();
    assert_eq!(test.local(Runtime), (LocalKind::Fork, "1.4.6.0".into()));
    assert_eq!(test.local(Core), (LocalKind::Fork, "1.4.8.2".into()));
    assert!(test.root.join("Mods").is_dir());
    let status = test.importers.read(ENDFIELD).unwrap();
    let rows: Vec<_> = status.components.iter().map(|part| (part.updates.id.as_str(), part.updates.installed.as_str())).collect();
    assert_eq!(rows, [("XXMI", "1.4.6"), ("EFMI", "1.4.8")], "beside a repaired runtime the downloaded one counts");
    assert!(status.components.iter().all(|part| part.fork_updates.is_some() && !part.updates.update_available));

    // What is missing comes back, and both variants stay.
    test.change(Runtime, Variant::Official);
    fs::remove_file(test.root.join("Core/EFMI/MergedSkeleton.ini")).unwrap();
    test.importers.install(ENDFIELD).unwrap();
    assert_eq!(test.local(Runtime), (LocalKind::Official, "1.4.6".into()));
    assert!(test.root.join("Core/EFMI/MergedSkeleton.ini").is_file());
    test.change(Core, Variant::Fork);
    test.importers.install(ENDFIELD).unwrap();
    assert_eq!(test.local(Core).0, LocalKind::Fork);
}

#[test]
fn a_new_core_gets_the_repair_back_only_when_it_is_made_for_it() {
    let _alone = crate::support::testing::exclusive();
    for (version, kind) in [("1.4.8", LocalKind::Fork), ("1.4.9", LocalKind::Official)] {
        let test = fixture(version);
        test.importers.install(ENDFIELD).unwrap();
        test.change(Core, Variant::Fork);
        let entry = test.entry(Core);
        assert_eq!(test.importers.update_official(ENDFIELD, &entry).unwrap(), OfficialUpdate { version: version.into() });
        assert_eq!(test.local(Core).0, kind, "{version}");
        assert_eq!(files::installed_version(&test.root, ENDFIELD).as_deref(), Some(version));
        // Beside a repaired runtime the official one is only kept.
        test.importers.update_official(ENDFIELD, &test.entry(Runtime)).unwrap();
        assert_eq!(test.local(Runtime).0, LocalKind::Fork);
    }
}

#[test]
fn a_new_repair_replaces_the_one_in_use_and_nothing_else() {
    let _alone = crate::support::testing::exclusive();
    let test = fixture("1.4.8");
    test.importers.install(ENDFIELD).unwrap();
    let updated = test.importers.update_fork(ENDFIELD, &test.entry(Runtime)).unwrap();
    assert_eq!(updated, ForkUpdate { version: "1.4.7.0".into(), applied: true });
    assert_eq!(test.local(Runtime), (LocalKind::Fork, "1.4.7.0".into()));

    let test = fixture("1.4.8");
    test.importers.install(ENDFIELD).unwrap();
    test.change(Runtime, Variant::Official);
    assert!(!test.importers.update_fork(ENDFIELD, &test.entry(Runtime)).unwrap().applied);
    assert_eq!(test.local(Runtime), (LocalKind::Official, "1.4.6".into()));
    assert_eq!(test.entry(Runtime).fork.unwrap().version.as_deref(), Some("1.4.7.0"));
}

#[test]
fn a_running_game_blocks_every_change_of_its_files() {
    let _alone = crate::support::testing::exclusive();
    let test = fixture("1.4.8");
    test.running.store(true, Ordering::SeqCst);
    let message = t!("settings.mi.closeForUpdate", name = "Endfield.exe");
    assert_eq!(test.importers.install(ENDFIELD).unwrap_err().to_string(), message);
    assert!(!test.root.exists());
    test.running.store(false, Ordering::SeqCst);
    test.importers.install(ENDFIELD).unwrap();
    test.running.store(true, Ordering::SeqCst);
    let refused = [
        test.importers.change(ENDFIELD, Runtime, Variant::Official, true).unwrap_err(),
        test.importers.update_official(ENDFIELD, &test.entry(Core)).unwrap_err(),
        test.importers.update_fork(ENDFIELD, &test.entry(Runtime)).unwrap_err(),
    ];
    assert!(refused.iter().all(|error| error.to_string() == message));
    assert_eq!(test.local(Runtime), (LocalKind::Fork, "1.4.6.0".into()));
    // What only is kept for later does not touch the game's files.
    test.importers.update_official(ENDFIELD, &test.entry(Runtime)).unwrap();
}

#[test]
fn a_stored_release_of_the_earlier_manager_is_read() {
    let stored = r#"{"id":"XXMI","installed":"1.4.6","latest":"1.4.6","updateAvailable":false,"error":null,"source":"x"}"#;
    let release: OfficialRelease = serde_json::from_str(stored).unwrap();
    assert_eq!((release.installed.as_str(), release.error.as_str()), ("1.4.6", ""));
}

#[test]
fn one_operation_runs_at_a_time_and_both_ends_are_told() {
    let _alone = crate::support::testing::exclusive();
    let heard = Arc::new(AtomicUsize::new(0));
    let _subscription = COMPONENTS_CHANGED.listen({
        let heard = heard.clone();
        move |changed| {
            if changed.game_id == "nothing" && changed.source == Some(ComponentSource::Importer) {
                heard.fetch_add(1, Ordering::SeqCst);
            }
        }
    });
    let result = operate("nothing", || {
        assert!(is_busy() && heard.load(Ordering::SeqCst) == 1);
        operate("another", || Ok(()))
    });
    assert_eq!(result.unwrap_err().to_string(), t!("settings.mi.busy"));
    assert_eq!((is_busy(), heard.load(Ordering::SeqCst)), (false, 2));
}
