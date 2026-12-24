//! Which scripts of a Mod its loader reads.
//!
//! The scan already knows the files of each Mod. Scripts are chosen from that list; a path in a
//! manifest is never followed to another folder.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    sync::{Arc, LazyLock},
};

use regex::Regex;

use super::{
    references::{Script, parse},
    scan::ListedFile,
};
use crate::{install::mi_forks::RuntimeBackend, prelude::*};

pub const MANIFEST: &str = "ef-vulkan.mod";

/// The features EFMR's script compiler knows. Any other rejects the whole package, so that the
/// scripts for other loaders stay together.
const FEATURES: [&str; 36] = [
    "base-textures",
    "glow",
    "cutout",
    "translucent-draws",
    "rain",
    "material-state",
    "active-material",
    "discard",
    "skeleton",
    "spatial-identity",
    "identity-config",
    "identity-only",
    "identity-components",
    "wide-identity",
    "identity-query",
    "identity-confirmed",
    "weighted-bones",
    "quantized-shape-keys",
    "pose-status",
    "pose-dependencies",
    "pose-pass",
    "bind-correction",
    "shape-keys",
    "sparse-shape-keys",
    "proportions",
    "proportion-controls",
    "menu",
    "menu-actions",
    "menu-input",
    "menu-state",
    "menu-palette",
    "menu-visuals",
    "screen-opener",
    "entry-parts",
    "camera-fade",
    "follow-scale",
];

fn extension(file: &Path) -> String {
    file.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

pub fn is_manifest(file: &Path) -> bool {
    file.file_name().is_some_and(|name| name.eq_ignore_ascii_case(MANIFEST))
}

fn is_config(file: &Path) -> bool {
    ["ini", "vkini", "efvk", "efpart"].contains(&extension(file).as_str()) || is_manifest(file)
}

/// The `.ini` a script stands for.
fn logical(key: &str) -> String {
    match key.strip_suffix(".vkini").or_else(|| key.strip_suffix(".efvk")) {
        Some(stem) => format!("{stem}.ini"),
        None => key.to_owned(),
    }
}

/// A script and what is appended to it.
struct Entry {
    file: PathBuf,
    parts: Vec<PathBuf>,
}

/// The entries of a manifest, or nothing when EFMR would refuse it.
fn native_entries(manifest: &Path, text: &str, files: &HashMap<String, &ListedFile>) -> Option<Vec<Entry>> {
    static FIELD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([A-Za-z0-9_]+)\s*=\s*(.+)$").unwrap());
    static SECTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:present$|commandlist|customshader)").unwrap());
    let folder = manifest.parent()?;
    let (mut version, mut requires) = (false, HashSet::new());
    let (mut entries, mut seen, mut shared) = (Vec::<Entry>::new(), HashSet::new(), HashSet::new());
    for line in text.lines() {
        let line = line.split(';').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let fields = FIELD.captures(line)?;
        let (field, value) = (fields[1].to_lowercase(), fields[2].trim());
        if field == "version" && !version && value == "1" {
            version = true;
            continue;
        }
        if field == "requires" && requires.is_empty() {
            for feature in value.split(',') {
                let feature = feature.trim().to_lowercase();
                if !FEATURES.contains(&feature.as_str()) || !requires.insert(feature) {
                    return None;
                }
            }
            continue;
        }
        let is_read = field == "proportion_read";
        let mut arguments = if is_read { value.split(',').map(str::trim).collect() } else { vec![value] }.into_iter();
        let name = arguments.next().filter(|name| !name.is_empty() && !name.starts_with(['\\', '/']) && !name.contains(':'))?;
        let target = paths::comparable(folder.join(name));
        let member = if field == "entry" { format!("{}.efvk", target.strip_suffix(".ini")?) } else { target.clone() };
        // A package closer to the file owns it.
        let member = files.get(&member).filter(|file| file.owner.as_deref() == Some(manifest))?;
        if is_read {
            let (section, variable) = (arguments.next().unwrap_or_default(), arguments.next().unwrap_or_default());
            let is_script = target.ends_with(".ini") || target.ends_with(".vkini");
            if !is_script || variable.is_empty() || !SECTION.is_match(section) {
                return None;
            }
            shared.insert(logical(&target));
            continue;
        }
        if !seen.insert(target.clone()) {
            return None;
        }
        match (field.as_str(), entries.last_mut()) {
            ("entry", _) => entries.push(Entry { file: member.path.clone(), parts: Vec::new() }),
            ("part", Some(entry)) if target.ends_with(".efpart") => entry.parts.push(member.path.clone()),
            _ => return None,
        }
    }
    let has = |feature: &str| requires.contains(feature);
    let complete = version && has("base-textures") && !entries.is_empty() && (shared.is_empty() || has("proportion-controls"));
    let consistent = entries.iter().all(|entry| {
        !shared.contains(&logical(&paths::comparable(&entry.file))) && (entry.parts.is_empty() || has("entry-parts"))
    });
    (complete && consistent).then_some(entries)
}

/// The text of a script, nothing when its encoding is not known.
fn read(file: &Path) -> Option<String> {
    let bytes = fs::read(file).ok()?;
    let text = if bytes.starts_with(&[0xff, 0xfe]) {
        encoding_rs::UTF_16LE.decode_with_bom_removal(&bytes).0.into_owned()
    } else {
        String::from_utf8(bytes).ok()?
    };
    if text.contains(['\u{fffd}', '\0']) {
        return None;
    }
    // Files that were appended to each other have a mark at the start of a line.
    Some(if text.contains('\u{feff}') { text.replace("\n\u{feff}", "\n").trim_start_matches('\u{feff}').to_owned() } else { text })
}

fn is_blank(text: &str) -> bool {
    text.lines().all(|line| line.split(';').next().unwrap_or_default().trim().is_empty())
}

/// Puts an entry together. Its parts continue the preceding section, with its namespace and folder.
fn assemble(entry: &Entry) -> Option<String> {
    static NAMESPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?im)^\s*namespace\s*=").unwrap());
    static SECTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*\[.+\]").unwrap());
    let mut text = read(&entry.file).filter(|text| !is_blank(text))?;
    for part in &entry.parts {
        let part = read(part).filter(|text| !is_blank(text) && !NAMESPACE.is_match(text))?;
        text.push('\n');
        text.push_str(&part);
    }
    SECTION.is_match(&text).then_some(text)
}

/// The scripts of a Mod.
#[derive(Default)]
pub struct Scripts {
    pub scripts: Vec<Arc<Script>>,
    /// It has scripts at all, read or not.
    pub has_config: bool,
    /// Something could not be read or told, so nothing in this Mod is proven.
    pub uncertain: bool,
}

/// Reads a script that stands by itself. The scan passes one that remembers files.
pub type ReadScript<'a> = dyn Fn(&Path, bool) -> Option<Arc<Script>> + Sync + 'a;

pub fn parse_file(file: &Path, native: bool) -> Option<Script> {
    read(file).map(|text| parse(&text, file, native))
}

/// Chooses and reads the scripts `loader` loads. `backend` tells which runtime EFMI has; it is
/// asked only when a Mod brings a script for each.
pub fn scripts_for(
    loader: &str,
    listed: &[ListedFile],
    backend: &(dyn Fn() -> Option<RuntimeBackend> + Sync),
    read_script: &ReadScript,
) -> Scripts {
    enum Chosen {
        File(PathBuf),
        Text(PathBuf, String),
    }
    let native = loader == "efmr";
    let mut result = Scripts::default();
    let mut files = HashMap::new();
    let mut chosen = BTreeMap::new();
    for item in listed.iter().filter(|item| is_config(&item.path)) {
        result.has_config = true;
        if item.disabled {
            continue;
        }
        let key = paths::comparable(&item.path);
        if key.ends_with(".ini") {
            chosen.insert(key.clone(), Chosen::File(item.path.clone()));
        }
        files.insert(key, item);
    }
    let variants: Vec<(String, PathBuf)> =
        files.iter().filter(|(key, _)| key.ends_with(".vkini")).map(|(key, item)| (logical(key), item.path.clone())).collect();
    for (key, path) in variants {
        let runtime = if loader == "efmi" { backend() } else { None };
        if native || runtime == Some(RuntimeBackend::Vulkan) {
            files.remove(&key);
            chosen.insert(key, Chosen::File(path));
        } else if loader == "efmi" && runtime != Some(RuntimeBackend::Dx11) {
            // The runtime decides which of the two wins. Without knowing it neither proves anything.
            chosen.remove(&key);
            result.uncertain = true;
        }
    }
    if native {
        let mut assembled = Vec::new();
        for manifest in files.values().map(|item| &item.path).filter(|path| is_manifest(path)) {
            let Some(text) = read(manifest) else {
                result.uncertain = true;
                continue;
            };
            let Some(entries) = native_entries(manifest, &text, &files) else { continue };
            match entries.into_iter().map(|entry| Some((assemble(&entry)?, entry.file))).collect::<Option<Vec<_>>>() {
                Some(package) => assembled.extend(package),
                None => result.uncertain = true,
            }
        }
        for (text, file) in assembled {
            chosen.insert(logical(&paths::comparable(&file)), Chosen::Text(file, text));
        }
    }
    for item in chosen.into_values() {
        let script = match item {
            Chosen::File(file) => read_script(&file, native),
            Chosen::Text(file, text) => Some(Arc::new(parse(&text, &file, native))),
        };
        match script {
            Some(script) if script.disabled => {}
            Some(script) => result.scripts.push(script),
            None => result.uncertain = true,
        }
    }
    result
}
