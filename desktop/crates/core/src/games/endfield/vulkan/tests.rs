use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
};

use super::*;
use crate::install::{
    component_updates::{InstalledPackage, compare_versions},
    mi_forks::{FORK_MARK, VULKAN_MARK, load_bundle_at},
};

/// Releases of a component: the copy at hand, and one that an update puts in its place.
pub(in crate::games::endfield) struct FakePackage {
    pub repository: &'static str,
    pub shipped: PathBuf,
    pub released: PathBuf,
    pub downloads: AtomicU32,
}

impl FakePackage {
    /// Writes a package and returns its folder.
    pub fn write(folder: &Path, repository: &str, version: &str, files: &[(&str, Vec<u8>)], other: Value) -> PathBuf {
        let mut manifest = json!({
            "source": format!("https://github.com/QAQ-Revival/{repository}"),
            "sourceCommit": if version.ends_with('0') { "a" } else { "b" }.repeat(40),
            "version": version,
            "files": {},
        });
        for (name, contents) in files {
            write(&folder.join(name), contents);
            manifest["files"][*name] = sha256(contents).into();
        }
        for (key, value) in other.as_object().unwrap() {
            manifest[key] = value.clone();
        }
        write(&folder.join("component.json"), manifest.to_string().as_bytes());
        folder.to_owned()
    }
}

impl ComponentPackage for FakePackage {
    fn active(&self) -> Result<Bundle> {
        let folder = if self.downloads.load(SeqCst) > 0 { &self.released } else { &self.shipped };
        load_bundle_at(folder, self.repository)
    }
    fn check(&self, _: bool) {}
    fn state(&self, current: Option<&str>) -> PackageUpdates {
        let latest = load_bundle_at(&self.released, self.repository).ok().and_then(|bundle| bundle.manifest.version);
        let is_newer = |latest: &String| compare_versions(latest, current.unwrap_or("0")).is_gt();
        PackageUpdates { update_available: latest.as_ref().is_some_and(is_newer), latest, ..Default::default() }
    }
    fn update(&self, _: Option<&str>) -> Result<InstalledPackage> {
        self.downloads.fetch_add(1, SeqCst);
        let manifest = self.active()?.manifest;
        Ok(InstalledPackage { version: manifest.version.unwrap(), source_commit: manifest.source_commit })
    }
}

pub(in crate::games::endfield) fn write(file: &Path, contents: &[u8]) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, contents).unwrap();
}

/// A library that names itself and holds the texts of its version resource.
pub(in crate::games::endfield) fn dll(name: &str, marks: &[&str]) -> Vec<u8> {
    let marks = marks.iter().flat_map(|mark| mark.encode_utf16().flat_map(u16::to_le_bytes));
    name.bytes().chain(marks).collect()
}

struct Fake {
    root: PathBuf,
    package: FakePackage,
    present: Mutex<PresentMethod>,
    running: AtomicBool,
    unknown: AtomicBool,
}

struct Shared(Arc<Fake>);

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
    fn present(&self) -> PresentMethod {
        self.0.present.lock().unwrap().clone()
    }
    fn is_unknown_runtime(&self) -> bool {
        self.0.unknown.load(SeqCst)
    }
    fn dx11_runtime(&self, variant: Variant) -> Result<(Variant, Vec<u8>)> {
        Ok((variant, dx11(variant)))
    }
    fn assert_stopped(&self) -> Result<()> {
        ensure!(!self.0.running.load(SeqCst), "game running");
        Ok(())
    }
}

fn dx11(variant: Variant) -> Vec<u8> {
    dll(if variant == Variant::Fork { "dx11 fork" } else { "dx11 official" }, &[])
}

fn fork_dll() -> Vec<u8> {
    dll("vulkan fork", &[VULKAN_MARK, FORK_MARK])
}

fn next_fork_dll() -> Vec<u8> {
    dll("vulkan fork next", &[VULKAN_MARK, FORK_MARK])
}

fn upstream_dll(version: &str) -> Vec<u8> {
    dll(&format!("vulkan upstream {version}"), &[VULKAN_MARK])
}

const OLD: &str = "1.2.2-nhd.28";
const NEW: &str = "2.0.0";
const SPIRV: &str = "SPIRV-Tools-shared.dll";

struct Fixture {
    folder: tempfile::TempDir,
    fake: Arc<Fake>,
    service: Service,
}

impl Fixture {
    /// The upstream's release in use is [`OLD`]; [`NEW`] was found by a check when `pending` is set.
    fn new(pending: bool) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let root = paths::resolve(folder.path());
        write(&root.join("game/Endfield.exe"), b"never executed");
        write(&root.join("EFMI/d3dx.ini"), b"[Constants]\n");
        write(&root.join("EFMI/d3d11.dll"), &dx11(Variant::Official));
        write(&root.join("EFMI/Mods/kept.ini"), b"keep mod");
        let release = |version: &str| {
            let files = [(RUNTIME, upstream_dll(version)), ("dxcompiler.dll", b"upstream dxc".to_vec())];
            for (name, contents) in &files {
                write(&root.join("cache").join(version).join(name), contents);
            }
            let digests: BTreeMap<_, _> = files.iter().map(|(name, contents)| (*name, sha256(contents))).collect();
            json!({ "version": version, "files": digests })
        };
        let versions = json!({ "selected": release(OLD), "available": if pending { release(NEW) } else { Value::Null } });
        write(&root.join("cache/versions.json"), versions.to_string().as_bytes());
        let package = |name: &str, version: &str, runtime: Vec<u8>| {
            let files = [
                (RUNTIME, runtime),
                ("dxcompiler.dll", format!("{name} dxc").into_bytes()),
                (SPIRV, b"fork spirv".to_vec()),
                ("COPYING.txt", b"license".to_vec()),
            ];
            FakePackage::write(&root.join(name), "XXMI-Libs-Vulkan", version, &files, json!({ "backend": "vulkan" }))
        };
        let package = FakePackage {
            repository: "XXMI-Libs-Vulkan",
            shipped: package("shipped", "2.0.0.10", fork_dll()),
            released: package("released", "2.0.0.18", next_fork_dll()),
            downloads: AtomicU32::new(0),
        };
        let fake = Arc::new(Fake {
            package,
            present: Mutex::new(PresentMethod { vendor: Vendor::Nvidia, ..Default::default() }),
            running: AtomicBool::new(false),
            unknown: AtomicBool::new(false),
            root: root.clone(),
        });
        let service = Service {
            packages: Packages::open(root.join("bundled"), root.join("cache")),
            environment: Box::new(Shared(fake.clone())),
            busy: Mutex::new(()),
        };
        Self { folder, fake, service }
    }
    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.folder.path().join("EFMI").join(name)).unwrap()
    }
    fn has(&self, name: &str) -> bool {
        self.folder.path().join("EFMI").join(name).exists()
    }
    fn status(&self) -> VulkanStatus {
        self.service.status().unwrap()
    }
}

#[test]
fn switching_the_renderer_follows_the_channel_and_touches_only_its_files() {
    let f = Fixture::new(false);
    assert!(!f.status().enabled && f.status().ready);
    let change = f.service.set_backend(RuntimeBackend::Vulkan, false).unwrap();
    assert_eq!((change.channel, change.restart_required), (Some(RuntimeChannel::Fork), true));
    assert_eq!((f.read(RUNTIME), f.read("dxcompiler.dll")), (fork_dll(), b"shipped dxc".to_vec()));
    assert_eq!(f.status().channel, Some(RuntimeChannel::Fork));
    assert!(!f.has("COPYING.txt"), "licenses stay with the package");
    assert!(!f.service.set_backend(RuntimeBackend::Vulkan, false).unwrap().restart_required);

    f.service.set_channel(RuntimeChannel::Official).unwrap();
    assert_eq!((f.read(RUNTIME), f.read("dxcompiler.dll")), (upstream_dll(OLD), b"upstream dxc".to_vec()));
    assert_eq!(f.status().channel, Some(RuntimeChannel::Official));
    f.service.set_channel(RuntimeChannel::Fork).unwrap();

    write(&f.folder.path().join("EFMI").join(SPIRV), b"the user's own");
    f.service.set_backend(RuntimeBackend::Dx11, false).unwrap();
    assert_eq!(f.read(RUNTIME), dx11(Variant::Fork), "the repaired channel survives the switch");
    assert!(!f.has("dxcompiler.dll"));
    assert_eq!((f.read(SPIRV), f.read("Mods/kept.ini")), (b"the user's own".to_vec(), b"keep mod".to_vec()));
    assert!(f.service.set_channel(RuntimeChannel::Official).is_err(), "there is no channel without Vulkan");
}

#[test]
fn a_running_game_and_an_unknown_library_stop_the_switch_before_anything_changes() {
    let f = Fixture::new(false);
    f.fake.running.store(true, SeqCst);
    assert!(f.service.set_backend(RuntimeBackend::Vulkan, false).is_err());
    f.fake.running.store(false, SeqCst);
    f.fake.unknown.store(true, SeqCst);
    assert!(f.status().confirm_replace);
    assert!(f.service.set_backend(RuntimeBackend::Vulkan, false).is_err());
    assert_eq!(f.read(RUNTIME), dx11(Variant::Official));
    f.service.set_backend(RuntimeBackend::Vulkan, true).unwrap();
    assert_eq!(f.read(RUNTIME), fork_dll());
    f.service.set_backend(RuntimeBackend::Dx11, false).unwrap();
    fs::remove_file(f.folder.path().join("game/Endfield.exe")).unwrap();
    assert!(f.service.set_backend(RuntimeBackend::Vulkan, true).is_err());
}

#[test]
fn a_native_runtime_left_from_before_efmr_goes_back_to_dx11() {
    let f = Fixture::new(false);
    write(&f.folder.path().join("EFMI/d3d11.dll"), &dll("native", &["QAQ-Revival/EF-Vulkan-Libs"]));
    let state = f.status();
    assert_eq!((state.backend, state.channel, state.enabled), (RuntimeBackend::VulkanNative, Some(RuntimeChannel::Native), true));
    assert!(f.service.set_backend(RuntimeBackend::VulkanNative, false).is_err());
    f.service.set_backend(RuntimeBackend::Dx11, false).unwrap();
    assert_eq!(f.read(RUNTIME), dx11(Variant::Fork));
}

#[test]
fn the_driver_check_explains_itself_and_never_blocks_the_switch() {
    let f = Fixture::new(false);
    let answers = [
        (Vendor::Nvidia, Some(0), false),
        (Vendor::Nvidia, Some(1), true),
        (Vendor::Nvidia, Some(2), true),
        (Vendor::Nvidia, None, true),
        (Vendor::Other, None, false),
        (Vendor::Unknown, None, false),
    ];
    for (vendor, value, ok) in answers {
        *f.fake.present.lock().unwrap() = PresentMethod { vendor, value, gpu: None };
        let state = f.status();
        assert_eq!((state.checks[2].ok, state.ready), (ok, ok), "{vendor:?} {value:?}");
    }
    f.service.set_backend(RuntimeBackend::Vulkan, false).unwrap();
}

#[test]
fn an_upstream_update_replaces_only_the_upstreams_build() {
    let f = Fixture::new(true);
    f.service.set_backend(RuntimeBackend::Vulkan, false).unwrap();
    assert!(f.status().updates.update_available);
    let state = f.service.update().unwrap();
    assert_eq!((f.read(RUNTIME), state.official_version.as_str()), (fork_dll(), NEW));
    assert!(f.service.update().is_err(), "nothing newer is left");
    f.service.set_channel(RuntimeChannel::Official).unwrap();
    assert_eq!(f.read(RUNTIME), upstream_dll(NEW));

    let f = Fixture::new(true);
    f.service.set_backend(RuntimeBackend::Vulkan, false).unwrap();
    f.service.set_channel(RuntimeChannel::Official).unwrap();
    f.service.update().unwrap();
    assert_eq!(f.read(RUNTIME), upstream_dll(NEW));
}

#[test]
fn a_released_repair_replaces_the_one_in_use_and_waits_for_the_game_to_close() {
    let f = Fixture::new(false);
    f.fake.running.store(true, SeqCst);
    // On another runtime it is only kept ready.
    let result = f.service.update_fork().unwrap();
    assert_eq!((result.updated.as_str(), result.applied, result.status.fork_updates.update_available), ("2.0.0.18", false, false));
    assert_eq!(f.read(RUNTIME), dx11(Variant::Official));

    let f = Fixture::new(false);
    f.service.set_backend(RuntimeBackend::Vulkan, false).unwrap();
    assert!(f.status().fork_updates.update_available);
    f.fake.running.store(true, SeqCst);
    assert!(f.service.update_fork().is_err());
    assert_eq!((f.fake.package.downloads.load(SeqCst), f.read(RUNTIME)), (0, fork_dll()));
    f.fake.running.store(false, SeqCst);
    let result = f.service.update_fork().unwrap();
    assert_eq!((result.applied, result.status.channel), (true, Some(RuntimeChannel::Fork)));
    assert_eq!((f.read(RUNTIME), f.read("dxcompiler.dll")), (next_fork_dll(), b"released dxc".to_vec()));
}
