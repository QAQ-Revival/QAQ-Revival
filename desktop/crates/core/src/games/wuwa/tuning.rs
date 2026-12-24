//! Presets for the distance at which characters are simplified and for texture streaming, and the
//! import of a `DeviceProfiles.ini`.
//!
//! Every change is recorded in `game-settings-backups/wuthering-waves/latest.json` with the files
//! as they were, so the last one can be undone.

use std::{
    fs, io,
    sync::LazyLock,
};

use regex::Regex;

use super::{LAUNCHER, number};
use crate::{
    install::mi_forks::sha256,
    json_store,
    prelude::*,
    support::js,
};

/// From this camera angle on, characters switch to a simplified mesh that Mods do not replace.
pub const FOV: &str = "r.Kuro.SkeletalMesh.DistanceLODBaseFOV";
pub const BASE_FOV: f64 = 165.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    Default,
    Community36,
    StableTextures,
    Legacy2024,
    /// The user's own `DeviceProfiles.ini`; see `import_device_profile`.
    DeviceProfile,
    /// Values none of the presets sets.
    Custom,
    /// Only in records: the change that undid another one.
    Restore,
}

/// A preset the page offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetInfo {
    pub id: Preset,
    pub name: String,
    pub description: String,
}

/// The values in the game's files now. `NaN` stands for text that is not a number.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TuningValues {
    pub fov: Option<f64>,
    pub distance: Option<f64>,
    pub fully_load: Option<f64>,
    pub hidden: Option<f64>,
    pub frames: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TuningPaths {
    pub user: PathBuf,
    pub engine: PathBuf,
    pub device: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tuning {
    /// Names the files as they are. A change is refused when they are no longer the ones shown.
    pub revision: String,
    pub values: TuningValues,
    pub preset: Preset,
    pub presets: Vec<PresetInfo>,
    pub can_restore: bool,
    pub paths: TuningPaths,
    /// What to tell the user after a change.
    pub message: Option<String>,
}

/// The text of an INI file with what is needed to write it back in the same encoding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IniFile {
    pub text: String,
    bom: Vec<u8>,
    wide: bool,
}

impl IniFile {
    /// Reads UTF-8 or UTF-16 LE. No bytes is an empty UTF-8 file.
    pub fn decode(bytes: Option<&[u8]>) -> Result<Self> {
        let Some(bytes) = bytes else { return Ok(Self::default()) };
        if bytes.starts_with(&[0xfe, 0xff]) {
            bail!(t!("backend.wuwaTuning.unsupportedBigEndianConfig"));
        }
        let wide = bytes.starts_with(&[0xff, 0xfe]);
        let bom: &[u8] = if wide {
            &bytes[..2]
        } else if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
            &bytes[..3]
        } else {
            &[]
        };
        let contents = &bytes[bom.len()..];
        let text = if wide {
            let units: Vec<u16> = contents.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
            String::from_utf16(&units).ok()
        } else {
            String::from_utf8(contents.to_vec()).ok()
        };
        match text.filter(|text| !text.contains(['\u{fffd}', '\0'])) {
            Some(text) => Ok(Self { text, bom: bom.to_vec(), wide }),
            None => bail!(t!("backend.wuwaTuning.unknownConfigEncoding")),
        }
    }

    /// `text` in this file's encoding.
    pub fn encode(&self, text: &str) -> Vec<u8> {
        let mut bytes = self.bom.clone();
        if self.wide {
            bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        } else {
            bytes.extend(text.as_bytes());
        }
        bytes
    }
}

/// The keys to set in one section. No value takes the key out.
pub type IniSection<'a> = (&'a str, &'a [(&'a str, Option<f64>)]);

/// The section a line opens.
pub(super) fn heading(line: &str) -> Option<&str> {
    static HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\[([^\]]+)\]").unwrap());
    Some(HEADING.captures(line)?.get(1)?.as_str())
}

pub(super) fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line))
}

pub(super) fn line_end(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// Sets console variables. Every named key is first taken out of all sections the engine reads
/// them from, so that no older value competes.
pub fn edit_ini(text: &str, sections: &[IniSection]) -> String {
    static ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*([^;#=]+?)\s*=").unwrap());
    let managed: Vec<String> =
        sections.iter().flat_map(|(_, values)| values.iter()).map(|(key, _)| key.to_lowercase()).collect();
    let mut section = String::new();
    let mut kept: Vec<String> = Vec::new();
    for line in lines(text) {
        if let Some(name) = heading(line) {
            section = name.to_lowercase();
        }
        let read = matches!(section.as_str(), "consolevariables" | "systemsettings" | "/script/engine.renderersettings");
        let key = ASSIGNMENT.captures(line).map(|found| found[1].trim().to_lowercase());
        if !(read && key.is_some_and(|key| managed.contains(&key))) {
            kept.push(line.to_owned());
        }
    }
    for (name, values) in sections {
        let additions: Vec<String> = values
            .iter()
            .filter_map(|(key, value)| Some(format!("{key}={}", js::number((*value)?))))
            .collect();
        if additions.is_empty() {
            continue;
        }
        let header = format!("[{}]", name.to_lowercase());
        match kept.iter().position(|line| line.trim().to_lowercase() == header) {
            Some(index) => {
                kept.splice(index + 1..index + 1, additions);
            }
            None => {
                if kept.last().is_some_and(|line| !line.is_empty()) {
                    kept.push(String::new());
                }
                kept.push(format!("[{name}]"));
                kept.extend(additions);
                kept.push(String::new());
            }
        }
    }
    kept.join(line_end(text))
}

/// The last value of a key, whatever section it is in.
pub fn ini_value(text: &str, key: &str) -> Option<f64> {
    let pattern = Regex::new(&format!(r"(?mi)^\s*{}\s*=\s*([^;#\r\n]+)", regex::escape(key))).ok()?;
    pattern.captures_iter(text).last().map(|found| number(&found[1]))
}

const DISTANCE: &str = "r.Kuro.SkeletalMesh.LODDistanceScale";
const FULL: &str = "r.Streaming.FullyLoadUsedTextures";
const HIDDEN: &str = "r.Streaming.HiddenPrimitiveScale";
const FRAMES: &str = "r.Streaming.FramesForFullUpdate";

fn presets() -> Vec<PresetInfo> {
    [
        (Preset::Default, "baseline"),
        (Preset::Community36, "detailed"),
        (Preset::StableTextures, "texture"),
        (Preset::Legacy2024, "distance"),
    ]
    .map(|(id, text)| PresetInfo {
        id,
        name: t!(format!("backend.wuwaTuning.{text}Name")),
        description: t!(format!("backend.wuwaTuning.{text}Description")),
    })
    .into()
}

/// The key a file has in records and the name of its backup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    User,
    Engine,
    Device,
}

impl Target {
    const ALL: [Self; 3] = [Self::User, Self::Engine, Self::Device];

    fn key(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Engine => "engine",
            Self::Device => "device",
        }
    }
    fn relative(self) -> &'static str {
        match self {
            Self::User => "Client/Config/UserEngine.ini",
            Self::Engine => "Client/Saved/Config/WindowsNoEditor/Engine.ini",
            Self::Device => "Client/Saved/Config/WindowsNoEditor/DeviceProfiles.ini",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ChangeStatus {
    /// Written before the files are: they may hold either side of the change.
    Prepared,
    Applied,
    Restored,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    key: String,
    file: PathBuf,
    /// The digests on both sides of the change; nothing where there is no file.
    before: Option<String>,
    after: Option<String>,
}

/// The `DeviceProfiles.ini` from before the first import, which every other preset brings back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Baseline {
    /// The change whose backup holds it.
    id: String,
    file: PathBuf,
    sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ManagedProfile {
    baseline: Baseline,
    after: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangeRecord {
    version: u32,
    id: String,
    preset: String,
    status: ChangeStatus,
    entries: Vec<Entry>,
    #[serde(default)]
    device_profile_before: Option<ManagedProfile>,
    /// Missing in records from before baselines were kept.
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    device_profile: Option<Option<ManagedProfile>>,
}

/// Keeps `null` apart from a missing field.
fn present<'de, D: serde::Deserializer<'de>>(reader: D) -> std::result::Result<Option<Option<ManagedProfile>>, D::Error> {
    Option::deserialize(reader).map(Some)
}

impl ChangeRecord {
    fn is_id(id: &str) -> bool {
        id.len() == 36 && id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f' | b'-'))
    }

    fn managed_profile(&self) -> Option<ManagedProfile> {
        if let Some(profile) = &self.device_profile {
            return profile.clone();
        }
        // The original import can still be undone.
        let imported = self.preset == "device-profile" && self.status == ChangeStatus::Applied;
        let entry = self.entries.iter().find(|entry| imported && entry.key == Target::Device.key())?;
        Some(ManagedProfile {
            baseline: Baseline { id: self.id.clone(), file: entry.file.clone(), sha256: entry.before.clone() },
            after: entry.after.clone(),
        })
    }
}

struct FileState {
    target: Target,
    file: PathBuf,
    bytes: Option<Vec<u8>>,
}

impl FileState {
    fn digest(&self) -> Option<String> {
        self.bytes.as_deref().map(sha256)
    }
}

struct Files {
    states: [FileState; 3],
    revision: String,
}

impl Files {
    fn get(&self, target: Target) -> &FileState {
        &self.states[target as usize]
    }
    fn named(&self, key: &str) -> Option<&FileState> {
        self.states.iter().find(|state| state.target.key() == key)
    }
}

/// A file's contents, nothing when it does not exist. Links and large files are refused.
fn read(file: &Path) -> Result<Option<Vec<u8>>> {
    let data = match fs::symlink_metadata(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        data => data?,
    };
    ensure!(data.is_file() && data.len() <= 2 * 1024 * 1024, t!("backend.wuwaTuning.unsupportedConfigFile"));
    Ok(Some(fs::read(file)?))
}

/// Puts contents in place in one step, or removes the file.
fn put(file: &Path, contents: Option<&[u8]>, id: &str) -> Result<()> {
    let Some(contents) = contents else {
        if file.exists() {
            fs::remove_file(file)?;
        }
        return Ok(());
    };
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut temporary = file.as_os_str().to_owned();
    temporary.push(format!(".qaq-{id}"));
    let temporary = PathBuf::from(temporary);
    let result = fs::write(&temporary, contents).and_then(|()| fs::rename(&temporary, file));
    if temporary.exists() {
        let _ = fs::remove_file(&temporary);
    }
    Ok(result?)
}

/// Where the values of a game are and where changes are recorded. Its changes must not run at the same time.
pub struct Tuner {
    /// The folder of `Wuthering Waves.exe`.
    pub game_root: Option<PathBuf>,
    pub backup_dir: PathBuf,
}

struct Change<'a> {
    preset: &'a str,
    files: Vec<(Target, Option<Vec<u8>>)>,
    profile_before: Option<ManagedProfile>,
    profile_after: Option<ManagedProfile>,
    /// The device profile in `files` is an import, and `profile_after` follows from it.
    imports_profile: bool,
}

impl Tuner {
    fn record_file(&self) -> PathBuf {
        self.backup_dir.join("latest.json")
    }

    fn files(&self) -> Result<Files> {
        let root = self.game_root.as_deref().filter(|root| root.join(LAUNCHER).exists() && root.join("Client").exists());
        let Some(root) = root else { bail!(t!("backend.wuwaTuning.gameExecutableRequired")) };
        let located = Target::ALL.map(|target| (target, paths::resolve(root.join(target.relative()))));
        for (_, file) in &located {
            for part in file.ancestors().filter(|part| part.parent().is_some()) {
                let linked = fs::symlink_metadata(part).is_ok_and(|data| data.file_type().is_symlink());
                ensure!(!linked, t!("backend.wuwaTuning.linkedConfigPath"));
            }
        }
        let [user, engine, device] = located.map(|(target, file)| -> Result<FileState> {
            let bytes = read(&file)?;
            Ok(FileState { target, file, bytes })
        });
        let states = [user?, engine?, device?];
        let digests: Vec<_> = states.iter().map(|state| (&state.file, state.digest())).collect();
        let revision = sha256(serde_json::to_string(&digests)?.as_bytes());
        Ok(Files { states, revision })
    }

    /// The last change, or nothing when there is none that can be read.
    fn latest(&self) -> Option<ChangeRecord> {
        let mut record: ChangeRecord = json_store::read(&self.record_file()).ok()?;
        // Records of earlier versions also hold the XXMI Launcher's configuration, which no longer takes part.
        record.entries.retain(|entry| entry.key != "launcher");
        Some(record)
    }

    pub fn get(&self) -> Result<Tuning> {
        let files = self.files()?;
        let user = IniFile::decode(files.get(Target::User).bytes.as_deref())?.text;
        let engine = IniFile::decode(files.get(Target::Engine).bytes.as_deref())?.text;
        let values = TuningValues {
            fov: ini_value(&user, FOV),
            distance: ini_value(&engine, DISTANCE),
            fully_load: ini_value(&engine, FULL),
            hidden: ini_value(&engine, HIDDEN),
            frames: ini_value(&engine, FRAMES),
        };
        let mut preset = match values {
            TuningValues { fov: Some(384.), hidden: Some(50.), frames: Some(0.), distance: None, fully_load: None } => {
                Preset::Community36
            }
            TuningValues { hidden: Some(40.), frames: None, distance: None, fully_load: None, .. } => Preset::StableTextures,
            TuningValues { distance: Some(20.), fully_load: Some(1.), hidden: None, frames: None, .. } => Preset::Legacy2024,
            TuningValues { fov: None | Some(BASE_FOV), distance: None, fully_load: None, hidden: None, frames: None } => {
                Preset::Default
            }
            _ => Preset::Custom,
        };
        let record = self.latest();
        let can_restore = record.as_ref().is_some_and(|record| {
            record.status != ChangeStatus::Restored
                && record.entries.iter().all(|entry| {
                    files.named(&entry.key).is_some_and(|state| {
                        let digest = state.digest();
                        state.file == entry.file
                            && (digest == entry.after || record.status == ChangeStatus::Prepared && digest == entry.before)
                    })
                })
        });
        let device = files.get(Target::Device);
        let profile = record.and_then(|record| record.managed_profile());
        if profile.is_some_and(|profile| profile.baseline.file == device.file && profile.after == device.digest()) {
            preset = Preset::DeviceProfile;
        }
        let [user, engine, device] = Target::ALL.map(|target| files.get(target).file.clone());
        Ok(Tuning {
            revision: files.revision,
            values,
            preset,
            presets: presets(),
            can_restore,
            paths: TuningPaths { user, engine, device },
            message: None,
        })
    }

    fn write_record(&self, record: &ChangeRecord) -> Result<()> {
        Ok(fs::write(self.record_file(), serde_json::to_string(record)?)?)
    }

    fn commit(&self, files: &Files, change: Change) -> Result<Tuning> {
        let previous = read(&self.record_file())?;
        let id = uuid::Uuid::new_v4().to_string();
        let folder = self.backup_dir.join(&id);
        fs::create_dir_all(&folder)?;
        let mut entries = Vec::new();
        for (target, contents) in &change.files {
            let state = files.get(*target);
            if let Some(bytes) = &state.bytes {
                fs::write(folder.join(format!("{}.bak", target.key())), bytes)?;
            }
            entries.push(Entry {
                key: target.key().into(),
                file: state.file.clone(),
                before: state.digest(),
                after: contents.as_deref().map(sha256),
            });
        }
        let device = entries.iter().find(|entry| change.imports_profile && entry.key == Target::Device.key());
        let profile_after = match device {
            Some(device) => Some(ManagedProfile {
                baseline: change.profile_before.as_ref().map(|profile| profile.baseline.clone()).unwrap_or(Baseline {
                    id: id.clone(),
                    file: device.file.clone(),
                    sha256: device.before.clone(),
                }),
                after: device.after.clone(),
            }),
            None => change.profile_after,
        };
        let mut record = ChangeRecord {
            version: 1,
            id: id.clone(),
            preset: change.preset.into(),
            status: ChangeStatus::Prepared,
            entries,
            device_profile_before: change.profile_before,
            device_profile: Some(profile_after),
        };
        fs::write(folder.join("manifest.json"), serde_json::to_string(&record)?)?;
        self.write_record(&record)?;
        let mut written = 0;
        let result = (|| {
            ensure!(self.files()?.revision == files.revision, t!("backend.wuwaTuning.configChangedDuringApply"));
            for ((target, contents), entry) in change.files.iter().zip(&record.entries) {
                written += 1;
                let file = &files.get(*target).file;
                put(file, contents.as_deref(), &id)?;
                let same = read(file)?.as_deref().map(sha256) == entry.after;
                ensure!(same, t!("backend.genshinDiagnostics.writeVerificationFailed"));
            }
            record.status = ChangeStatus::Applied;
            self.write_record(&record)
        })();
        if let Err(error) = result {
            for (target, _) in change.files[..written].iter().rev() {
                // The record stays when a file cannot be put back, so that the change can still be undone.
                let state = files.get(*target);
                if read(&state.file).ok().as_ref() != Some(&state.bytes) {
                    put(&state.file, state.bytes.as_deref(), &id)?;
                }
            }
            match previous {
                Some(bytes) => fs::write(self.record_file(), bytes)?,
                None => fs::remove_file(self.record_file())?,
            }
            return Err(error);
        }
        Ok(Tuning { message: Some(t!("backend.wuwaTuning.configurationApplied")), ..self.get()? })
    }

    /// `stopped` fails while the game runs. It is asked after the files were read, before anything is written.
    fn change<T>(&self, stopped: impl FnOnce() -> Result<()>, action: impl FnOnce(Files) -> Result<T>) -> Result<T> {
        let files = self.files()?;
        stopped()?;
        action(files)
    }

    /// Applies a preset, or `profile` as the game's `DeviceProfiles.ini` with the default values.
    pub fn apply(
        &self,
        preset: Preset,
        profile: Option<&Path>,
        revision: &str,
        stopped: impl FnOnce() -> Result<()>,
    ) -> Result<Tuning> {
        ensure!(!matches!(preset, Preset::Custom | Preset::Restore), t!("backend.wuwaTuning.unknownProfile"));
        self.change(stopped, |files| {
            ensure!(revision == files.revision, t!("backend.wuwaTuning.configChanged"));
            let user = IniFile::decode(files.get(Target::User).bytes.as_deref())?;
            let engine = IniFile::decode(files.get(Target::Engine).bytes.as_deref())?;
            let fov = match preset {
                Preset::Community36 => 384.,
                Preset::StableTextures => ini_value(&user.text, FOV).unwrap_or(BASE_FOV),
                _ => BASE_FOV,
            };
            let only = |wanted, value| (preset == wanted).then_some(value);
            let hidden = only(Preset::Community36, 50.).or(only(Preset::StableTextures, 40.));
            let user_text = edit_ini(
                &user.text,
                &[("ConsoleVariables", &[(FOV, Some(fov)), (DISTANCE, None), (FULL, None), (HIDDEN, None), (FRAMES, None)])],
            );
            let engine_text = edit_ini(
                &engine.text,
                &[
                    (
                        "ConsoleVariables",
                        &[(FOV, None), (DISTANCE, only(Preset::Legacy2024, 20.)), (FULL, only(Preset::Legacy2024, 1.))],
                    ),
                    ("SystemSettings", &[(HIDDEN, hidden), (FRAMES, only(Preset::Community36, 0.))]),
                ],
            );
            let mut changed =
                vec![(Target::User, Some(user.encode(&user_text))), (Target::Engine, Some(engine.encode(&engine_text)))];
            let last = self.latest();
            let pending = last.as_ref().is_some_and(|record| record.status == ChangeStatus::Prepared);
            ensure!(!pending, t!("backend.wuwaTuning.pendingApplication"));
            let imported = last.and_then(|record| record.managed_profile());
            if let Some(ManagedProfile { baseline, after }) = &imported {
                ensure!(ChangeRecord::is_id(&baseline.id), t!("backend.wuwaTuning.invalidDeviceProfileBackup"));
                let device = files.get(Target::Device);
                let unchanged = baseline.file == device.file && device.digest() == *after;
                ensure!(unchanged, t!("backend.wuwaTuning.deviceProfileChanged"));
                let original = match baseline.sha256 {
                    Some(_) => read(&self.backup_dir.join(&baseline.id).join("device.bak"))?,
                    None => None,
                };
                let intact = original.as_deref().map(sha256) == baseline.sha256;
                ensure!(intact, t!("backend.wuwaTuning.deviceProfileBackupInvalid"));
                if preset != Preset::DeviceProfile {
                    changed.push((Target::Device, original));
                }
            }
            if preset == Preset::DeviceProfile {
                changed.push((Target::Device, Some(read_profile(profile)?)));
            }
            self.commit(
                &files,
                Change {
                    preset: match preset {
                        Preset::Community36 => "community36",
                        Preset::StableTextures => "stable-textures",
                        Preset::Legacy2024 => "legacy2024",
                        Preset::DeviceProfile => "device-profile",
                        _ => "default",
                    },
                    files: changed,
                    profile_before: imported,
                    profile_after: None,
                    imports_profile: preset == Preset::DeviceProfile,
                },
            )
        })
    }

    /// Puts the files back as they were before the last change.
    pub fn restore(&self, revision: &str, stopped: impl FnOnce() -> Result<()>) -> Result<Tuning> {
        self.change(stopped, |files| {
            ensure!(revision == files.revision, t!("backend.wuwaTuning.configChangedBeforeRestore"));
            let record = self.latest().filter(|record| {
                record.status != ChangeStatus::Restored && ChangeRecord::is_id(&record.id) && !record.entries.is_empty()
            });
            let Some(record) = record else { bail!(t!("backend.wuwaTuning.backupMissing")) };
            let mut changed = Vec::new();
            for entry in &record.entries {
                let state = files.named(&entry.key).filter(|state| state.file == entry.file);
                let Some(state) = state else { bail!(t!("backend.wuwaTuning.gamePathChanged")) };
                let digest = state.digest();
                let ours = digest == entry.after || record.status == ChangeStatus::Prepared && digest == entry.before;
                ensure!(ours, t!("backend.wuwaTuning.modifiedConfigPreserved"));
                let bytes = match entry.before {
                    Some(_) => read(&self.backup_dir.join(&record.id).join(format!("{}.bak", entry.key)))?,
                    None => None,
                };
                let intact = bytes.as_deref().map(sha256) == entry.before;
                ensure!(intact, t!("backend.wuwaTuning.backupVerificationFailed"));
                changed.push((state.target, bytes));
            }
            let result = self.commit(
                &files,
                Change {
                    preset: "restore",
                    files: changed,
                    profile_before: record.managed_profile(),
                    profile_after: record.device_profile_before.clone(),
                    imports_profile: false,
                },
            )?;
            if let Some(mut next) = self.latest() {
                next.status = ChangeStatus::Restored;
                self.write_record(&next)?;
            }
            Ok(Tuning {
                can_restore: false,
                message: Some(t!("backend.wuwaTuning.configurationRestored")),
                ..result
            })
        })
    }
}

/// A `DeviceProfiles.ini` to import, checked to be one.
fn read_profile(file: Option<&Path>) -> Result<Vec<u8>> {
    static SECTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\[[^\]\r\n]+\sDeviceProfile\]").unwrap());
    static VARIABLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?mi)^\s*\+?CVars\s*=").unwrap());
    let file = file.filter(|file| file.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("ini")));
    let Some(file) = file else { bail!(t!("backend.wuwaTuning.deviceProfileFileRequired")) };
    let bytes = read(file)?;
    let text = IniFile::decode(bytes.as_deref())?.text;
    match bytes {
        Some(bytes) if SECTION.is_match(&text) && VARIABLE.is_match(&text) => Ok(bytes),
        _ => bail!(t!("backend.wuwaTuning.invalidDeviceProfile")),
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::OpenOptionsExt as _;

    use super::*;

    struct Fixture {
        folder: tempfile::TempDir,
        tuner: Tuner,
    }

    impl Fixture {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let root = folder.path().join("Game");
            let tuner = Tuner { game_root: Some(root.clone()), backup_dir: folder.path().join("backups") };
            fs::create_dir_all(root.join("Client/Config")).unwrap();
            fs::create_dir_all(root.join("Client/Saved/Config/WindowsNoEditor")).unwrap();
            fs::write(root.join(LAUNCHER), "").unwrap();
            fs::write(
                root.join(Target::User.relative()),
                format!("; keep user note\r\n[ConsoleVariables]\r\n{FOV}=384\r\nr.Other=7\r\n"),
            )
            .unwrap();
            fs::write(
                root.join(Target::Engine.relative()),
                format!("[Core.System]\nPaths=custom-path\n[SystemSettings]\n{HIDDEN}=50\n{FRAMES}=0\nr.Other=9\n"),
            )
            .unwrap();
            Self { folder, tuner }
        }
        fn file(&self, target: Target) -> PathBuf {
            self.folder.path().join("Game").join(target.relative())
        }
        fn bytes(&self) -> [Option<Vec<u8>>; 3] {
            Target::ALL.map(|target| fs::read(self.file(target)).ok())
        }
        fn apply(&self, preset: Preset) -> Result<Tuning> {
            self.tuner.apply(preset, None, &self.tuner.get()?.revision, || Ok(()))
        }
        fn import(&self, name: &str) -> Result<Tuning> {
            let file = self.folder.path().join(name);
            self.tuner.apply(Preset::DeviceProfile, Some(&file), &self.tuner.get()?.revision, || Ok(()))
        }
        fn restore(&self) -> Result<Tuning> {
            self.tuner.restore(&self.tuner.get()?.revision, || Ok(()))
        }
        fn profile(&self, name: &str, value: u32) -> Vec<u8> {
            let text = format!("[Windows DeviceProfile]\n+CVars=r.Foo={value}\n");
            fs::write(self.folder.path().join(name), &text).unwrap();
            text.into_bytes()
        }
    }

    #[test]
    fn keys_move_between_sections_and_line_ends_stay() {
        let edited = edit_ini(
            "; note\r\n[SystemSettings]\r\na.B = 1 ; old\r\nc=2\r\n[Other]\r\na.b=9",
            &[("ConsoleVariables", &[("a.b", Some(-1.))]), ("SystemSettings", &[("d", Some(0.5)), ("c", None)])],
        );
        assert_eq!(
            edited,
            "; note\r\n[SystemSettings]\r\nd=0.5\r\n[Other]\r\na.b=9\r\n\r\n[ConsoleVariables]\r\na.b=-1\r\n"
        );
        assert_eq!(edit_ini("", &[("A", &[("b", Some(1.))])]), "\n[A]\nb=1\n");
        assert_eq!(ini_value("a.b=1\nA.B = 2 ; two\nxa.b=3", "a.b"), Some(2.));
        assert!(ini_value("a=text", "a").unwrap().is_nan());
        assert_eq!(ini_value("a.b=1", "a-b"), None);
    }

    #[test]
    fn files_keep_their_encoding() {
        let wide: Vec<u8> = "\u{feff}键=1".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let file = IniFile::decode(Some(&wide)).unwrap();
        assert_eq!((file.text.as_str(), file.encode(&file.text)), ("键=1", wide));
        let marked = "\u{feff}a=1".as_bytes();
        assert_eq!(IniFile::decode(Some(marked)).unwrap().encode("a=1"), marked);
        assert!(IniFile::decode(Some(b"a=\xff")).is_err());
        assert!(IniFile::decode(Some(b"\xfe\xff\0a")).is_err());
    }

    #[test]
    fn presets_drop_competing_keys_and_restore_gives_back_the_exact_bytes() {
        let fixture = Fixture::new();
        let original = fixture.bytes();
        assert_eq!(fixture.tuner.get().unwrap().preset, Preset::Community36);
        let result = fixture.apply(Preset::Legacy2024).unwrap();
        assert_eq!((result.preset, result.can_restore), (Preset::Legacy2024, true));
        assert_eq!((result.values.fov, result.values.hidden, result.values.frames), (Some(165.), None, None));
        assert!(fs::read_to_string(fixture.file(Target::Engine)).unwrap().contains("Paths=custom-path"));
        assert!(fs::read_to_string(fixture.file(Target::User)).unwrap().contains("r.Other=7\r\n"));
        assert!(!fixture.restore().unwrap().can_restore);
        assert_eq!(fixture.bytes(), original);
        let result = fixture.apply(Preset::StableTextures).unwrap();
        assert_eq!((result.values.hidden, result.values.fov, result.values.frames), (Some(40.), Some(384.), None));
    }

    #[test]
    fn a_stale_view_a_running_game_and_later_edits_are_refused() {
        let fixture = Fixture::new();
        let revision = fixture.tuner.get().unwrap().revision;
        let mut engine = fs::read(fixture.file(Target::Engine)).unwrap();
        engine.extend(b"; external edit\n");
        fs::write(fixture.file(Target::Engine), engine).unwrap();
        assert!(fixture.tuner.apply(Preset::Default, None, &revision, || Ok(())).is_err());
        let original = fixture.bytes();
        let revision = fixture.tuner.get().unwrap().revision;
        let running = fixture.tuner.apply(Preset::Default, None, &revision, || bail!("running"));
        assert_eq!(running.unwrap_err().to_string(), "running");
        assert_eq!(fixture.bytes(), original);
        fixture.apply(Preset::Default).unwrap();
        fs::write(fixture.file(Target::User), "; newer").unwrap();
        assert!(!fixture.tuner.get().unwrap().can_restore);
        assert!(fixture.restore().is_err());
    }

    #[test]
    fn a_failed_write_puts_back_the_files_and_the_record() {
        let fixture = Fixture::new();
        let files = fixture.tuner.files().unwrap();
        let original = fixture.bytes();
        let change = Change {
            preset: "default",
            files: vec![(Target::User, Some(b"new".to_vec())), (Target::Engine, Some(b"new".to_vec()))],
            profile_before: None,
            profile_after: None,
            imports_profile: false,
        };
        // Another program reads the second file and does not let go of it.
        const FILE_SHARE_READ: u32 = 1;
        let engine = fixture.file(Target::Engine);
        let blocked = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&engine).unwrap();
        assert!(fixture.tuner.commit(&files, change).is_err());
        drop(blocked);
        assert_eq!(fixture.bytes(), original);
        assert!(!fixture.tuner.record_file().exists());
    }

    #[test]
    fn repeated_imports_and_undo_keep_the_profile_from_before_the_first() {
        for original in [None, Some(&b"; original user profile\r\n[Windows DeviceProfile]\r\n+CVars=r.User=7\r\n"[..])] {
            let fixture = Fixture::new();
            let device = fixture.file(Target::Device);
            if let Some(bytes) = original {
                fs::write(&device, bytes).unwrap();
            }
            let a = fixture.profile("a.ini", 1);
            let b = fixture.profile("b.ini", 2);
            fs::write(fixture.folder.path().join("bad.ini"), "[Other]\nanything=1\n").unwrap();
            assert!(fixture.import("bad.ini").is_err());
            fixture.import("a.ini").unwrap();
            fixture.import("b.ini").unwrap();
            fixture.restore().unwrap();
            assert_eq!(fs::read(&device).unwrap(), a);
            assert_eq!(fixture.tuner.get().unwrap().preset, Preset::DeviceProfile);
            fixture.import("b.ini").unwrap();
            fixture.apply(Preset::Default).unwrap();
            assert_eq!(fs::read(&device).ok().as_deref(), original);
            fixture.restore().unwrap();
            assert_eq!(fs::read(&device).unwrap(), b);
            fixture.apply(Preset::Community36).unwrap();
            assert_eq!(fs::read(&device).ok().as_deref(), original);
        }
    }

    #[test]
    fn a_record_of_an_earlier_version_can_be_undone() {
        let fixture = Fixture::new();
        let original = fixture.bytes();
        fixture.apply(Preset::Default).unwrap();
        let file = fixture.tuner.record_file();
        let mut record: Value = json_store::read(&file).unwrap();
        let launcher = json!({ "key": "launcher", "file": "C:\\XXMI Launcher Config.json", "before": "x", "after": "y" });
        record["entries"].as_array_mut().unwrap().insert(0, launcher);
        let fields = record.as_object_mut().unwrap();
        fields.shift_remove("deviceProfile");
        fields.shift_remove("deviceProfileBefore");
        fs::write(&file, record.to_string()).unwrap();
        assert!(fixture.tuner.get().unwrap().can_restore);
        fixture.restore().unwrap();
        assert_eq!(fixture.bytes(), original);
    }
}
