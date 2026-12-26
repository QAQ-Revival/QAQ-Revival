use std::{
    collections::HashMap,
    io::{Cursor, Write},
    sync::{Arc, MutexGuard},
};

use super::*;
use crate::{
    install::{
        component_packages::Component,
        mi_forks::{FORK_MARK, VULKAN_MARK},
    },
    net::testing::TestServer,
};

/// A package the way a fork's build writes it, and the two files of its release.
#[derive(Clone)]
pub struct Package {
    version: String,
    contents: Vec<(String, Vec<u8>)>,
    pub manifest: Vec<u8>,
    pub zip: Vec<u8>,
}

/// `commit` is repeated to a whole one. Fields of `extra` replace those of the manifest.
pub fn package(repository: &str, version: Option<&str>, commit: char, files: Vec<(&str, Vec<u8>)>, extra: Value) -> Package {
    let digests: Map<String, Value> = files.iter().map(|(name, bytes)| (name.to_string(), hash::sha256(bytes).into())).collect();
    let mut manifest = json!({ "source": mi_forks::source_of(repository), "sourceCommit": commit.to_string().repeat(40), "files": digests });
    if let (Value::Object(fields), Value::Object(extra)) = (&mut manifest, extra) {
        fields.extend(version.map(|version| ("version".to_owned(), version.into())));
        fields.extend(extra);
    }
    let manifest = serde_json::to_vec_pretty(&manifest).unwrap();
    let contents: Vec<_> = files.into_iter().map(|(name, bytes)| (name.to_owned(), bytes)).collect();
    Package { version: version.unwrap_or_default().into(), zip: zip(&manifest, &contents), manifest, contents }
}

fn zip(manifest: &[u8], contents: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let files = contents.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice()));
    for (name, bytes) in std::iter::once(("component.json", manifest)).chain(files) {
        writer.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

impl Package {
    pub fn write(&self, folder: &Path) {
        let _ = fs::remove_dir_all(folder);
        let manifest = ("component.json".to_owned(), self.manifest.clone());
        for (name, bytes) in self.contents.iter().chain([&manifest]) {
            fs::create_dir_all(folder.join(name).parent().unwrap()).unwrap();
            fs::write(folder.join(name), bytes).unwrap();
        }
    }
}

struct State {
    /// The newest first, with the name of the component.
    releases: Vec<(String, Package)>,
    api: bool,
    page: bool,
    assets: bool,
    /// Sent in place of a file.
    tampered: HashMap<String, Vec<u8>>,
    requests: Vec<String>,
}

/// GitHub as the manager sees it: the list of releases, the page of the releases, and their files.
pub struct Github {
    server: TestServer,
    state: Arc<Mutex<State>>,
}

impl Github {
    pub fn start() -> Self {
        let state = State { releases: vec![], api: true, page: true, assets: true, tampered: HashMap::new(), requests: vec![] };
        let state = Arc::new(Mutex::new(state));
        let known = state.clone();
        let server = TestServer::start(move |request| {
            let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
            let mut state = known.lock().unwrap();
            state.requests.push(path.clone());
            let body = state.answer(&path);
            let status = if body.is_some() { "200 OK" } else { "403 Forbidden" };
            let body = body.unwrap_or_default();
            [format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes(), &body].concat()
        });
        Self { server, state }
    }
    pub fn hosts(&self) -> Hosts {
        Hosts { api: self.server.address.clone(), site: self.server.address.clone() }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
    pub fn release(&self, name: &str, package: &Package) {
        self.state().releases.insert(0, (name.into(), package.clone()));
    }
    fn listed(&self) -> usize {
        self.state().requests.iter().filter(|path| path.starts_with("/repos/")).count()
    }
}

impl State {
    fn answer(&self, path: &str) -> Option<Vec<u8>> {
        let digest = |bytes: &[u8]| format!("sha256:{}", hash::sha256(bytes));
        if path.starts_with("/repos/") {
            // A release of the upstream's kind sits in the same list.
            let mut list = vec![json!({ "tag_name": "v1.3.4", "draft": false, "assets": [] })];
            list.extend(self.releases.iter().map(|(name, package)| {
                let asset = |file: String, bytes: &[u8]| json!({ "name": file, "size": bytes.len(), "digest": digest(bytes) });
                let assets = [asset("component.json".into(), &package.manifest), asset(format!("{name}.zip"), &package.zip)];
                json!({ "tag_name": format!("{name}-{}", package.version), "draft": false, "prerelease": true, "assets": assets })
            }));
            return self.api.then(|| serde_json::to_vec(&list).unwrap());
        }
        let (repository, rest) = path.split_once("/releases")?;
        if rest.is_empty() {
            let tags = self.releases.iter().map(|(name, package)| format!("{name}-{}", package.version));
            let link = |tag| format!("<include-fragment src=\"{repository}/releases/expanded_assets/{tag}\">\n");
            return self.page.then(|| tags.map(link).collect::<String>().into_bytes());
        }
        let mut parts = rest.trim_start_matches('/').split('/');
        let (kind, tag, file) = (parts.next()?, parts.next()?, parts.next());
        let (name, package) = self.releases.iter().find(|(name, package)| tag == format!("{name}-{}", package.version))?;
        if kind == "expanded_assets" {
            let row = |file: &str, bytes: &[u8]| {
                format!("<li class=\"a\"><a href=\"{repository}/releases/download/{tag}/{file}\">x</a>\n<b>{}</b></li>", digest(bytes))
            };
            return Some((row("component.json", &package.manifest) + &row(&format!("{name}.zip"), &package.zip)).into_bytes());
        }
        let file = file.filter(|_| self.assets)?;
        let own = if file == "component.json" { &package.manifest } else { &package.zip };
        Some(self.tampered.get(file).unwrap_or(own).clone())
    }
}

const RUNTIME: &str = "xxmi-runtime";

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// Enough of a DLL to identify it: a mark and a version resource. Never loaded.
fn dll(version: [u32; 4], mark: &str) -> Vec<u8> {
    let info = [0xfeef04bd, 0, version[0] << 16 | version[1], version[2] << 16 | version[3]];
    [b"MZ".to_vec(), wide(mark), info.into_iter().flat_map(u32::to_le_bytes).collect()].concat()
}

fn runtime_with(version: &str, commit: char, dll: Vec<u8>, extra: Value) -> Package {
    let mut fields = json!({ "activityProtocol": 1, "compatibleRuntimeHashes": [] });
    if let (Value::Object(fields), Value::Object(extra)) = (&mut fields, extra) {
        fields.extend(extra);
    }
    package("XXMI-Libs-Package", Some(version), commit, vec![("d3d11.dll", dll), ("LICENSE.txt", b"license".into())], fields)
}

fn runtime(patch: u32, commit: char) -> Package {
    let url = "https://github.com/Mira-Tools/XXMI-Libs-Package";
    runtime_with(&format!("1.3.3.{patch}"), commit, dll([1, 3, 3, patch], url), json!({}))
}

struct Fixture {
    root: PathBuf,
    github: Github,
    updates: ComponentUpdates,
    _folder: tempfile::TempDir,
}

fn updates(root: &Path, github: &Github) -> ComponentUpdates {
    ComponentUpdates::new(Component::XxmiRuntime.kind(), root.join("shipped"), root.join("store"), github.hosts())
}

fn fixture() -> Fixture {
    let folder = tempfile::tempdir().unwrap();
    let (root, github) = (paths::resolve(folder.path()), Github::start());
    runtime(14, 'a').write(&root.join("shipped"));
    Fixture { updates: updates(&root, &github), root, github, _folder: folder }
}

impl Fixture {
    fn version(&self) -> String {
        self.updates.kind.number(&self.updates.active().unwrap())
    }
    fn state(&self) -> PackageUpdates {
        self.updates.state(Some(&self.version()))
    }
    fn stored(&self) -> Vec<String> {
        let entries = fs::read_dir(self.root.join("store")).into_iter().flatten().flatten();
        let mut names: Vec<_> = entries.map(|entry| entry.file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
    fn update(&self) -> Result<InstalledPackage> {
        self.updates.update(Some(&self.version()))
    }
}

#[test]
fn versions_compare_by_their_numbers() {
    for (newer, older) in [
        ("1.3.4.2", "1.3.3.40"),
        ("1.3.3.10", "1.3.3.9"),
        ("1.2.2-nhd.31.1", "1.2.2-nhd.30.13"),
        ("2.0.0.0", "1.3.4-nhd.44.76"),
        ("2.0.1.77", "2.0.0.90"),
    ] {
        assert!(compare_versions(newer, older).is_gt() && compare_versions(older, newer).is_lt(), "{newer} {older}");
    }
    assert!(compare_versions("1.5", "1.5.0").is_eq());
}

#[test]
fn a_release_counts_only_with_both_files_their_digests_and_its_own_tag() {
    let digest = Some(format!("sha256:{}", "a".repeat(64)));
    let asset = |name: &str, size, digest| github::ListedAsset { name: name.into(), size, digest };
    let both = vec![asset("component.json", 900, digest.clone()), asset("xxmi-runtime.zip", 9000, digest.clone())];
    let release = |tag: &str, assets: &[github::ListedAsset]| {
        release_info(&ListedRelease { tag_name: tag.into(), assets: assets.to_vec(), ..Default::default() }, RUNTIME)
    };
    assert_eq!(release("xxmi-runtime-1.3.3.15", &both).unwrap().version, "1.3.3.15");
    for tag in ["v1.3.4", "xxmi-runtime-vulkan-1.2.2", "xxmi-runtime-1.3/../4"] {
        assert_eq!(release(tag, &both), None, "{tag}");
    }
    for assets in [
        vec![both[0].clone()],
        vec![both[0].clone(), asset("xxmi-runtime.zip", 9000, None)],
        vec![both[0].clone(), asset("xxmi-runtime.zip", 200 << 20, digest)],
    ] {
        assert_eq!(release("xxmi-runtime-1.3.3.15", &assets), None);
    }
    let draft = ListedRelease { tag_name: "xxmi-runtime-1.3.3.15".into(), draft: true, assets: both, ..Default::default() };
    assert_eq!(release_info(&draft, RUNTIME), None);
}

#[test]
fn a_newer_release_is_verified_kept_and_read_in_place_of_the_shipped_copy() {
    let test = fixture();
    let shipped = test.root.join("shipped/d3d11.dll");
    let original = fs::read(&shipped).unwrap();
    assert_eq!(test.state(), PackageUpdates::default());
    test.github.release(RUNTIME, &runtime(15, 'b'));
    test.updates.check(false);
    let found = test.state();
    assert_eq!((found.latest.as_deref(), found.build.as_deref()), (Some("1.3.3.15"), Some("bbbbbbbbbbbb")));
    assert_eq!((found.error, found.update_available), (None, true));
    assert_eq!(test.version(), "1.3.3.14", "finding a release changes nothing on disk");
    assert_eq!(test.stored(), ["catalog.json"]);

    let installed = InstalledPackage { version: "1.3.3.15".into(), source_commit: "b".repeat(40) };
    assert_eq!(test.update().unwrap(), installed);
    assert_eq!(test.version(), "1.3.3.15");
    assert_eq!(test.stored(), ["b".repeat(40), "catalog.json".into()]);
    assert_eq!(fs::read(&shipped).unwrap(), original);
    assert_eq!(error_code(&test.update().unwrap_err()), Some(NOTHING_NEW));

    // What was found and what was downloaded survive a restart.
    let restarted = updates(&test.root, &test.github);
    assert!(restarted.choose().unwrap().1);
    assert_eq!(restarted.state(Some("1.3.3.15")).latest.as_deref(), Some("1.3.3.15"));

    // One download is kept.
    test.github.release(RUNTIME, &runtime(16, 'c'));
    test.updates.check(true);
    test.update().unwrap();
    assert_eq!((test.version(), test.stored()), ("1.3.3.16".into(), vec!["catalog.json".into(), "c".repeat(40)]));

    // A manager that ships the same build or a later one takes over again.
    runtime(17, 'd').write(&test.root.join("shipped"));
    assert_eq!(test.version(), "1.3.3.17");
    assert!(!test.state().update_available, "an older release is never offered");
}

#[test]
fn without_the_api_the_page_answers_and_offline_what_was_found_stays() {
    let test = fixture();
    test.github.release(RUNTIME, &runtime(15, 'b'));
    test.github.state().api = false;
    test.updates.check(false);
    assert_eq!((test.state().latest.as_deref(), test.state().error), (Some("1.3.3.15"), None));
    test.github.state().page = false;
    test.updates.check(true);
    assert_eq!(test.state().error, Some(t!("backend.componentUpdates.updateCheckFailed", status = 403)));
    assert_eq!(test.state().latest.as_deref(), Some("1.3.3.15"));
    test.github.state().assets = false;
    assert_eq!(error_code(&test.update().unwrap_err()), Some(DOWNLOAD_FAILED));
    assert_eq!((test.stored(), test.version()), (vec!["catalog.json".into()], "1.3.3.14".into()));
}

#[test]
fn checks_close_together_share_one_request() {
    let test = fixture();
    test.github.release(RUNTIME, &runtime(15, 'b'));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| test.updates.check(false));
        }
    });
    test.updates.check(false);
    assert_eq!(test.github.listed(), 1);
    test.updates.check(true);
    assert_eq!(test.github.listed(), 2);
}

#[test]
fn a_package_that_does_not_hold_up_is_refused_and_leaves_nothing_behind() {
    let good = runtime(15, 'b');
    let number = [1, 3, 3, 15];
    let odd = |dll: Vec<u8>, extra: Value| (runtime_with("1.3.3.15", 'b', dll, extra), None, INVALID_PACKAGE);
    let mut swapped = good.clone();
    swapped.zip = zip(&good.manifest, &[("d3d11.dll".into(), dll(number, "other")), good.contents[1].clone()]);
    let mut missing = good.clone();
    missing.zip = zip(&good.manifest, &good.contents[..1]);
    let edited = String::from_utf8(good.manifest.clone()).unwrap().replace("1.3.3.15", "1.3.3.99").into_bytes();
    let cases = [
        (good.clone(), Some(("xxmi-runtime.zip", [&good.zip[..], b"x"].concat())), CHECKSUM_FAILED),
        (good.clone(), Some(("component.json", edited)), CHECKSUM_FAILED),
        // Not a build of the fork, a Vulkan runtime, another number than the manifest's, another protocol.
        odd(dll(number, "someone else"), json!({})),
        odd([dll(number, FORK_MARK), wide(VULKAN_MARK)].concat(), json!({})),
        odd(dll([1, 3, 3, 12], FORK_MARK), json!({})),
        odd(dll(number, FORK_MARK), json!({ "activityProtocol": 2 })),
        // An archive that differs from its manifest although every published digest is right.
        (swapped, None, CHECKSUM_FAILED),
        (missing, None, INVALID_PACKAGE),
    ];
    for (index, (package, tampered, code)) in cases.into_iter().enumerate() {
        let test = fixture();
        test.github.release(RUNTIME, &package);
        test.updates.check(false);
        assert!(test.state().update_available, "case {index}");
        test.github.state().tampered.extend(tampered.map(|(file, bytes)| (file.to_owned(), bytes)));
        assert_eq!(error_code(&test.update().unwrap_err()), Some(code), "case {index}");
        assert_eq!((test.stored(), test.version()), (vec!["catalog.json".into()], "1.3.3.14".into()), "case {index}");
    }
}

#[test]
fn a_manifest_with_another_source_or_files_outside_the_package_is_not_offered() {
    let odd = |extra: Value| runtime_with("1.3.3.15", 'b', dll([1, 3, 3, 15], FORK_MARK), extra);
    let digest = "a".repeat(64);
    for package in [
        odd(json!({ "source": "https://github.com/someone/XXMI-Libs-Package" })),
        odd(json!({ "files": { "../d3d11.dll": digest } })),
        odd(json!({ "files": { "C:/Windows/d3d11.dll": digest } })),
        odd(json!({ "files": { "Component.json": digest } })),
        odd(json!({ "files": {} })),
        odd(json!({ "version": "1.3.3.16" })),
    ] {
        let test = fixture();
        test.github.release(RUNTIME, &package);
        test.updates.check(false);
        assert_eq!(test.state().error, Some(t!("backend.componentUpdates.invalidRelease")));
        assert!(!test.state().update_available);
    }
}

#[test]
fn a_changed_download_is_ignored_and_a_missing_shipped_copy_replaced() {
    let test = fixture();
    test.github.release(RUNTIME, &runtime(15, 'b'));
    test.updates.check(false);
    test.update().unwrap();
    fs::write(test.root.join("store").join("b".repeat(40)).join("d3d11.dll"), "edited").unwrap();
    assert_eq!(test.version(), "1.3.3.14");
    fs::remove_dir_all(test.root.join("shipped")).unwrap();
    assert_eq!(error_code(&test.updates.active().unwrap_err()), Some(mi_forks::BUNDLE_MISSING));
    assert!(test.updates.state(None).update_available);
    test.updates.update(None).unwrap();
    assert_eq!(test.version(), "1.3.3.15");
}
