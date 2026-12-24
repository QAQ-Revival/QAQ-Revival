//! Finds out which Mods are drawn right now by observing flags that Mods already keep, without
//! rewriting a Mod's own scripts.
//!
//! Many Mods set `$object_detected` (or `$active`) to 1 in the override that draws them and to 0
//! after each frame. For every such Mod an observer file is written that joins the Mod's
//! namespace and copies its flags into variables of ours, which the loader publishes in
//! [shared memory](super::activity_channel). The numbered variables belong to a token; a new set
//! of Mods gets a new token, so an old script set still loaded in the game is never misread.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use anyhow::{Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::activity_channel::{ActivityChannel, Fingerprint, MAX_SENSORS, MAX_TOKEN, Sample, supports_activity_channel};
use crate::{
    characters::directories::CharacterEntry,
    mods::ini_files::{self, Script},
    support::{collate, js, task},
};

const NAMESPACE: &str = "QAQM\\Activity";
const INCLUDE: &str = "[IncludeQAQMActivity]\ninclude = qaqm\\qaqm_activity.ini";
const TRANSPORT: &str = "memory-v1";
/// Milliseconds without a new frame after which the game counts as gone.
const LONGEST_SILENCE: i64 = 6500;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveMod {
    pub character_name: String,
    pub mod_name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityStatus {
    /// No loader or no Mod that reports.
    #[default]
    Unsupported,
    /// The game is not running or has not reloaded its scripts yet.
    Waiting,
    Live,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub status: ActivityStatus,
    pub mods: Vec<ActiveMod>,
    /// When the game last reported, in milliseconds since 1970.
    pub sampled_at: Option<i64>,
}

impl Activity {
    fn empty(status: ActivityStatus) -> Self {
        Self { status, ..Default::default() }
    }
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is constant")
}

/// The flags a script raises while its Mod is drawn. All three are required: a declaration, an
/// assignment in an override, and a reset after each frame. A switched-on toggle or any other
/// `$active` variable is no evidence.
fn activity_flags(script: &str) -> Vec<String> {
    static DECLARATION: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?i)^\s*global\s+\$(object_detected|active\d*)(?:\W|$)"));
    static ASSIGNMENT: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?i)^\s*(post\s+)?\$(object_detected|active\d*)\s*=\s*([01])\s*(?:;.*)?$"));
    #[derive(PartialEq)]
    enum Section {
        Present,
        Override,
        Other,
    }
    let mut section = Section::Other;
    let mut declared: Vec<&str> = Vec::new();
    let (mut raised, mut reset, mut cleared) = (HashSet::new(), HashSet::new(), HashSet::new());
    for line in script.trim_start_matches('\u{feff}').lines() {
        let start = line.trim_start().to_ascii_lowercase();
        if start.starts_with('[') {
            section = match &start {
                name if name.starts_with("[present]") => Section::Present,
                name if name.starts_with("[textureoverride") && name.contains(']') => Section::Override,
                _ => Section::Other,
            };
        }
        if let Some(found) = DECLARATION.captures(line) {
            let name = found.get(1).map_or("", |name| name.as_str());
            if !declared.iter().any(|known| known.eq_ignore_ascii_case(name)) {
                declared.push(name);
            }
        }
        if let Some(found) = ASSIGNMENT.captures(line) {
            let name = found[2].to_ascii_lowercase();
            match (&section, found.get(1).is_some(), &found[3]) {
                (Section::Present, true, "0") => reset.insert(name),
                (Section::Present, false, "0") => cleared.insert(name),
                (Section::Override, false, "1") => raised.insert(name),
                _ => false,
            };
        }
    }
    declared.retain(|name| {
        let name = name.to_ascii_lowercase();
        raised.contains(&name) && reset.contains(&name) && !cleared.contains(&name)
    });
    declared.into_iter().map(str::to_owned).collect()
}

/// What a script says about activity, remembered while its files stay the same.
#[derive(Debug)]
struct Parsed {
    files: Vec<Fingerprint>,
    flags: Vec<String>,
    namespace: String,
    /// The Mod has a `$mod_enabled` switch, which counts too.
    enabled: bool,
}

type ScriptCache = HashMap<PathBuf, Arc<Parsed>>;

/// One script of a Mod that can be observed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Probe {
    character_name: String,
    mod_name: String,
    namespace: String,
    flags: Vec<String>,
    enabled: bool,
}

impl Probe {
    fn active_mod(&self) -> ActiveMod {
        ActiveMod { character_name: self.character_name.clone(), mod_name: self.mod_name.clone() }
    }
}

/// `DISABLED…` folders, and `desktop.ini`.
fn is_ignored(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("disabled") || name.starts_with("desktop")
}

fn list_scripts(folder: &Path, files: &mut Vec<PathBuf>, prints: &mut HashMap<PathBuf, Fingerprint>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_symlink() || is_ignored(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            list_scripts(&path, files, prints)?;
        } else if ini_files::is_script_file(&path) {
            prints.insert(path.clone(), Fingerprint::from(&entry.metadata()?));
            files.push(path);
        }
    }
    Ok(())
}

fn parse(root: &Path, script: &Script, files: Vec<Fingerprint>) -> Result<Parsed> {
    static NAMESPACE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?im)^\s*namespace\s*=\s*([^\r\n;]+)"));
    static SWITCH: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?im)^\s*global\s+\$mod_enabled\b"));
    let content = ini_files::read_script(script)?;
    let namespace = match NAMESPACE.captures(&content) {
        Some(found) => found[1].trim().to_owned(),
        // A script without one is addressed by its path below the loader.
        None => script.logical.strip_prefix(root).unwrap_or(&script.logical).to_string_lossy().replace('/', "\\"),
    };
    Ok(Parsed { files, flags: activity_flags(&content), namespace, enabled: SWITCH.is_match(&content) })
}

/// Looks through the enabled Mods. Reads only scripts that changed since the last time.
fn collect_probes(root: &Path, characters: &[CharacterEntry], cache: &mut ScriptCache) -> Result<Vec<Probe>> {
    let mut mods = Vec::new();
    for character in characters {
        for entry in fs::read_dir(&character.root).with_context(|| character.root.display().to_string())? {
            let entry = entry?;
            let (kind, name) = (entry.file_type()?, entry.file_name().to_string_lossy().into_owned());
            if kind.is_dir() && !kind.is_symlink() && !name.to_ascii_lowercase().starts_with("disabled") {
                mods.push((character.display_name.clone(), name, entry.path()));
            }
        }
    }
    let known = &*cache;
    let work = mods.iter().map(|(_, _, folder)| {
        move || -> Result<Vec<(PathBuf, Arc<Parsed>)>> {
            let (mut files, mut prints) = (Vec::new(), HashMap::new());
            list_scripts(folder, &mut files, &mut prints)?;
            // A native package is read through its .efvk entries; INI files are the fallback.
            let scripts = ini_files::select_scripts(&files).into_iter().map(|script| {
                let members = std::iter::once(&script.file).chain(&script.parts);
                let files: Vec<Fingerprint> = members.filter_map(|file| prints.get(file).copied()).collect();
                let parsed = match known.get(&script.file) {
                    Some(parsed) if parsed.files == files => parsed.clone(),
                    _ => Arc::new(parse(root, &script, files)?),
                };
                Ok((script.file, parsed))
            });
            scripts.collect()
        }
    });
    let results = task::parallel(work.collect(), 8);
    let (mut probes, mut next) = (Vec::new(), ScriptCache::new());
    for ((character_name, mod_name, _), scripts) in mods.iter().zip(results) {
        for (file, parsed) in scripts? {
            if !parsed.flags.is_empty() && !parsed.namespace.contains(['\r', '\n', '$']) {
                probes.push(Probe {
                    character_name: character_name.clone(),
                    mod_name: mod_name.clone(),
                    namespace: parsed.namespace.clone(),
                    flags: parsed.flags.clone(),
                    enabled: parsed.enabled,
                });
            }
            next.insert(file, parsed);
        }
    }
    *cache = next;
    // Two enabled Mods that declare the same namespace cannot be told apart.
    let mut owners: HashMap<String, HashSet<(String, String)>> = HashMap::new();
    for probe in &probes {
        let owner = (probe.character_name.clone(), probe.mod_name.clone());
        owners.entry(probe.namespace.to_lowercase()).or_default().insert(owner);
    }
    probes.retain(|probe| owners.get(&probe.namespace.to_lowercase()).is_none_or(|owners| owners.len() == 1));
    probes.sort_by(|left, right| collate::compare(&left.namespace, &right.namespace));
    Ok(probes)
}

struct Bridge {
    content: String,
    /// File names and contents, one for each sensor.
    observers: BTreeMap<String, String>,
    mods: Vec<ActiveMod>,
}

fn sha256(text: &str) -> String {
    Sha256::digest(text).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn build_bridge(probes: &[Probe], token: u32) -> Bridge {
    let mut sensors: Vec<Probe> = Vec::new();
    for probe in probes {
        let same = |sensor: &&mut Probe| sensor.namespace.to_lowercase() == probe.namespace.to_lowercase();
        match sensors.iter_mut().find(same) {
            Some(sensor) => {
                let new: Vec<_> = probe.flags.iter().filter(|flag| !sensor.flags.contains(flag)).cloned().collect();
                sensor.flags.extend(new);
            }
            None => sensors.push(probe.clone()),
        }
    }
    // `$tick` was how the game's clock came back before there was shared memory; it stays declared
    // because the variable is still in the saved settings of older installations.
    let mut content = format!(
        "namespace = {NAMESPACE}\n\n[Constants]\nglobal $token = 0\npost $token = {token}\nglobal $tick = -1\npost $tick = -1\n"
    );
    for index in 0..sensors.len() {
        content += &format!("global $m{index} = 0\npost $m{index} = 0\n");
    }
    let mut observers = BTreeMap::new();
    for (index, sensor) in sensors.iter().enumerate() {
        // The observer joins the Mod's own namespace: some loaders cannot read references to
        // another namespace with spaces in it, but local ones always work.
        let name = format!("{}.ini", &sha256(&sensor.namespace.to_lowercase())[..20]);
        let raised: Vec<_> = sensor.flags.iter().map(|flag| format!("${flag} > 0")).collect();
        let text = format!(
            "namespace = {}\n\n[Present]\n$\\{NAMESPACE}\\m{index} = 0\nif ({}){}\n    $\\{NAMESPACE}\\m{index} = 1\nendif\n",
            sensor.namespace,
            raised.join(" || "),
            if sensor.enabled { " && $mod_enabled > 0" } else { "" },
        );
        content += &format!("\n[IncludeActivityProbe{index}]\ninclude = activity_probes\\{name}\n");
        observers.insert(name, text);
    }
    Bridge { content, observers, mods: sensors.iter().map(Probe::active_mod).collect() }
}

/// `d3dx.ini` with or without our include. An earlier version set the loader's save interval to 2;
/// `previous_interval` takes that back unless the user changed it since.
fn patch_config(original: &str, enabled: bool, previous_interval: Option<&str>) -> String {
    static INTERVAL: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?im)^([^\S\n]*settings_auto_save_interval[^\S\n]*=[^\S\n]*)([^\r\n]*)$"));
    let mut text = String::with_capacity(original.len() + INCLUDE.len());
    let mut ours = false;
    for line in original.replace("\r\n", "\n").split_inclusive('\n') {
        if line.starts_with('[') {
            ours = line.to_ascii_lowercase().starts_with("[includeqaqmactivity]");
        }
        if !ours {
            text.push_str(line);
        }
    }
    if let (Some(previous), Some(found)) = (previous_interval, INTERVAL.captures(&text))
        && found[2].trim() == "2"
        && let Some(value) = found.get(2)
    {
        text.replace_range(value.range(), previous);
    }
    if enabled { format!("{}\n\n{INCLUDE}\n", text.trim_end()) } else { text }
}

fn write_if_changed(file: &Path, content: &str) -> Result<()> {
    if fs::read(file).is_ok_and(|current| current == content.as_bytes()) {
        return Ok(());
    }
    fs::write(file, content).with_context(|| file.display().to_string())
}

/// What `qaqm_activity.json` remembers between starts, so unchanged Mods keep their token and the
/// game needs no reload.
#[derive(Default)]
struct Saved {
    signature: String,
    token: Option<u32>,
    enabled: bool,
    memory: bool,
    previous_interval: Option<String>,
}

impl Saved {
    fn read(file: &Path) -> Self {
        let value: Value = fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        let token = value["token"].as_u64().and_then(|token| u32::try_from(token).ok());
        Self {
            signature: value["signature"].as_str().unwrap_or_default().to_owned(),
            token: token.filter(|token| (1..=MAX_TOKEN).contains(token)),
            enabled: value["enabled"].as_bool().unwrap_or(false),
            memory: value["transport"] == TRANSPORT,
            previous_interval: value["previousInterval"].as_str().map(str::to_owned),
        }
    }
}

/// What is being observed for one loader folder.
struct State {
    generation: u64,
    enabled: bool,
    token: u32,
    /// The Mod of each sensor.
    mods: Vec<ActiveMod>,
    channel: ActivityChannel,
    clock: Option<Clock>,
}

#[derive(Clone, Copy)]
struct Clock {
    tick: f32,
    at: i64,
    /// The clock moved while we looked: the game is running.
    advanced: bool,
}

impl State {
    fn snapshot(&mut self, sample: Option<Sample>, now: i64) -> Activity {
        let empty = Activity::empty(if self.mods.is_empty() { ActivityStatus::Unsupported } else { ActivityStatus::Waiting });
        let Some(sample) = sample.filter(|sample| sample.token == self.token && sample.flags.len() == self.mods.len())
        else {
            return empty;
        };
        let clock = match self.clock {
            Some(clock) if clock.tick == sample.tick => clock,
            before => Clock { tick: sample.tick, at: now, advanced: before.is_some() },
        };
        self.clock = Some(clock);
        // The memory outlives the game while a reader has it open; only a moving clock is alive.
        if now - clock.at > LONGEST_SILENCE {
            self.channel.close();
            return empty;
        }
        if !clock.advanced {
            return empty;
        }
        let mut mods: Vec<ActiveMod> = Vec::new();
        for (item, flag) in self.mods.iter().zip(sample.flags) {
            if flag == 1. && !mods.contains(item) {
                mods.push(item.clone());
            }
        }
        Activity { status: ActivityStatus::Live, mods, sampled_at: Some(clock.at) }
    }
}

/// Observes the loaders of any number of games.
#[derive(Default)]
pub struct ActivityTracker {
    /// Rises whenever Mods change.
    generation: AtomicU64,
    states: Mutex<HashMap<PathBuf, State>>,
    /// Held while observers are written.
    scripts: Mutex<HashMap<PathBuf, ScriptCache>>,
}

impl ActivityTracker {
    fn states(&self) -> MutexGuard<'_, HashMap<PathBuf, State>> {
        self.states.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn invalidate(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }

    /// Writes the observers of a loader folder when its Mods changed since the last call.
    /// `characters` is asked only when the loader can report.
    pub fn prepare(
        &self,
        root: &Path,
        characters: impl FnOnce() -> Result<Vec<CharacterEntry>>,
        enabled: bool,
    ) -> Result<()> {
        let mut scripts = self.scripts.lock().unwrap_or_else(PoisonError::into_inner);
        let generation = self.generation.load(Ordering::SeqCst);
        if self.states().get(root).is_some_and(|state| state.generation == generation && state.enabled == enabled) {
            return Ok(());
        }
        let config_file = root.join("d3dx.ini");
        let config = String::from_utf8_lossy(&fs::read(&config_file)?).into_owned();
        let folder = root.join("qaqm");
        let metadata = folder.join("qaqm_activity.json");
        let saved = Saved::read(&metadata);
        let probes = if enabled && supports_activity_channel(root) {
            collect_probes(root, &characters()?, scripts.entry(root.to_path_buf()).or_default())?
        } else {
            Vec::new()
        };
        let signature = sha256(&format!("v3-memory:{}", js::stringify(&probes)));
        let token = saved
            .token
            .filter(|_| saved.signature == signature)
            .unwrap_or_else(|| (rand::random::<u32>() & MAX_TOKEN).max(1));
        let bridge = build_bridge(&probes, token);
        let supported = !probes.is_empty() && bridge.mods.len() <= MAX_SENSORS;
        if supported || saved.enabled || config.to_ascii_lowercase().contains("[includeqaqmactivity]") {
            let previous = (saved.enabled && !saved.memory).then(|| saved.previous_interval.as_deref().unwrap_or("60"));
            let next = patch_config(&config, supported, previous);
            write_bridge(&folder, supported.then_some(&bridge))?;
            let state = serde_json::json!({
                "transport": TRANSPORT, "signature": signature, "token": token, "enabled": supported
            });
            write_if_changed(&metadata, &state.to_string())?;
            if next != config.replace("\r\n", "\n") {
                fs::write(&config_file, next).with_context(|| config_file.display().to_string())?;
            }
        }
        let mut states = self.states();
        let before = states.remove(root).filter(|state| state.token == token && supported);
        let (channel, clock) = before.map(|state| (state.channel, state.clock)).unwrap_or_default();
        let mods = if supported { bridge.mods } else { Vec::new() };
        states.insert(root.to_path_buf(), State { generation, enabled, token, mods, channel, clock });
        Ok(())
    }

    pub fn read(&self, root: &Path) -> Activity {
        self.read_at(root, chrono::Utc::now().timestamp_millis())
    }

    fn read_at(&self, root: &Path, now: i64) -> Activity {
        let mut states = self.states();
        let Some(state) = states.get_mut(root).filter(|state| state.enabled) else { return Activity::default() };
        if state.generation != self.generation.load(Ordering::SeqCst) {
            return Activity::empty(ActivityStatus::Waiting);
        }
        let sample = state.channel.read(state.token, state.mods.len());
        state.snapshot(sample, now)
    }
}

fn write_bridge(folder: &Path, bridge: Option<&Bridge>) -> Result<()> {
    let observers = folder.join("activity_probes");
    fs::create_dir_all(folder)?;
    if let Some(bridge) = bridge {
        fs::create_dir_all(&observers)?;
        for (name, content) in &bridge.observers {
            write_if_changed(&observers.join(name), content)?;
        }
    }
    let content = bridge.map_or("; Activity detection disabled\n", |bridge| &bridge.content);
    write_if_changed(&folder.join("qaqm_activity.ini"), content)?;
    let entries = match fs::read_dir(&observers) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = name.strip_suffix(".ini").is_some_and(|name| {
            name.len() == 20 && name.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        });
        if ours && bridge.is_none_or(|bridge| !bridge.observers.contains_key(&name)) {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOD: &str = "[Constants]\nglobal $object_detected = 0\nglobal $mod_enabled = 0\n[Present]\npost $object_detected = 0\n[TextureOverrideBody]\nhash = 12345678\n$object_detected = 1\n";

    #[test]
    fn a_flag_needs_a_declaration_a_draw_and_a_reset() {
        assert_eq!(activity_flags(MOD), ["object_detected"]);
        assert_eq!(activity_flags(&MOD.replace("object_detected", "Active0")), ["Active0"]);
        for script in [
            MOD.replace("post $object_detected", "$object_detected"),
            MOD.replace("$object_detected = 1", "; $object_detected = 1"),
            MOD.replace("TextureOverrideBody", "KeyToggle"),
            MOD.replace("[TextureOverride", "$object_detected = 0\n[TextureOverride"),
            MOD.replace("object_detected", "active_count"),
            "[Constants]\nglobal $active = 1\nglobal persist $enabled = 1".to_owned(),
        ] {
            assert!(activity_flags(&script).is_empty(), "{script}");
        }
    }

    #[test]
    fn the_configuration_keeps_every_other_line() {
        assert_eq!(
            patch_config("[System]\r\nfoo = 1\r\n", true, None),
            "[System]\nfoo = 1\n\n[IncludeQAQMActivity]\ninclude = qaqm\\qaqm_activity.ini\n"
        );
        let patched = "[System]\nsettings_auto_save_interval = 2\n\n[IncludeQAQMActivity]\ninclude = qaqm\\qaqm_activity.ini\n\n[Other]\nvalue = 5\n";
        assert_eq!(patch_config(patched, false, Some("45")), "[System]\nsettings_auto_save_interval = 45\n\n[Other]\nvalue = 5\n");
        assert_eq!(patch_config(patched, false, None), "[System]\nsettings_auto_save_interval = 2\n\n[Other]\nvalue = 5\n");
        // The user chose another interval since.
        let changed = patched.replace("= 2", "= 30");
        assert_eq!(patch_config(&changed, false, Some("60")), "[System]\nsettings_auto_save_interval = 30\n\n[Other]\nvalue = 5\n");
        assert_eq!(patch_config(&patch_config(patched, true, None), true, None), patch_config(patched, true, None));
    }

    #[test]
    fn a_snapshot_needs_the_token_a_moving_clock_and_fresh_data() {
        let named = |name: &str| ActiveMod { character_name: name.to_owned(), mod_name: "M".to_owned() };
        let mut state = State {
            generation: 0,
            enabled: true,
            token: 123,
            mods: vec![named("A"), named("B")],
            channel: ActivityChannel::default(),
            clock: None,
        };
        let sample = |tick, token, flags: [f32; 2]| Some(Sample { token, tick, flags: flags.to_vec() });
        let mut at = |sample, now| state.snapshot(sample, now);
        assert_eq!(at(sample(1., 123, [1., 0.]), 0).status, ActivityStatus::Waiting);
        assert_eq!(at(sample(2., 123, [1., 0.]), 1000).mods, [named("A")]);
        assert_eq!(at(sample(3., 123, [0., 1.]), 2000).mods, [named("B")]);
        assert_eq!(at(sample(3., 123, [0., 1.]), 9000).status, ActivityStatus::Waiting);
        assert_eq!(at(sample(4., 999, [1., 1.]), 9500).status, ActivityStatus::Waiting);
        let live = Activity { status: ActivityStatus::Live, mods: vec![], sampled_at: Some(11000) };
        assert_eq!(at(sample(4., 123, [0., 0.]), 11000), live);
        assert_eq!(at(None, 11100).status, ActivityStatus::Waiting);
    }

    struct Loader(tempfile::TempDir);

    impl Loader {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let marker: Vec<u8> = "Local\\QAQR.Activity.v1.%u".encode_utf16().flat_map(u16::to_le_bytes).collect();
            fs::write(folder.path().join("d3d11.dll"), marker).unwrap();
            let config = "[Include]\ninclude_recursive = Mods\n[System]\nsettings_auto_save_interval = 60\nkeep_setting = 1\n";
            fs::write(folder.path().join("d3dx.ini"), config).unwrap();
            Self(folder)
        }
        fn root(&self) -> &Path {
            self.0.path()
        }
        fn write(&self, file: &str, content: &str) {
            let file = self.root().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, content).unwrap();
        }
        fn text(&self, file: &str) -> String {
            fs::read_to_string(self.root().join(file)).unwrap()
        }
        fn observers(&self) -> Vec<String> {
            let folder = fs::read_dir(self.root().join("qaqm/activity_probes")).unwrap();
            folder.map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap()).collect()
        }
        fn character(&self, name: &str) -> Vec<CharacterEntry> {
            let root = self.root().join("Mods").join(name);
            vec![CharacterEntry { display_name: name.to_owned(), root, ..Default::default() }]
        }
        fn mods(&self, tracker: &ActivityTracker) -> Vec<String> {
            tracker.states()[self.root()].mods.iter().map(|item| item.mod_name.clone()).collect()
        }
        fn token(&self, tracker: &ActivityTracker) -> u32 {
            tracker.states()[self.root()].token
        }
    }

    #[test]
    fn observers_follow_the_enabled_mods_and_leave_them_untouched() {
        let loader = Loader::new();
        loader.write("Mods/角色/当前/mod.ini", MOD);
        loader.write("Mods/角色/DISABLED_停用/mod.ini", MOD);
        let tracker = ActivityTracker::default();
        let characters = || Ok(loader.character("角色"));
        tracker.prepare(loader.root(), characters, true).unwrap();
        // Nothing changed: the library is not even listed.
        tracker.prepare(loader.root(), || unreachable!(), true).unwrap();
        assert_eq!(loader.mods(&tracker), ["当前"]);
        assert_eq!(loader.text("Mods/角色/当前/mod.ini"), MOD);
        assert_eq!(
            loader.observers(),
            ["namespace = Mods\\角色\\当前\\mod.ini\n\n[Present]\n$\\QAQM\\Activity\\m0 = 0\nif ($object_detected > 0) && $mod_enabled > 0\n    $\\QAQM\\Activity\\m0 = 1\nendif\n"]
        );
        let bridge = loader.text("qaqm/qaqm_activity.ini");
        let token = loader.token(&tracker);
        tracker.invalidate();
        assert_eq!(tracker.read(loader.root()).status, ActivityStatus::Waiting);
        tracker.prepare(loader.root(), characters, true).unwrap();
        assert_eq!(loader.token(&tracker), token);
        // Another start of the manager, too, asks for no reload of the game.
        let restarted = ActivityTracker::default();
        restarted.prepare(loader.root(), characters, true).unwrap();
        assert_eq!(loader.token(&restarted), token);
        assert_eq!(loader.text("qaqm/qaqm_activity.ini"), bridge);
        assert_eq!(loader.text("d3dx.ini").matches("[IncludeQAQMActivity]").count(), 1);
        tracker.prepare(loader.root(), || unreachable!(), false).unwrap();
        assert!(!loader.text("d3dx.ini").contains("QAQMActivity"));
        assert!(loader.text("d3dx.ini").contains("interval = 60\nkeep_setting = 1"));
        assert_eq!(tracker.read(loader.root()), Activity::default());
    }

    #[test]
    fn a_native_package_is_observed_through_its_entries() {
        let loader = Loader::new();
        loader.write("Mods/C/Native/ef-vulkan.mod", "version = 1\nentry = Core/mod.ini\npart = Core/present.efpart\n");
        loader.write("Mods/C/Native/Core/mod.efvk", "namespace = Native\\Pack\n[Constants]\nglobal $object_detected = 0\n[TextureOverrideBody]\n$object_detected = 1\n");
        loader.write("Mods/C/Native/Core/present.efpart", "[Present]\npost $object_detected = 0\n");
        loader.write("Mods/C/Native/Core/mod.ini", &MOD.replace("[Constants]", "namespace = Legacy\\Pack\n[Constants]"));
        let tracker = ActivityTracker::default();
        tracker.prepare(loader.root(), || Ok(loader.character("C")), true).unwrap();
        let observers = loader.observers();
        assert_eq!(observers.len(), 1);
        assert!(observers[0].starts_with("namespace = Native\\Pack\n") && observers[0].contains("if ($object_detected > 0)\n"));
    }

    #[test]
    fn an_old_bridge_is_replaced_and_leaves_with_the_loader_that_reports() {
        let loader = Loader::new();
        loader.write("Mods/C/Mod/mod.ini", MOD);
        loader.write("qaqm/qaqm_activity.json", r#"{"enabled":true,"previousInterval":"45"}"#);
        loader.write("qaqm/activity_probes/00000000000000000000.ini", "obsolete");
        loader.write("d3dx.ini", "[System]\nsettings_auto_save_interval = 2\n[IncludeQAQMActivity]\ninclude = qaqm\\qaqm_activity.ini\n");
        let tracker = ActivityTracker::default();
        tracker.prepare(loader.root(), || Ok(loader.character("C")), true).unwrap();
        assert!(loader.text("d3dx.ini").contains("interval = 45"));
        assert_eq!(loader.observers().len(), 1);
        loader.write("d3d11.dll", "stock runtime");
        tracker.invalidate();
        tracker.prepare(loader.root(), || unreachable!(), true).unwrap();
        assert_eq!(tracker.read(loader.root()).status, ActivityStatus::Unsupported);
        assert_eq!(loader.text("d3dx.ini").trim_end(), "[System]\nsettings_auto_save_interval = 45");
        assert_eq!(loader.text("qaqm/qaqm_activity.ini"), "; Activity detection disabled\n");
        assert!(loader.observers().is_empty());
    }

    #[test]
    fn mods_with_the_same_namespace_are_left_out() {
        let loader = Loader::new();
        let shared = format!("namespace = Shared\\Name\n{MOD}");
        loader.write("Mods/C/One/mod.ini", &shared);
        loader.write("Mods/C/Two/mod.ini", &shared.to_uppercase().replace("OBJECT_DETECTED", "object_detected"));
        loader.write("Mods/C/Three/a.ini", &shared.replace("Shared", "Own"));
        loader.write("Mods/C/Three/b.ini", &shared.replace("Shared", "own").replace("object_detected", "active"));
        let tracker = ActivityTracker::default();
        tracker.prepare(loader.root(), || Ok(loader.character("C")), true).unwrap();
        assert_eq!(loader.mods(&tracker), ["Three"]);
        assert!(loader.observers()[0].contains("if ($active > 0 || $object_detected > 0) && $mod_enabled > 0"));
    }
}
