//! Starts a program as a copy of itself under a random name, in the same folder.
//!
//! Beside each copy lies `.<name>.exe.runtime.json`, the record that makes it ours. Without a
//! record whose digest matches, a file is never touched, whatever it is called.

use std::{
    env,
    ffi::OsString,
    fs,
    io::Write,
    time::{SystemTime, UNIX_EPOCH},
};

use sha2::{Digest, Sha256};

use super::{
    LEGACY_PROGRAM, PROGRAM,
    executable_name::{name_fields, name_length, unchanged_prefix, write_name},
    manager_path,
};
use crate::{prelude::*, support::hash::hex, system::launch::Program};

/// A copy this young may not have been opened by the process it was made for.
const STARTING: i64 = 60_000;

/// `randomLaunch` in the configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RandomLaunch {
    /// The manager starts under a random name.
    pub manager: bool,
}

impl Default for RandomLaunch {
    fn default() -> Self {
        Self { manager: true }
    }
}

/// A copy ready to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedExecutable {
    pub source: PathBuf,
    pub executable: PathBuf,
    /// The random name without `.exe`.
    pub name: String,
    pub sha256: String,
}

/// How the manager goes on after [`start_manager`].
#[derive(Debug)]
pub enum ManagerStart {
    /// As this process. `name` is the random name it runs under, if any.
    Stay { name: Option<String> },
    /// As another file. Give up the single-instance lock, call [`Handover::start`] and exit.
    Handover(Handover),
}

/// The file that takes over from this process.
#[derive(Debug)]
#[must_use = "the manager does not start unless this is started"]
pub struct Handover {
    executable: PathBuf,
    arguments: Vec<OsString>,
    prepared: Option<PreparedExecutable>,
}

impl Handover {
    pub fn start(self) -> Result<()> {
        let started = Program::new(&self.executable).args(self.arguments).visible().detach();
        if let (Err(_), Some(copy)) = (&started, &self.prepared) {
            release(&copy.executable, &copy.source);
        }
        started.map(drop)
    }
}

/// The record of a copy. Version 1 did not have `source_sha256`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Identity {
    version: u32,
    source: String,
    executable: String,
    #[serde(default)]
    source_sha256: String,
    sha256: String,
    #[serde(default)]
    created_at: i64,
    /// The copy has started, so a later start needs a new name.
    #[serde(default)]
    activated: bool,
}

pub fn settings(config: &Config) -> RandomLaunch {
    from_value(config.value("randomLaunch"))
}

/// Anything but `false` means on.
fn from_value(value: &Value) -> RandomLaunch {
    RandomLaunch { manager: value["manager"] != Value::Bool(false) }
}

/// The setting as saved, for the start of the program, before the configuration is loaded.
pub fn read_settings(profile: &Path) -> RandomLaunch {
    ["config.json", "config.json.bak"]
        .iter()
        .find_map(|name| {
            let text = fs::read_to_string(profile.join(name)).ok()?;
            let config: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
            config.is_object().then(|| from_value(&config["randomLaunch"]))
        })
        .unwrap_or_default()
}

/// `r7bb28c52ac.exe` and the like.
pub fn is_random_name(name: &str) -> bool {
    name.strip_suffix(".exe").is_some_and(|stem| {
        let rest = stem.get(1..).unwrap_or_default();
        stem.starts_with(|first: char| first.is_ascii_lowercase())
            && (8..=24).contains(&rest.len())
            && rest.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn record_path(executable: &Path) -> PathBuf {
    executable.with_file_name(format!(".{}.runtime.json", file_name(executable)))
}

fn is_ordinary(file: &Path) -> bool {
    fs::symlink_metadata(file).is_ok_and(|data| data.is_file())
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as i64)
}

fn digest(file: &Path) -> Option<String> {
    crate::support::hash::sha256_file(file).ok()
}

fn is_digest(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// These independent reads must both match. Keep the on-disk verification separate from
/// computing the expected digests, including when the copy starts in another process.
fn intact(executable: &Path, expected: &str, source: &Path, original: &str) -> bool {
    std::thread::scope(|scope| {
        let verify_source = || digest(source).as_deref() == Some(original);
        let other = std::thread::Builder::new().spawn_scoped(scope, verify_source);
        let copy_ok = digest(executable).as_deref() == Some(expected);
        let source_ok = match other {
            Ok(thread) => thread.join().unwrap_or(false),
            Err(_) => verify_source(),
        };
        copy_ok && source_ok
    })
}

/// Metadata alone is not proof of ownership. Verify the file before acting on it.
fn read_record(executable: &Path, source: &Path) -> Option<Identity> {
    let name = file_name(executable);
    let record = record_path(executable);
    if !is_random_name(&name) || !paths::same(executable.parent()?, source.parent()?) || !is_ordinary(executable) || !is_ordinary(&record) {
        return None;
    }
    let identity: Identity = serde_json::from_slice(&fs::read(record).ok()?).ok()?;
    let known = match identity.version {
        1 => true,
        2 => is_digest(&identity.source_sha256),
        _ => false,
    };
    let matches_source = identity.source == file_name(source) || (source.ends_with(PROGRAM) && identity.source == LEGACY_PROGRAM);
    (known && matches_source && identity.executable == name && is_digest(&identity.sha256))
        .then_some(identity)
}

/// Copies `source` under a new random name and removes the copies earlier runs left.
pub fn prepare(source: &Path) -> Result<PreparedExecutable> {
    let source = paths::resolve(source);
    let is_program = source.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
    ensure!(is_program && is_ordinary(&source), t!("backend.randomExecutable.executableMissing"));
    let except = env::current_exe().unwrap_or_default();
    let (mut bytes, fields, prefix, shared, source_sha256) = std::thread::scope(|scope| -> Result<_> {
        // Finish cleanup before publishing any new files.
        if std::thread::Builder::new().spawn_scoped(scope, || cleanup(&source, &except)).is_err() {
            cleanup(&source, &except);
        }
        let bytes = fs::read(&source)?;
        let fields = name_fields(&bytes)?;
        let prefix = unchanged_prefix(&fields, bytes.len());
        let shared = Sha256::new().chain_update(&bytes[..prefix]);
        let source_sha256 = hex(shared.clone().chain_update(&bytes[prefix..]).finalize());
        Ok((bytes, fields, prefix, shared, source_sha256))
    })?;
    let digits = format!("{:024x}", rand::random::<u128>() >> 32);
    let name = format!("r{}", &digits[..name_length(&fields)? - 1]);
    let executable = source.with_file_name(format!("{name}.exe"));
    let mut copied = false;
    let copy = || -> Result<String> {
        write_name(&mut bytes, &fields, &name)?;
        let sha256 = hex(shared.chain_update(&bytes[prefix..]).finalize());
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&executable)?;
        copied = true;
        file.write_all(&bytes)?;
        drop(file);
        drop(bytes);
        ensure!(intact(&executable, &sha256, &source, &source_sha256), t!("backend.randomExecutable.executableCopyFailed"));
        let record = Identity {
            version: 2,
            source: file_name(&source),
            executable: file_name(&executable),
            source_sha256: source_sha256.clone(),
            sha256: sha256.clone(),
            created_at: now(),
            activated: false,
        };
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(record_path(&executable))?;
        file.write_all(&serde_json::to_vec(&record)?)?;
        Ok(sha256)
    };
    match copy() {
        Ok(sha256) => Ok(PreparedExecutable { source, executable, name, sha256 }),
        Err(error) => {
            if copied {
                let _ = fs::remove_file(&executable);
            }
            bail!("{}{error:#}", t!("backend.randomExecutable.randomCopyFailedPrefix"))
        }
    }
}

/// Removes a copy and its record. False when it is not ours or still runs.
pub fn release(executable: &Path, source: &Path) -> bool {
    read_record(executable, source).is_some_and(|record| remove_verified(executable, &record))
}

fn remove_verified(executable: &Path, record: &Identity) -> bool {
    // Windows refuses to delete a running program. Nothing is ever stopped to clean up.
    digest(executable).as_ref() == Some(&record.sha256)
        && fs::remove_file(executable).and_then(|()| fs::remove_file(record_path(executable))).is_ok()
}

/// Removes the copies earlier runs left beside `source`, but `except` and those just starting.
fn cleanup(source: &Path, except: &Path) {
    let Some(folder) = source.parent() else { return };
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(name) = name.strip_prefix('.').and_then(|name| name.strip_suffix(".runtime.json")) else { continue };
        let executable = folder.join(name);
        if !is_random_name(name) || paths::same(&executable, except) {
            continue;
        }
        if let Some(record) = read_record(&executable, source)
            && (record.activated || now().saturating_sub(record.created_at) >= STARTING)
        {
            remove_verified(&executable, &record);
        }
    }
}

/// Decides at the start of the program whether to go on under a random name.
/// Programs started from the build folder never do.
pub fn start_manager(arguments: Vec<OsString>, enabled: bool) -> Result<ManagerStart> {
    if paths::repository().is_some() {
        return Ok(ManagerStart::Stay { name: None });
    }
    let current = env::current_exe()?;
    let source = if current.ends_with(LEGACY_PROGRAM) { current.clone() } else { manager_path(paths::install_dir()) };
    decide(&current, &source, arguments, enabled)
}

fn decide(current: &Path, source: &Path, arguments: Vec<OsString>, enabled: bool) -> Result<ManagerStart> {
    let own = read_record(current, source);
    if !enabled {
        if own.is_some_and(|record| digest(current).as_ref() == Some(&record.sha256)) && is_ordinary(source) {
            // An old shortcut to a random copy.
            return Ok(ManagerStart::Handover(Handover { executable: source.to_path_buf(), arguments, prepared: None }));
        }
        cleanup(source, current);
        return Ok(ManagerStart::Stay { name: None });
    }
    if let Some(mut own) = own
        && own.version == 2
        && !own.activated
        && intact(current, &own.sha256, source, &own.source_sha256)
    {
        own.activated = true;
        fs::write(record_path(current), serde_json::to_vec(&own)?)?;
        let name = current.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        return Ok(ManagerStart::Stay { name: Some(name) });
    }
    let prepared = prepare(source)?;
    Ok(ManagerStart::Handover(Handover { executable: prepared.executable.clone(), arguments, prepared: Some(prepared) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::executable_name::tests::{names, program};

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join(PROGRAM);
        fs::write(&source, "original executable bytes").unwrap();
        (folder, source)
    }

    #[test]
    fn copies_are_exact_and_only_our_own_unchanged_ones_are_removed() {
        let (folder, source) = fixture();
        let first = prepare(&source).unwrap();
        let second = prepare(&source).unwrap();
        assert_ne!(first.executable, second.executable);
        assert!(is_random_name(&file_name(&first.executable)));
        assert_eq!(fs::read(&first.executable).unwrap(), fs::read(&source).unwrap());
        let foreign = folder.path().join(format!("r{}.exe", "a".repeat(24)));
        fs::write(&foreign, "mine").unwrap();
        fs::write(&second.executable, "changed").unwrap();
        assert!(!release(&second.executable, &source));
        cleanup(&source, Path::new(""));
        assert!(first.executable.exists(), "its process may still be starting");
        assert!(release(&first.executable, &source));
        assert!(!record_path(&first.executable).exists());
        assert!(foreign.exists() && second.executable.exists());
    }

    fn successor(start: ManagerStart) -> PathBuf {
        match start {
            ManagerStart::Handover(next) => next.executable,
            ManagerStart::Stay { .. } => panic!("stayed"),
        }
    }

    #[test]
    fn every_start_gets_a_new_name_and_follows_a_replaced_program() {
        let (_folder, source) = fixture();
        let first = successor(decide(&source, &source, vec!["--x".into()], true).unwrap());
        assert!(matches!(decide(&first, &source, vec![], true).unwrap(), ManagerStart::Stay { name: Some(_) }));
        let second = successor(decide(&first, &source, vec![], true).unwrap());
        assert_ne!(first, second);
        fs::write(&source, "updated executable bytes").unwrap();
        let third = successor(decide(&second, &source, vec![], true).unwrap());
        assert_eq!(fs::read(third).unwrap(), b"updated executable bytes");
    }

    #[test]
    fn switched_off_an_old_copy_hands_over_to_the_program_itself() {
        let (folder, source) = fixture();
        fs::write(folder.path().join("config.json"), "{broken").unwrap();
        fs::write(folder.path().join("config.json.bak"), r#"{"randomLaunch":{"manager":false}}"#).unwrap();
        assert_eq!(read_settings(folder.path()), RandomLaunch { manager: false });
        assert!(matches!(decide(&source, &source, vec![], false).unwrap(), ManagerStart::Stay { name: None }));
        let copy = prepare(&source).unwrap();
        assert_eq!(successor(decide(&copy.executable, &source, vec![], false).unwrap()), source);
    }

    #[test]
    fn a_copy_shows_its_random_name() {
        let (_folder, source) = fixture();
        fs::write(&source, program("QAQ-Revival", false)).unwrap();
        let copy = prepare(&source).unwrap();
        let record = read_record(&copy.executable, &source).unwrap();
        assert_eq!(record.source_sha256, digest(&source).unwrap());
        assert_eq!(record.sha256, digest(&copy.executable).unwrap());
        assert_ne!(record.source_sha256, record.sha256);
        let shown = names(&fs::read(&copy.executable).unwrap());
        assert_eq!(shown.len(), 4);
        assert!(shown.iter().all(|(_, text)| text.trim_end_matches(".exe") == copy.name));
        assert!(names(&fs::read(&source).unwrap()).iter().all(|(_, text)| text.starts_with("QAQ-Revival")));
    }
}
