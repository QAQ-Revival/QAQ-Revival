use std::{
    cell::Cell,
    collections::{BTreeMap, HashMap},
    fs,
    os::windows::fs::OpenOptionsExt,
    sync::{Arc, Mutex},
};

use super::{
    InstallAction, InstallPhase, InstallStatus,
    download::{GithubAsset, GithubRelease, Latest, REPOSITORY, Request},
    payload::{EXE, INSTALLED, LEGACY_EXE, PACKAGE, RELEASE, UNRAR, digest, document, failure_of, installed_files},
    receipt::{self, FORMAT, RECEIPT},
    service::{Environment, Installer, Offer},
    transaction::{HOME, Job, apply, begin, confirm, dry_run, new_slot, read_state, restore, retire, slot_path, write_record},
    worker::{self, Manager, Mode, SWITCH, execute},
};
use crate::{
    net::{Method, Response},
    prelude::*,
    support::hash::sha256,
    task::CancelToken,
};

const MAIN: &str = "resources/app/out/main/index.js";
const OLD: &str = "resources/app/out/main/orphan.cjs";
const FRESH: &str = "resources/app/out/main/new.cjs";
const COMPONENT: &str = "local-components/efmr/efmr.dll";

fn put(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn content(root: &Path, name: &str) -> String {
    fs::read_to_string(root.join(name)).unwrap()
}

/// Every file and folder below `root`, as a release manifest lists them.
fn inventory(root: &Path) -> Value {
    let mut entries = Map::new();
    for entry in walkdir::WalkDir::new(root).min_depth(1).sort_by_file_name() {
        let entry = entry.unwrap();
        let name = entry.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
        let value = if entry.file_type().is_dir() {
            json!({ "directory": true })
        } else {
            let bytes = fs::read(entry.path()).unwrap();
            json!({ "size": bytes.len(), "sha256": sha256(bytes) })
        };
        entries.insert(name, value);
    }
    entries.into()
}

/// A release with an extra file or two.
fn portable(root: &Path, version: &str, extras: &[(&str, &str)]) {
    let package = json!({ "productName": "QAQ-Revival", "version": version, "main": "./out/main/index.js" }).to_string();
    let program = format!("program {version}");
    for (name, text) in [(EXE, program.as_str()), (MAIN, version), (UNRAR, "extractor"), (PACKAGE, &package)].iter().chain(extras) {
        put(root, name, text);
    }
    let files = inventory(root);
    let manifest = json!({ "product": "QAQ-Revival", "version": version, "architecture": "x64", "files": files });
    put(root, RELEASE, &manifest.to_string());
}

const PERSONAL: [&str; 6] =
    ["data/save", "QAQM_DownloadCache/archive.rar", "saves/1", "resources/app/out/edited.js", "resources/app/out/unknown.js", "r7bb28c52ac.exe"];

struct Fixture {
    _folder: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("portable");
        portable(&root, "1.0.0", &[(OLD, "retired"), ("resources/app/out/edited.js", "original")]);
        for name in PERSONAL {
            put(&root, name, "mine");
        }
        Self { _folder: folder, root }
    }

    /// Unpacks a release into a new slot.
    fn stage(&self, from: &str, to: &str, extras: &[(&str, &str)]) -> (Job, PathBuf) {
        let mut job = new_slot(&self.root, from, to).unwrap();
        let payload = self.root.join(HOME).join(&job.slot).join("payload");
        portable(&payload, to, extras);
        job.pin = digest(&payload, RELEASE, &CancelToken::new()).unwrap().unwrap();
        (job, payload)
    }

    fn install(&self, from: &str, to: &str) -> Job {
        let (job, _) = self.stage(from, to, &[(FRESH, "new")]);
        worker::prepare(&self.root, &job, 0, &installed_files(&self.root, from).unwrap().files).unwrap();
        begin(&self.root, &job).unwrap();
        apply(&self.root, &job).unwrap();
        if let Some(old) = confirm(&self.root, &job).unwrap() {
            retire(&self.root, &old).unwrap();
        }
        job
    }

    fn personal_files_are_untouched(&self) {
        for name in PERSONAL {
            assert_eq!(content(&self.root, name), "mine", "{name}");
        }
    }
}

#[track_caller]
fn fails_with<T>(result: Result<T>, code: &str) {
    match result {
        Ok(_) => panic!("did not fail with {code}"),
        Err(error) => assert_eq!(failure_of(&error).map(|failure| failure.code), Some(code), "{error:#}"),
    }
}

fn preview(root: &Path, job: &Job) -> Result<super::payload::Plan> {
    dry_run(root, job, &CancelToken::new())
}

/// The manager is closed, and a new version never confirms itself.
struct Offline;

impl Manager for Offline {
    fn is_running(&self) -> Result<bool> {
        Ok(false)
    }
    fn start(&self, _: &Job) -> Result<()> {
        Ok(())
    }
    fn has_started(&self, _: &Job) -> Result<bool> {
        Ok(false)
    }
}

#[test]
fn the_old_manager_updates_to_mira_and_rolls_back_with_its_shortcut_intact() {
    let fixture = Fixture::new();
    let root = &fixture.root;
    fs::rename(root.join(EXE), root.join(LEGACY_EXE)).unwrap();
    let mut manifest = document(root, RELEASE).unwrap().data;
    manifest["files"][LEGACY_EXE] = manifest["files"][EXE].take();
    manifest["files"].as_object_mut().unwrap().remove(EXE);
    put(root, RELEASE, &manifest.to_string());
    let (job, _) = fixture.stage("1.0.0", "1.1.0", &[(LEGACY_EXE, "forwarder")]);
    let plan = preview(root, &job).unwrap();
    worker::prepare(root, &job, plan.backup_bytes, &plan.current).unwrap();
    worker::verify(root, &job).unwrap();
    begin(root, &job).unwrap();
    apply(root, &job).unwrap();
    assert_eq!(crate::runtime::manager_path(root), root.join(EXE));
    assert_eq!(content(root, LEGACY_EXE), "forwarder");
    assert_eq!(content(root, EXE), "program 1.1.0");
    confirm(root, &job).unwrap();
    assert!(restore(root, &job.slot).unwrap());
    assert!(!root.join(EXE).exists());
    assert_eq!(crate::runtime::manager_path(root), root.join(LEGACY_EXE));
    assert_eq!(content(root, LEGACY_EXE), "program 1.0.0");
    fixture.personal_files_are_untouched();
}

#[test]
fn extracting_mira_over_an_old_automatic_update_keeps_future_updates_working() {
    let fixture = Fixture::new();
    let root = &fixture.root;
    let mut old = document(root, RELEASE).unwrap().data;
    old["files"][LEGACY_EXE] = old["files"][EXE].take();
    old["files"].as_object_mut().unwrap().remove(EXE);
    put(root, INSTALLED, &old.to_string());
    let fresh = fixture._folder.path().join("unpacked");
    portable(&fresh, "1.1.0", &[(LEGACY_EXE, "forwarder")]);
    for name in [RELEASE, EXE, LEGACY_EXE, PACKAGE, MAIN] {
        put(root, name, &content(&fresh, name));
    }
    put(root, LEGACY_EXE, "unexpected");
    fails_with(installed_files(root, "1.1.0"), "collision");
    put(root, LEGACY_EXE, "forwarder");
    let (job, _) = fixture.stage("1.1.0", "1.2.0", &[(LEGACY_EXE, "new forwarder")]);
    preview(root, &job).unwrap();
    begin(root, &job).unwrap();
    apply(root, &job).unwrap();
    assert_eq!(content(root, INSTALLED), content(root, RELEASE));
    fixture.personal_files_are_untouched();
}

#[test]
fn an_update_is_previewed_installed_confirmed_and_undone() {
    let fixture = Fixture::new();
    let root = &fixture.root;
    let (job, _) = fixture.stage("1.0.0", "1.1.0", &[(FRESH, "new")]);
    let before = inventory(root);
    let summary = preview(root, &job).unwrap().summary;
    assert_eq!((summary.added, summary.changed, summary.removed, summary.preserved), (1, 3, 1, 1));
    assert!(summary.local.is_none());
    assert_eq!(inventory(root), before);

    begin(root, &job).unwrap();
    apply(root, &job).unwrap();
    assert!(read_state(root).unwrap().is_pending(&job.slot));
    assert!(!slot_path(root, &job).unwrap().join("payload").exists());
    assert_eq!(content(root, INSTALLED), content(root, RELEASE));
    assert!(!root.join(OLD).exists());
    assert_eq!(content(root, FRESH), "new");
    fixture.personal_files_are_untouched();

    let installer = |arguments: Vec<String>| Installer::new(root.clone(), "1.1.0".into(), environment(arguments, |_, _| unreachable!()));
    installer(vec![]).acknowledge();
    assert!(read_state(root).unwrap().pending.is_some(), "another start confirms nothing");
    let installer = installer(vec![format!("{SWITCH}{}", job.slot)]);
    installer.acknowledge();
    assert_eq!(installer.state().result.unwrap().status, InstallStatus::Installed);
    execute(root, &job, Mode::Install, &Offline).unwrap();
    assert_eq!(content(root, MAIN), "1.1.0");

    put(root, FRESH, "local changes");
    fails_with(restore(root, &job.slot), "collision");
    assert_eq!(content(root, FRESH), "local changes");
    put(root, FRESH, "new");
    assert!(restore(root, &job.slot).unwrap());
    assert!(!restore(root, &job.slot).unwrap());
    assert_eq!((content(root, MAIN), content(root, OLD)), ("1.0.0".into(), "retired".into()));
    assert!(!root.join(INSTALLED).exists() && !root.join(FRESH).exists());
    fixture.personal_files_are_untouched();
}

#[test]
fn slots_alternate_two_updates_can_be_undone_and_the_third_oldest_goes() {
    let fixture = Fixture::new();
    let root = &fixture.root;
    let first = fixture.install("1.0.0", "1.1.0");
    let old = slot_path(root, &first).unwrap();
    put(&old, "backup/keep.txt", "mine");
    let second = fixture.install("1.1.0", "1.2.0");
    assert!(first.slot.starts_with("RollbackSlot-A-") && second.slot.starts_with("RollbackSlot-B-"));
    let third = fixture.install("1.2.0", "1.3.0");
    let state = read_state(root).unwrap();
    assert_eq!((state.last.unwrap().slot, state.prior.unwrap().slot), (third.slot.clone(), second.slot.clone()));
    assert_eq!(content(&old, "backup/keep.txt"), "mine");
    assert!(!old.join("engine").exists() && !old.join("backup").join(EXE).exists());
    assert!(restore(root, &third.slot).unwrap());
    assert!(restore(root, &second.slot).unwrap());
    assert_eq!(content(root, MAIN), "1.1.0");
    fixture.personal_files_are_untouched();
}

/// Holds a file open from the first look at the manager after the backup until the next one.
struct Locking<'a> {
    file: PathBuf,
    looks: Cell<u32>,
    lock: &'a Mutex<Option<fs::File>>,
}

impl Manager for Locking<'_> {
    fn is_running(&self) -> Result<bool> {
        self.looks.set(self.looks.get() + 1);
        *self.lock.lock().unwrap() =
            if self.looks.get() == 2 { Some(fs::OpenOptions::new().read(true).share_mode(0).open(&self.file)?) } else { None };
        Ok(false)
    }
    fn start(&self, _: &Job) -> Result<()> {
        unreachable!()
    }
    fn has_started(&self, _: &Job) -> Result<bool> {
        unreachable!()
    }
}

#[test]
fn a_file_in_use_or_a_version_that_does_not_start_puts_everything_back() {
    let fixture = Fixture::new();
    let root = &fixture.root;
    let (job, _) = fixture.stage("1.0.0", "1.1.0", &[(FRESH, "new")]);
    let manager = Locking { file: root.join(MAIN), looks: Cell::new(0), lock: &Mutex::new(None) };
    execute(root, &job, Mode::Install, &manager).unwrap();
    assert_eq!(manager.looks.get(), 3);
    assert_eq!((content(root, EXE), content(root, MAIN)), ("program 1.0.0".into(), "1.0.0".into()));
    let state = read_state(root).unwrap();
    assert_eq!((state.result.unwrap().status, state.pending), (InstallStatus::RolledBack, None));

    let first = fixture.install("1.0.0", "1.1.0");
    let (second, _) = fixture.stage("1.1.0", "1.2.0", &[]);
    execute(root, &second, Mode::Install, &Offline).unwrap();
    let state = read_state(root).unwrap();
    assert_eq!((state.result.unwrap().status, state.last.unwrap().slot), (InstallStatus::RolledBack, first.slot));
    assert_eq!((content(root, MAIN), content(root, FRESH)), ("1.1.0".into(), "new".into()));
    fixture.personal_files_are_untouched();
}

#[test]
fn an_interrupted_update_and_an_interrupted_undo_can_be_continued() {
    let fixture = Fixture::new();
    let root = &fixture.root;
    let (job, payload) = fixture.stage("1.0.0", "1.1.0", &[(FRESH, "new")]);
    begin(root, &job).unwrap();
    fs::rename(payload.join(MAIN), root.join(MAIN)).unwrap();
    fs::remove_file(root.join(OLD)).unwrap();
    let backup = slot_path(root, &job).unwrap().join("backup");
    fs::rename(backup.join(MAIN), root.join(MAIN)).unwrap();
    assert!(restore(root, &job.slot).unwrap());
    assert_eq!((content(root, OLD), content(root, MAIN)), ("retired".into(), "1.0.0".into()));
    assert_eq!(read_state(root).unwrap().result.unwrap().status, InstallStatus::RolledBack);
    fixture.personal_files_are_untouched();
}

#[test]
fn foreign_files_and_a_changed_download_stop_before_anything_is_replaced() {
    let fixture = Fixture::new();
    let root = &fixture.root;
    let (job, payload) = fixture.stage("1.0.0", "1.1.0", &[(FRESH, "new")]);
    put(root, FRESH, "mine");
    fails_with(begin(root, &job), "collision");
    fs::remove_file(root.join(FRESH)).unwrap();
    put(root, MAIN, "custom");
    fails_with(begin(root, &job), "collision");
    put(root, MAIN, "1.0.0");
    put(&payload, MAIN, "1.1.1");
    fails_with(begin(root, &job), "checksum");
    put(&payload, MAIN, "1.1.0");
    put(&payload, "resources/app/out/extra.js", "x");
    fails_with(begin(root, &job), "badManifest");
    fs::remove_file(payload.join("resources/app/out/extra.js")).unwrap();
    fs::hard_link(root.join(MAIN), root.join("linked")).unwrap();
    fails_with(begin(root, &job), "unsafePath");
    fs::remove_file(root.join("linked")).unwrap();
    let release = content(root, RELEASE);
    put(root, RELEASE, &release.replace("\"version\":\"1.0.0\"", "\"version\":\"0.9.0\""));
    fails_with(begin(root, &job), "localOverride");
    fs::remove_file(root.join(RELEASE)).unwrap();
    fails_with(begin(root, &job), "noManifest");
    assert_eq!(content(root, MAIN), "1.0.0");
    assert_eq!(read_state(root).unwrap().pending, None);
    fixture.personal_files_are_untouched();
}

/// Deploys a local 1.0.1 over the release and writes its receipt as the deployment tool does.
fn deploy(root: &Path) {
    portable_overlay(root);
    let files: Vec<Value> = [PACKAGE, EXE, MAIN, COMPONENT]
        .iter()
        .map(|name| {
            let bytes = fs::read(root.join(name)).unwrap();
            json!({ "name": name, "size": bytes.len(), "sha256": sha256(bytes) })
        })
        .collect();
    let base = document(root, RELEASE).unwrap().sha256;
    let data = json!({ "format": FORMAT, "location": receipt::location(root).unwrap(), "original": "1.0.0", "base": base,
        "version": "1.0.1", "files": files });
    let seal = receipt::seal(&data);
    write_record(&root.join(RECEIPT), &json!({ "data": data, "seal": seal })).unwrap();
}

fn portable_overlay(root: &Path) {
    put(root, PACKAGE, &json!({ "productName": "QAQ-Revival", "version": "1.0.1", "main": "./out/main/index.js" }).to_string());
    put(root, EXE, "program 1.0.1");
    put(root, MAIN, "1.0.1");
    put(root, COMPONENT, "local DLL");
}

#[test]
fn a_local_build_is_replaced_only_with_its_receipt_and_comes_back_whole() {
    let fixture = Fixture::new();
    let root = &fixture.root;
    deploy(root);
    let (release, proof) = (content(root, RELEASE), content(root, RECEIPT));
    let (mut job, _) = fixture.stage("1.0.1", "1.1.0", &[(COMPONENT, "official DLL")]);

    put(root, RECEIPT, &proof.replace("\"version\":\"1.0.1\"", "\"version\":\"1.0.1\",\"more\":1"));
    fails_with(preview(root, &job), "receiptInvalid");
    put(root, RECEIPT, &proof);
    put(root, RELEASE, &format!("{release}\n"));
    fails_with(preview(root, &job), "receiptInvalid");
    put(root, RELEASE, &release);
    put(root, COMPONENT, "personal");
    fails_with(preview(root, &job), "modifiedFile");
    put(root, COMPONENT, "local DLL");

    let plan = preview(root, &job).unwrap();
    let local = plan.summary.local.unwrap();
    assert_eq!((local.original.as_str(), local.app_files, local.component_files), ("1.0.0", 3, 1));
    assert_eq!(local.components, ["efmr"]);
    fails_with(begin(root, &job), "previewChanged");
    job.review = plan.review;
    begin(root, &job).unwrap();
    let backup = slot_path(root, &job).unwrap().join("backup");
    for name in [COMPONENT, MAIN, EXE, PACKAGE, UNRAR, RELEASE, RECEIPT] {
        assert_eq!(content(&backup, name), content(root, name));
    }
    apply(root, &job).unwrap();
    confirm(root, &job).unwrap();
    assert_eq!(content(root, COMPONENT), "official DLL");
    assert!(!root.join(RECEIPT).exists());
    restore(root, &job.slot).unwrap();
    assert_eq!((content(root, RELEASE), content(root, RECEIPT)), (release, proof));
    assert_eq!((content(root, COMPONENT), content(root, MAIN)), ("local DLL".into(), "1.0.1".into()));
    fixture.personal_files_are_untouched();
}

pub(crate) fn respond(status: u16, headers: &[(&str, &str)], body: impl Into<Vec<u8>>) -> Response {
    let mut response = http::Response::builder().status(status);
    for (name, value) in headers {
        response = response.header(*name, *value);
    }
    response.body(body.into()).unwrap().into()
}

fn environment(arguments: Vec<String>, send: impl Fn(&Request, &CancelToken) -> Result<Response> + Send + Sync + 'static) -> Environment {
    Environment {
        send: Box::new(send),
        extract: Box::new(|_, _, target, _| {
            portable(target, "1.1.0", &[(COMPONENT, "official DLL")]);
            Ok(())
        }),
        launch: Box::new(|_, _, _| unreachable!()),
        changed: Box::new(|| {}),
        arguments,
    }
}

/// Release 1.1.0 and its files by address.
fn published() -> (GithubRelease, HashMap<String, Vec<u8>>) {
    let name = "QAQ-Revival-1.1.0-win-x64-portable.rar";
    let archive = b"simulated archive".to_vec();
    let checksum = format!("{}  {name}\n", sha256(&archive)).into_bytes();
    let mut files = HashMap::new();
    let mut release = GithubRelease { tag_name: "v1.1.0".into(), html_url: format!("{REPOSITORY}tag/v1.1.0"), ..Default::default() };
    for (name, bytes) in [(name.to_owned(), archive), (format!("{name}.sha256"), checksum)] {
        let url = format!("{REPOSITORY}download/v1.1.0/{name}");
        release.assets.push(GithubAsset {
            name,
            browser_download_url: url.clone(),
            size: Some(bytes.len() as u64),
            digest: Some(format!("sha256:{}", sha256(&bytes))),
            ..Default::default()
        });
        files.insert(url, bytes);
    }
    (release, files)
}

#[test]
fn nothing_is_replaced_before_the_manager_quits_and_every_step_can_be_taken_back() {
    let fixture = Fixture::new();
    let root = &fixture.root;
    deploy(root);
    let (release, files) = published();
    let files = Arc::new(Mutex::new(files));
    let launched = Arc::new(Mutex::new(Vec::new()));
    let mut environment = environment(vec![], {
        let files = files.clone();
        move |request, _| {
            assert_eq!(request.method, Method::GET);
            Ok(respond(200, &[], files.lock().unwrap()[&request.url].clone()))
        }
    });
    environment.launch = Box::new({
        let launched = launched.clone();
        move |_, job, mode| launched.lock().unwrap().push((job.slot.clone(), mode))
    });
    let installer = Installer::new(root.clone(), "1.0.1".into(), environment);
    let lookup = |_: &CancelToken| Ok(Latest { status: 200, release: Some(release.clone()), ..Default::default() });
    let run = |action: InstallAction| {
        installer.action(&action, &Offer { version: Some("1.1.0"), lookup: &lookup }).unwrap();
        installer.state()
    };
    let version = || "1.1.0".to_owned();
    let code = |state: super::InstallerState| state.error.unwrap().code;

    assert_eq!(code(run(InstallAction::Download { version: "1.2.0".into() })), "wrongVersion");
    let archive = release.assets[0].browser_download_url.clone();
    let original = files.lock().unwrap().insert(archive.clone(), vec![0; 17]).unwrap();
    assert_eq!(code(run(InstallAction::Download { version: version() })), "checksum");
    files.lock().unwrap().insert(archive, original);
    put(root, UNRAR, "modified");
    assert_eq!(code(run(InstallAction::Download { version: version() })), "modifiedFile");
    put(root, UNRAR, "extractor");
    assert_eq!(fs::read_dir(root.join(HOME)).unwrap().count(), 1, "failed downloads are removed");

    let ready = run(InstallAction::Download { version: version() });
    assert_eq!((ready.phase, ready.target.as_deref()), (InstallPhase::Ready, Some("1.1.0")));
    assert_eq!(code(run(InstallAction::Install { version: version() })), "previewChanged");
    assert_eq!(code(run(InstallAction::ConfirmLocal { version: version(), review: "x".into() })), "previewChanged");
    let review = ready.review.unwrap();
    assert_eq!(run(InstallAction::ConfirmLocal { version: version(), review: review.clone() }).phase, InstallPhase::Queued);
    assert!(installer.action(&InstallAction::DryRun { version: version() }, &Offer { version: Some("1.1.0"), lookup: &lookup }).is_err());
    assert_eq!(run(InstallAction::Cancel).phase, InstallPhase::Idle);
    installer.on_quit();
    assert!(launched.lock().unwrap().is_empty());
    assert_eq!(content(root, MAIN), "1.0.1");

    let review = run(InstallAction::Download { version: version() }).review.filter(|next| *next == review).unwrap();
    run(InstallAction::ConfirmLocal { version: version(), review });
    installer.on_quit();
    let (slot, mode) = launched.lock().unwrap()[0].clone();
    assert_eq!(mode, Mode::Install);
    let engine = root.join(HOME).join(slot);
    assert_eq!(content(&engine, &format!("engine/{EXE}")), "program 1.0.1");
    assert!(content(&engine, "Recover.cmd").contains(r#""%~dp0engine\Mira.exe" --helper update recover"#));
    fixture.personal_files_are_untouched();
}

#[test]
fn going_back_needs_an_unchanged_updater_of_either_kind() {
    let fixture = Fixture::new();
    let root = &fixture.root;
    let job = fixture.install("1.0.0", "1.1.0");
    let slot = slot_path(root, &job).unwrap();
    worker::verify(root, &job).unwrap();

    let mut owned: BTreeMap<String, String> = serde_json::from_str(&content(&slot, "engine.json")).unwrap();
    // Slots written by both previous managers used the original executable name.
    let old = format!("engine/{LEGACY_EXE}");
    let new = format!("engine/{EXE}");
    fs::rename(slot.join(&new), slot.join(&old)).unwrap();
    let digest = owned.remove(&new).unwrap();
    owned.insert(old, digest);
    put(&slot, "engine.json", &serde_json::to_string(&owned).unwrap());
    worker::verify(root, &job).unwrap();
    let mut add = |name: &str| {
        put(&slot, name, name);
        owned.insert(name.into(), sha256(name));
        put(&slot, "engine.json", &serde_json::to_string(&owned).unwrap());
    };
    add("engine/worker.cjs");
    fails_with(worker::verify(root, &job), "checksum");
    for name in ["ffmpeg.dll", "icudtl.dat", "v8_context_snapshot.bin", "snapshot_blob.bin", "transaction.cjs", "payload.cjs"] {
        add(&format!("engine/{name}"));
    }
    worker::verify(root, &job).unwrap();
    put(&slot, "engine/payload.cjs", "changed");
    fails_with(worker::verify(root, &job), "checksum");
}
