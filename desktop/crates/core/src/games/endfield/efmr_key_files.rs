//! Which scripts EFMR would load from its folder, and their sections.
//!
//! An approximation of `native/efmr/src/script/compiler/{recursive,entries,loader}.cpp` for a game that
//! is not running. Only the runtime can tell whether a whole package compiles, with its commands and
//! expressions.

use std::{
    collections::{HashMap, HashSet},
    fs,
    sync::LazyLock,
};

use regex::{Regex, RegexBuilder};

use crate::prelude::*;

/// A section in lower case, as the runtime reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Section {
    pub name: String,
    /// The lines with a value, of the sections [`Section::is_read`] names.
    pub lines: Vec<(String, String)>,
    /// The part that declares it, when that is not the script itself.
    pub file: Option<String>,
}

impl Section {
    /// Most of a script draws its Mod, and only its keys, menus and includes matter here.
    fn is_read(name: &str) -> bool {
        name.starts_with("key") || name.starts_with("nativemenu") || name.starts_with("include") || name == "hunting"
    }

    pub fn values(&self, name: &str) -> impl Iterator<Item = &str> {
        self.lines.iter().filter(move |line| line.0 == name).map(|line| line.1.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Script {
    pub sections: Vec<Section>,
    pub namespace: Option<String>,
    /// Its condition can never hold.
    pub disabled: bool,
}

impl Script {
    /// The lines of every include section, in order.
    fn includes(&self) -> impl Iterator<Item = (&str, &str)> {
        let sections = self.sections.iter().filter(|section| section.name.starts_with("include"));
        sections.flat_map(|section| section.lines.iter().map(|(name, value)| (name.as_str(), value.as_str())))
    }
}

fn without_comment(line: &str) -> &str {
    line.split(';').next().unwrap_or_default().trim()
}

fn has_text(text: &str) -> bool {
    text.lines().any(|line| !without_comment(line).is_empty())
}

/// Reads a script. A part continues the last section of its script; `parts` are their names and texts.
pub(super) fn read_script(text: &str, parts: &[(String, String)]) -> Script {
    static NEVER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:0+(?:\.0+)?|false|dx12|sli|stereo_active|stereo_available)$").expect("a valid pattern")
    });
    let mut script = Script::default();
    let mut is_read = true;
    let chunks = std::iter::once((None, text)).chain(parts.iter().map(|(file, text)| (Some(file), text.as_str())));
    for (file, text) in chunks {
        for line in text.lines() {
            if !is_read && !line.as_bytes().trim_ascii_start().starts_with(b"[") {
                continue;
            }
            let line = without_comment(line).to_lowercase();
            let header = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')).filter(|name| !name.is_empty());
            if let Some(name) = header {
                let name = name.trim().to_owned();
                is_read = Section::is_read(&name);
                script.sections.push(Section { name, lines: Vec::new(), file: file.cloned() });
                continue;
            }
            let Some((key, value)) = line.split_once('=').filter(|(key, _)| is_read && !key.is_empty()) else { continue };
            let (key, value) = (key.trim(), value.trim());
            if let Some(section) = script.sections.last_mut() {
                section.lines.push((key.to_owned(), value.to_owned()));
            } else if key == "namespace" {
                script.namespace = Some(value.to_owned());
            } else if key == "condition" && NEVER.is_match(value) {
                script.disabled = true;
                return script;
            }
        }
    }
    script
}

fn read(file: &Path) -> String {
    let bytes = fs::read(file).unwrap_or_default();
    let text = String::from_utf8(bytes).unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned());
    // A joined file can have a mark at the start of any of its parts.
    if text.contains('\u{feff}') {
        text.split('\n').map(|line| line.strip_prefix('\u{feff}').unwrap_or(line)).collect::<Vec<_>>().join("\n")
    } else {
        text
    }
}

/// What a package can ask of the runtime. One that asks for more is not loaded as a package.
const CAPABILITIES: &[&str] = &[
    "base-textures", "glow", "cutout", "translucent-draws", "rain", "material-state", "active-material", "discard",
    "skeleton", "spatial-identity", "identity-config", "identity-only", "identity-components", "wide-identity",
    "identity-query", "identity-confirmed", "weighted-bones", "quantized-shape-keys", "pose-status",
    "pose-dependencies", "pose-pass", "bind-correction", "shape-keys", "sparse-shape-keys", "proportions",
    "proportion-controls", "menu", "menu-actions", "menu-input", "menu-state", "menu-palette", "menu-visuals",
    "screen-opener", "entry-parts", "camera-fade", "follow-scale",
];

fn id(file: &Path) -> String {
    file.to_string_lossy().to_lowercase()
}

fn sibling(key: &str, extension: &str) -> String {
    Path::new(key).with_extension(extension).to_string_lossy().into_owned()
}

fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root).unwrap_or(file).to_string_lossy().into_owned()
}

fn is_rooted(name: &str) -> bool {
    name.starts_with(['\\', '/']) || name.contains(':')
}

/// Whether `key` lies below `folder`. Both are ids.
fn is_below(key: &str, folder: &str) -> bool {
    key.strip_prefix(folder).is_some_and(|rest| rest.starts_with('\\'))
}

/// A path below `folder` as a file names it.
fn child(folder: &Path, name: &str) -> Option<PathBuf> {
    if name.is_empty() || is_rooted(name) {
        return None;
    }
    let file = paths::resolve(folder.join(name));
    is_below(&id(&file), &id(folder)).then_some(file)
}

/// `exclude_recursive`, matched against a file name as PCRE2 converts a glob.
fn glob(pattern: &str) -> Option<Regex> {
    let mut expression = String::from("^");
    let mut characters = pattern.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '*' => expression.push_str(".*"),
            '?' => expression.push('.'),
            '\\' => expression.push_str(&regex::escape(&characters.next()?.to_string())),
            '[' => {
                expression.push('[');
                if let Some('!' | '^') = characters.peek() {
                    characters.next();
                    expression.push('^');
                }
                let mut first = true;
                loop {
                    match characters.next()? {
                        ']' if !first => break,
                        '-' => expression.push('-'),
                        character => expression.push_str(&regex::escape(&character.to_string())),
                    }
                    first = false;
                }
                expression.push(']');
            }
            character => expression.push_str(&regex::escape(&character.to_string())),
        }
    }
    expression.push('$');
    RegexBuilder::new(&expression).case_insensitive(true).build().ok()
}

/// Values by key, in the order the keys came first.
struct Ordered<V> {
    places: HashMap<String, usize>,
    entries: Vec<Option<(String, V)>>,
}

impl<V> Ordered<V> {
    fn new() -> Self {
        Self { places: HashMap::new(), entries: Vec::new() }
    }
    fn get(&self, key: &str) -> Option<&V> {
        self.entries.get(*self.places.get(key)?)?.as_ref().map(|entry| &entry.1)
    }
    fn insert(&mut self, key: String, value: V) {
        if let Some(place) = self.places.get(&key) {
            self.entries[*place] = Some((key, value));
        } else {
            self.places.insert(key.clone(), self.entries.len());
            self.entries.push(Some((key, value)));
        }
    }
    fn remove(&mut self, key: &str) {
        if let Some(place) = self.places.remove(key) {
            self.entries[place] = None;
        }
    }
}

#[derive(Clone)]
struct Found {
    file: PathBuf,
    /// The manifest of the package it is in.
    owner: Option<PathBuf>,
    /// Filled for a script a package put together.
    script: Option<Script>,
}

/// The scripts of a package that replace those of its folder, by their logical `.ini` name. Nothing
/// when any of it is wrong: a package is never loaded in part.
fn package_scripts(root: &Path, manifest: &Path, files: &Ordered<Found>) -> Option<Vec<(String, Found)>> {
    static LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\w+)\s*=\s*(.+)$").expect("a valid pattern"));
    struct Entry {
        logical: String,
        file: PathBuf,
        parts: Vec<PathBuf>,
    }
    let folder = manifest.parent()?;
    let mut entries: Vec<Entry> = Vec::new();
    let mut seen = HashSet::new();
    let mut required: HashSet<String> = HashSet::new();
    let mut shared = HashSet::new();
    let mut version = false;
    let text = read(manifest);
    for line in text.lines().map(without_comment).filter(|line| !line.is_empty()) {
        let parsed = LINE.captures(line)?;
        let (field, value) = (parsed[1].to_lowercase(), parsed[2].trim());
        if field == "version" && !version && value == "1" {
            version = true;
            continue;
        }
        if field == "requires" && !required.contains("base-textures") {
            for feature in value.to_lowercase().split(',').map(str::trim) {
                if !CAPABILITIES.contains(&feature) || !required.insert(feature.to_owned()) {
                    return None;
                }
            }
            continue;
        }
        let arguments: Vec<&str> =
            if field == "proportion_read" { value.split(',').map(str::trim).collect() } else { vec![value] };
        let key = id(&child(folder, arguments[0])?);
        let source = files.get(&if field == "entry" { sibling(&key, "efvk") } else { key.clone() })?;
        if source.owner.as_deref() != Some(manifest) {
            return None;
        }
        if field == "proportion_read" {
            let section = arguments.get(1).map(|name| name.to_lowercase()).unwrap_or_default();
            let runs = section == "present" || section.starts_with("commandlist") || section.starts_with("customshader");
            if !key.ends_with(".ini") && !key.ends_with(".vkini") || arguments.len() < 3 || !runs {
                return None;
            }
            shared.insert(sibling(&key, "ini"));
            continue;
        }
        if !seen.insert(key.clone()) {
            return None;
        }
        match (field.as_str(), entries.last_mut()) {
            ("entry", _) if key.ends_with(".ini") => {
                entries.push(Entry { logical: key, file: source.file.clone(), parts: Vec::new() });
            }
            ("part", Some(entry)) if key.ends_with(".efpart") => entry.parts.push(source.file.clone()),
            _ => return None,
        }
    }
    if !version || !required.contains("base-textures") || !shared.is_empty() && !required.contains("proportion-controls") {
        return None;
    }
    let names_itself = |text: &str| {
        text.lines().any(|line| {
            let line = line.trim_start().to_lowercase();
            line.strip_prefix("namespace").is_some_and(|rest| rest.trim_start().starts_with('='))
        })
    };
    let mut scripts = Vec::new();
    for entry in entries {
        if shared.contains(&entry.logical) || !entry.parts.is_empty() && !required.contains("entry-parts") {
            return None;
        }
        let parts: Vec<_> = entry.parts.iter().map(|file| (relative(root, file), read(file))).collect();
        let text = read(&entry.file);
        if !has_text(&text) || parts.iter().any(|(_, text)| !has_text(text) || names_itself(text)) {
            return None;
        }
        let script = read_script(&text, &parts);
        if !script.disabled {
            if script.sections.is_empty() {
                return None;
            }
            for section in script.sections.iter().filter(|section| section.name.starts_with("nativemenu")) {
                let needs_input = section.values("active_shortcut").next().is_some();
                if !required.contains("menu") || needs_input && !required.contains("menu-input") {
                    return None;
                }
            }
        }
        scripts.push((entry.logical, Found { file: entry.file, owner: None, script: Some(script) }));
    }
    Some(scripts)
}

/// A script the runtime loads.
pub(super) struct KeyFile {
    /// Its path below the runtime's folder, spelled as on disk.
    pub file: String,
    pub script: Script,
    /// It comes from a package and can have native menus.
    pub native: bool,
}

struct Loader {
    root: PathBuf,
    excluded: Vec<Regex>,
    scripts: Ordered<Found>,
    /// The folders searched so far.
    visited: Vec<String>,
    loaded: HashSet<String>,
    /// Scripts read ahead of their turn.
    ahead: HashMap<PathBuf, Script>,
    output: Vec<KeyFile>,
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, usize::from).min(8)
}

impl Loader {
    fn skips(&self, name: &str) -> bool {
        let lower = name.to_lowercase();
        lower.starts_with("disabled") || lower.starts_with('.') || self.excluded.iter().any(|pattern| pattern.is_match(name))
    }

    fn walk(&self, folder: &Path, owner: Option<&Path>, native: bool, files: &mut Ordered<Found>, manifests: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(folder) else { return };
        let (mut names, mut folders) = (Vec::new(), Vec::new());
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            match entry.file_type() {
                Ok(kind) if kind.is_file() => names.push(name),
                Ok(kind) if kind.is_dir() => folders.push(name),
                _ => {}
            }
        }
        let manifest = names
            .iter()
            .find(|name| native && name.eq_ignore_ascii_case("ef-vulkan.mod") && !self.skips(name))
            .map(|name| folder.join(name));
        manifests.extend(manifest.clone());
        let owner = manifest.as_deref().or(owner);
        for name in &names {
            let extension = Path::new(name).extension().map(|extension| extension.to_string_lossy().to_lowercase());
            let wanted = match extension.as_deref() {
                Some("ini" | "vkini") => true,
                Some("efpart") => native,
                Some("efvk") => native && !self.skips(&sibling(name, "ini")),
                _ => false,
            };
            if wanted && !self.skips(name) {
                let file = folder.join(name);
                files.insert(id(&file), Found { file, owner: owner.map(Path::to_path_buf), script: None });
            }
        }
        for name in folders.iter().filter(|name| !self.skips(name)) {
            self.walk(&folder.join(name), owner, native, files, manifests);
        }
    }

    /// Adds the scripts below a folder that no earlier search covered.
    fn scan(&mut self, folder: Option<PathBuf>, native: bool) {
        let Some(folder) = folder else { return };
        let key = id(&folder);
        if self.visited.iter().any(|known| key == *known || is_below(&key, known)) {
            return;
        }
        self.visited.push(key);
        let (mut files, mut manifests) = (Ordered::new(), Vec::new());
        self.walk(&folder, None, native, &mut files, &mut manifests);
        let overrides: Vec<String> = files.places.keys().filter(|key| key.ends_with(".vkini")).cloned().collect();
        for key in overrides {
            files.remove(&sibling(&key, "ini"));
        }
        // A package only takes files that are its own, so none depends on what another one replaces.
        let packages = manifests.iter().map(|manifest| || package_scripts(&self.root, manifest, &files));
        for scripts in task::parallel(packages.collect(), threads()).into_iter().flatten() {
            for (logical, script) in scripts {
                // One whose condition never holds still stands for the file of its name.
                files.remove(&sibling(&logical, "vkini"));
                files.insert(logical, script);
            }
        }
        for (key, script) in files.entries.into_iter().flatten() {
            if (key.ends_with(".ini") || key.ends_with(".vkini")) && self.scripts.get(&key).is_none() {
                self.scripts.insert(key, script);
            }
        }
    }

    /// The path when it exists and, links resolved, still lies in the runtime's folder.
    fn existing(&self, file: Option<PathBuf>) -> Option<PathBuf> {
        let file = file?;
        let actual = id(&fs::canonicalize(&file).ok()?);
        is_below(actual.strip_prefix(r"\\?\").unwrap_or(&actual), &id(&self.root)).then_some(file)
    }

    fn read_ahead(&mut self) {
        let files = self.scripts.entries.iter().flatten().map(|(_, found)| found).filter(|found| found.script.is_none());
        let reads = files.map(|found| || (found.file.clone(), read_script(&read(&found.file), &[])));
        self.ahead = task::parallel(reads.collect(), threads()).into_iter().collect();
    }

    /// Loads a script after what it includes. An include can name a file that a search would skip.
    fn visit(&mut self, found: Found, depth: i32) {
        if depth > 48 || !self.loaded.insert(id(&found.file)) {
            return;
        }
        let native = found.script.is_some();
        let script = found.script.or_else(|| self.ahead.remove(&found.file));
        let script = script.unwrap_or_else(|| read_script(&read(&found.file), &[]));
        if script.disabled {
            return;
        }
        let folder = found.file.parent().unwrap_or(&self.root).to_path_buf();
        let includes: Vec<(String, String)> =
            script.includes().map(|(name, value)| (name.to_owned(), value.to_owned())).collect();
        for (name, value) in includes {
            if value.is_empty() || is_rooted(&value) {
                continue;
            }
            let target = paths::resolve(folder.join(&value));
            let key = id(&target);
            if !is_below(&key, &id(&self.root)) {
                continue;
            }
            if name == "include_recursive" && depth >= 0 {
                self.scan(self.existing(Some(target.clone())), true);
            }
            if name != "include" || !key.ends_with(".ini") && !key.ends_with(".vkini") {
                continue;
            }
            // The package's script stands for the file of that name.
            let selected = self.scripts.get(&sibling(&key, "ini")).filter(|found| found.script.is_some()).cloned();
            let next = selected.or_else(|| {
                let file = self.existing(Some(target.with_extension("vkini"))).or_else(|| self.existing(Some(target)))?;
                Some(Found { file, owner: None, script: None })
            });
            if let Some(next) = next {
                self.visit(next, depth + 1);
            }
        }
        if depth >= 0 {
            self.output.push(KeyFile { file: relative(&self.root, &found.file), script, native });
        }
    }
}

/// The scripts below EFMR's folder in the order it loads them.
pub(super) fn key_files(root: &Path) -> Vec<KeyFile> {
    let root = paths::resolve(root);
    let configuration = root.join("d3dx.ini");
    let main = read_script(&read(&configuration), &[]);
    let excluded = main
        .sections
        .iter()
        .filter(|section| section.name == "include")
        .flat_map(|section| section.values("exclude_recursive"))
        .filter(|pattern| !pattern.is_empty())
        .filter_map(glob)
        .collect();
    let mut folders: Vec<String> =
        main.includes().filter(|include| include.0 == "include_recursive").map(|include| include.1.to_owned()).collect();
    if folders.is_empty() {
        folders.push("Mods".into());
    }
    let mut loader = Loader {
        root,
        excluded,
        scripts: Ordered::new(),
        visited: Vec::new(),
        loaded: HashSet::new(),
        ahead: HashMap::new(),
        output: Vec::new(),
    };
    for name in folders {
        let folder = loader.existing(child(&loader.root, &name));
        loader.scan(folder, true);
    }
    let library = loader.existing(Some(loader.root.join(r"Core\EFMI")));
    loader.scan(library, false);
    loader.read_ahead();
    loader.visit(Found { file: configuration, owner: None, script: Some(main) }, -1);
    // Loading a script can add more behind it.
    let mut index = 0;
    while index < loader.scripts.entries.len() {
        if let Some((_, script)) = loader.scripts.entries[index].clone() {
            loader.visit(script, 0);
        }
        index += 1;
    }
    loader.output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusions_are_matched_like_the_runtime_matches_them() {
        let matches = |pattern: &str, name: &str| glob(pattern).is_some_and(|glob| glob.is_match(name));
        assert!(matches("archive[12].ini", "ARCHIVE1.ini") && !matches("archive[12].ini", "archive3.ini"));
        assert!(matches("pinned.*", "pinned.vkini") && !matches("pinned.*", "unpinned.ini"));
        assert!(matches("a?.ini", "ab.ini") && matches("[!a]*.ini", "b(1).ini") && !matches("[!a]*.ini", "a.ini"));
        assert!(glob("broken[.ini").is_none());
    }
}
