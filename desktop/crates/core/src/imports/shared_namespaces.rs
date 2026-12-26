//! Scripts several Mods of one folder share.
//!
//! A collection split into Mods can leave a controller behind: an INI in the parent folder whose
//! variables and commands the Mods refer to by namespace. It is found here and installed once.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs,
    rc::Rc,
    sync::LazyLock,
};

use regex::Regex;

use crate::{mods::ini_files, prelude::*};

const MANIFEST: &str = "ef-vulkan.mod";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SharedFiles {
    /// Relative to the collection.
    pub files: Vec<PathBuf>,
    /// The Mods that use them, as indices.
    pub users: Vec<usize>,
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    extensions.iter().any(|item| item.eq_ignore_ascii_case(&extension))
}

/// Whether a file of this name makes its folder a Mod.
pub fn is_script_entry(name: &str) -> bool {
    has_extension(Path::new(name), &["ini", "vkini"]) || name.eq_ignore_ascii_case(MANIFEST)
}

/// The form paths are looked up and compared in.
type Key = String;

fn key(path: &Path) -> Key {
    paths::comparable(path)
}

fn is_inside(path: &Key, folder: &Key) -> bool {
    path.strip_prefix(folder.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

/// The same file with another extension.
fn sibling(path: &Path, extension: &str) -> Key {
    key(&path.with_extension(extension))
}

/// Lines without comments and blanks.
fn code_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| line.split(';').next().unwrap_or_default().trim())
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `name = value` of a line.
fn assignment(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split_once('=')?;
    let (name, value) = (name.trim_end(), value.trim());
    let word = !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    (word && !value.is_empty()).then_some((name, value))
}

fn declared_namespace(lines: &[String]) -> Option<String> {
    let head = lines.iter().take_while(|line| !line.starts_with('['));
    head.filter_map(|line| assignment(line))
        .find(|(name, _)| name.eq_ignore_ascii_case("namespace"))
        .map(|(_, value)| value.to_lowercase())
}

/// The namespaces whose variables, commands and resources a script uses.
fn references(lines: &[String]) -> BTreeSet<String> {
    static USE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)(?:^|[^0-9A-Za-z_\\])(?:\$|CommandList|CustomShader|Resource|Preset|TextureOverride|ShaderOverride|ShaderRegex)\\([^\s=!<>&|+*/%(),;\[\]]+)",
        )
        .unwrap()
    });
    // A path of a file can look like a reference.
    let is_path = |line: &str| {
        assignment(line).is_some_and(|(name, _)| {
            ["filename", "include", "include_recursive", "namespace"].iter().any(|item| item.eq_ignore_ascii_case(name))
        })
    };
    let mut found = BTreeSet::new();
    for line in lines.iter().filter(|line| !is_path(line)) {
        for part in USE.captures_iter(line).filter_map(|found| found.get(1)) {
            if let Some((namespace, name)) = part.as_str().rsplit_once('\\')
                && !namespace.is_empty()
                && !name.is_empty()
            {
                found.insert(namespace.to_lowercase());
            }
        }
    }
    found
}

/// A path written in a script. Neither an absolute path nor a drive is followed.
fn relative_file(folder: &Path, value: &str) -> Option<PathBuf> {
    let value = value.trim();
    let name = value.strip_prefix('"').and_then(|value| value.strip_suffix('"')).unwrap_or(value);
    let usable = !name.is_empty() && !name.starts_with(['\\', '/']) && !name.contains(':');
    usable.then(|| paths::resolve(folder.join(name)))
}

/// File contents, read once.
#[derive(Default)]
struct Texts(HashMap<PathBuf, Rc<str>>);

impl Texts {
    fn read(&mut self, file: &Path) -> Result<Rc<str>> {
        if let Some(text) = self.0.get(file) {
            return Ok(text.clone());
        }
        let bytes = fs::read(file).with_context(|| file.display().to_string())?;
        let encoding = if bytes.starts_with(&[0xff, 0xfe]) { encoding_rs::UTF_16LE } else { encoding_rs::UTF_8 };
        let text: Rc<str> = encoding.decode_with_bom_removal(&bytes).0.into();
        self.0.insert(file.into(), text.clone());
        Ok(text)
    }
}

/// The files of a collection that are switched on and really in it.
#[derive(Default)]
struct Inventory {
    files: HashMap<Key, PathBuf>,
    /// Every manifest with the scripts below it that no nearer manifest owns.
    packages: Vec<(PathBuf, Vec<PathBuf>)>,
    legacy: Vec<PathBuf>,
}

impl Inventory {
    fn read(root: &Path) -> Result<Self> {
        let mut inventory = Self::default();
        if !fs::symlink_metadata(root)?.is_symlink() {
            inventory.walk(root, None)?;
        }
        Ok(inventory)
    }

    fn walk(&mut self, folder: &Path, mut owner: Option<usize>) -> Result<()> {
        let entries = fs::read_dir(folder)?.collect::<std::io::Result<Vec<_>>>()?;
        let is_file = |entry: &fs::DirEntry| entry.file_type().is_ok_and(|kind| kind.is_file());
        if let Some(manifest) =
            entries.iter().find(|entry| is_file(entry) && entry.file_name().eq_ignore_ascii_case(MANIFEST))
        {
            owner = Some(self.packages.len());
            self.packages.push((manifest.path(), Vec::new()));
        }
        for entry in entries {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let path = entry.path();
            if name.starts_with('.') || name.starts_with("disabled") {
                continue;
            }
            if entry.file_type()?.is_dir() {
                self.walk(&path, owner)?;
            } else if is_file(&entry) {
                self.files.insert(key(&path), path.clone());
                if has_extension(&path, &["ini", "vkini"]) {
                    self.legacy.push(path.clone());
                }
                if let Some(owner) = owner
                    && has_extension(&path, &["efvk", "efpart", "ini", "vkini"])
                {
                    self.packages[owner].1.push(path);
                }
            }
        }
        Ok(())
    }
}

/// A script as the loader reads it: a file and the parts its manifest appends.
struct Script {
    file: PathBuf,
    key: Key,
    /// The file it stands for in `include` lines, with the extension `.ini`.
    logical: Key,
    parts: Vec<PathBuf>,
    package: Option<usize>,
    lines: Vec<String>,
    namespace: Option<String>,
}

/// A complete EFMR package. It is indivisible: every entry and part it declares belongs to it.
struct Package {
    manifest: PathBuf,
    shared: Vec<PathBuf>,
}

/// Reads a manifest. Nothing when the loader would refuse it and use the INI files instead.
fn native_package(
    manifest: &Path,
    members: &[PathBuf],
    texts: &mut Texts,
) -> Result<Option<(Package, Vec<ini_files::Script>)>> {
    let folder = manifest.parent().unwrap_or(Path::new(""));
    let folder_key = key(folder);
    let available: HashMap<Key, &PathBuf> = members.iter().map(|file| (key(file), file)).collect();
    let (mut version, mut requires) = (false, HashSet::new());
    let (mut shared, mut seen) = (Vec::new(), HashSet::new());
    for line in code_lines(&texts.read(manifest)?) {
        let Some((field, value)) = assignment(&line) else { return Ok(None) };
        match field.to_lowercase().as_str() {
            "version" if !version && value == "1" => version = true,
            "requires" if requires.is_empty() => {
                requires.extend(value.to_lowercase().split(',').map(|feature| feature.trim().to_owned()));
            }
            field @ ("entry" | "part" | "proportion_read") => {
                let read = field == "proportion_read";
                let value = if read { value.split(',').next().unwrap_or_default() } else { value };
                let target = relative_file(folder, value).filter(|target| is_inside(&key(target), &folder_key));
                let Some(target) = target else { return Ok(None) };
                let member = available.get(&key(&target));
                if read {
                    let Some(member) = member.filter(|_| has_extension(&target, &["ini", "vkini"])) else {
                        return Ok(None);
                    };
                    shared.push((*member).clone());
                    continue;
                }
                if !seen.insert(key(&target)) {
                    return Ok(None);
                }
                if field == "part" {
                    let Some(member) = member.filter(|_| has_extension(&target, &["efpart"])) else { return Ok(None) };
                    let text = texts.read(member)?;
                    let named = text.lines().filter_map(|line| assignment(line.trim_start()));
                    let named = named.into_iter().any(|(name, _)| name.eq_ignore_ascii_case("namespace"));
                    if text.trim().is_empty() || named {
                        return Ok(None);
                    }
                }
            }
            _ => return Ok(None),
        }
    }
    let has = |feature: &str| requires.contains(feature);
    if !version || !has("base-textures") || !shared.is_empty() && !has("proportion-controls") {
        return Ok(None);
    }
    let files: Vec<PathBuf> = std::iter::once(manifest.to_path_buf()).chain(members.iter().cloned()).collect();
    let mut entries = ini_files::select_scripts(&files);
    entries.retain(|entry| has_extension(&entry.file, &["efvk"]));
    for entry in &entries {
        if texts.read(&entry.file)?.trim().is_empty() || !entry.parts.is_empty() && !has("entry-parts") {
            return Ok(None);
        }
    }
    let package = Package { manifest: manifest.into(), shared };
    Ok((!entries.is_empty()).then_some((package, entries)))
}

/// Everything the loader would read from the collection.
struct Collection {
    root: Key,
    files: HashMap<Key, PathBuf>,
    packages: Vec<Package>,
    scripts: Vec<Script>,
    by_file: HashMap<Key, usize>,
}

impl Collection {
    fn read(root: &Path, loader: &str, texts: &mut Texts) -> Result<Self> {
        let Inventory { files, packages: found, legacy } = Inventory::read(root)?;
        let native = matches!(loader, "" | "efmr");
        let (mut packages, mut selected, mut replaced) = (Vec::new(), Vec::new(), HashSet::new());
        for (manifest, members) in found.iter().filter(|_| native) {
            let Some((package, entries)) = native_package(manifest, members, texts)? else { continue };
            for entry in entries {
                replaced.insert(key(&entry.logical));
                selected.push((entry, Some(packages.len())));
            }
            packages.push(package);
        }
        for file in legacy {
            let vulkan = has_extension(&file, &["vkini"]);
            if vulkan && !native && loader != "efmi" {
                continue;
            }
            let shadowed = !vulkan && files.contains_key(&sibling(&file, "vkini"));
            if native && (replaced.contains(&sibling(&file, "ini")) || shadowed) {
                continue;
            }
            // EFMI can switch between DX11 and the Vulkan bridge, so it keeps both variants.
            selected.push((ini_files::Script { logical: file.clone(), file, parts: Vec::new() }, None));
        }
        let mut scripts = Vec::new();
        for (entry, package) in selected {
            let mut text = texts.read(&entry.file)?.to_string();
            for part in &entry.parts {
                text.push('\n');
                text.push_str(&texts.read(part)?);
            }
            let lines = code_lines(&text);
            scripts.push(Script {
                key: key(&entry.file),
                logical: sibling(&entry.logical, "ini"),
                namespace: declared_namespace(&lines),
                file: entry.file,
                parts: entry.parts,
                package,
                lines,
            });
        }
        let by_file = scripts.iter().enumerate().map(|(index, script)| (script.key.clone(), index)).collect();
        Ok(Self { root: key(root), files, packages, scripts, by_file })
    }
}

/// Follows what scripts need, from the ones the Mods use to whatever those load.
struct Search<'a> {
    collection: &'a Collection,
    mods: Vec<Key>,
    /// Namespaces the Mods bring themselves.
    local: HashSet<&'a str>,
    providers: HashMap<&'a str, Vec<usize>>,
    wanted: Vec<usize>,
    files: HashSet<PathBuf>,
    texts: Texts,
}

impl<'a> Search<'a> {
    fn want(&mut self, script: usize) {
        if !self.wanted.contains(&script) {
            self.wanted.push(script);
        }
    }

    /// Asks for every script that provides what these lines use. True when there is one.
    fn follow(&mut self, script: &Script) -> bool {
        let mut used = false;
        for name in references(&script.lines) {
            if self.local.contains(name.as_str()) {
                continue;
            }
            for provider in self.providers.get(name.as_str()).cloned().unwrap_or_default() {
                used = true;
                self.want(provider);
            }
        }
        used
    }

    /// Adds a file a script loads, `field` being the word in front of it.
    fn asset(&mut self, folder: &Path, value: &str, field: &str) -> Result<()> {
        let collection = self.collection;
        let Some(target) = relative_file(folder, value) else { return Ok(()) };
        let target_key = key(&target);
        if !is_inside(&target_key, &collection.root) {
            return Ok(());
        }
        if field == "include_recursive" {
            for (index, _) in collection.scripts.iter().enumerate().filter(|(_, script)| is_inside(&script.key, &target_key)) {
                self.want(index);
            }
            return Ok(());
        }
        if field == "include" && has_extension(&target, &["ini", "vkini"]) {
            let logical = sibling(&target, "ini");
            for (index, _) in collection.scripts.iter().enumerate().filter(|(_, script)| script.logical == logical) {
                self.want(index);
            }
            return Ok(());
        }
        let Some(file) = collection.files.get(&target_key) else { return Ok(()) };
        if self.files.contains(file) || self.mods.iter().any(|folder| is_inside(&target_key, folder)) {
            return Ok(());
        }
        if let Some(script) = collection.by_file.get(&target_key) {
            self.want(*script);
            return Ok(());
        }
        self.files.insert(file.clone());
        if has_extension(file, &["hlsl", "hlsli", "fx", "fxh"]) {
            static INCLUDE: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r#"(?im)^\s*#\s*include\s+"([^"]+)""#).unwrap());
            let text = self.texts.read(file)?;
            for include in INCLUDE.captures_iter(&text) {
                self.asset(file.parent().unwrap_or(folder), &include[1], "")?;
            }
        }
        Ok(())
    }

    /// Adds a wanted script and asks for what it needs in turn.
    fn include(&mut self, index: usize) -> Result<()> {
        let collection = self.collection;
        let script = &collection.scripts[index];
        self.files.insert(script.file.clone());
        if let Some(package) = script.package {
            self.files.insert(collection.packages[package].manifest.clone());
            for (index, _) in collection.scripts.iter().enumerate().filter(|(_, other)| other.package == Some(package)) {
                self.want(index);
            }
            self.files.extend(script.parts.iter().cloned());
            for shared in &collection.packages[package].shared {
                let name = shared.file_name().unwrap_or_default().to_string_lossy();
                self.asset(shared.parent().unwrap_or(Path::new("")), &name, "")?;
            }
        }
        self.follow(script);
        // A part uses the folder of its entry, not its own.
        let folder = script.file.parent().unwrap_or(Path::new(""));
        for (name, value) in script.lines.iter().filter_map(|line| assignment(line)) {
            let name = name.to_lowercase();
            if matches!(
                name.as_str(),
                "filename" | "include" | "include_recursive" | "vs" | "hs" | "ds" | "gs" | "ps" | "cs"
            ) {
                self.asset(folder, value, &name)?;
            }
        }
        Ok(())
    }
}

/// The files outside `mods` that these Mods, and the scripts found on the way, need.
pub fn find_shared_files(root: &Path, mods: &[PathBuf], loader: &str) -> Result<SharedFiles> {
    let root = paths::resolve(root);
    let mod_keys: Vec<Key> = mods.iter().map(|folder| key(folder)).collect();
    if matches!(loader, "eff" | "be") || mod_keys.contains(&key(&root)) {
        return Ok(SharedFiles::default());
    }
    let mut texts = Texts::default();
    let collection = Collection::read(&root, loader, &mut texts)?;
    let mut search = Search {
        collection: &collection,
        mods: mod_keys,
        local: HashSet::new(),
        providers: HashMap::new(),
        wanted: Vec::new(),
        files: HashSet::new(),
        texts,
    };
    let mut owners = HashMap::new();
    for (index, script) in collection.scripts.iter().enumerate() {
        let owner = search.mods.iter().position(|folder| is_inside(&script.key, folder));
        if let Some(owner) = owner {
            owners.insert(index, owner);
        }
        match &script.namespace {
            Some(name) if owner.is_some() => {
                search.local.insert(name);
            }
            Some(name) => search.providers.entry(name).or_default().push(index),
            None => {}
        }
    }
    let mut users = BTreeSet::new();
    for (index, script) in collection.scripts.iter().enumerate() {
        if let Some(owner) = owners.get(&index)
            && search.follow(script)
        {
            users.insert(*owner);
        }
    }
    let mut position = 0;
    while let Some(index) = search.wanted.get(position).copied() {
        position += 1;
        if !owners.contains_key(&index) {
            search.include(index)?;
        }
    }
    let mut files: Vec<PathBuf> =
        search.files.iter().map(|file| file.strip_prefix(&root).unwrap_or(file).to_path_buf()).collect();
    files.sort();
    Ok(SharedFiles { files, users: users.into_iter().collect() })
}

/// Fails when an EFMR manifest above `member` owns scripts inside it: such a package has to be
/// installed as one Mod.
pub fn assert_separate_entry(root: &Path, member: &Path, loader: &str) -> Result<()> {
    let member = paths::resolve(member);
    if loader != "efmr" || !paths::is_inside(&member, root) || paths::same(&member, root) {
        return Ok(());
    }
    if member.join(MANIFEST).exists() {
        return Ok(());
    }
    let member_key = key(&member);
    for folder in member.ancestors().skip(1).take_while(|folder| paths::is_inside(folder, root)) {
        let manifest = folder.join(MANIFEST);
        if !fs::symlink_metadata(&manifest).is_ok_and(|data| data.is_file()) {
            continue;
        }
        for line in code_lines(&Texts::default().read(&manifest)?) {
            let Some((field, value)) = assignment(&line) else { continue };
            let value = match field.to_lowercase().as_str() {
                "proportion_read" => value.split(',').next().unwrap_or_default(),
                "entry" | "part" => value,
                _ => continue,
            };
            if relative_file(folder, value).is_some_and(|file| is_inside(&key(&file), &member_key)) {
                let name = member.file_name().unwrap_or_default().to_string_lossy();
                bail!("{MANIFEST} · {name} → {}", t!("characters.import.singleMod"));
            }
        }
        break;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        _folder: tempfile::TempDir,
        root: PathBuf,
    }

    fn collection(files: &[(&str, &str)]) -> Fixture {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("Outfits");
        for (name, contents) in files {
            let file = root.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, contents).unwrap();
        }
        Fixture { _folder: folder, root }
    }

    impl Fixture {
        fn shared(&self, mods: &[&str], loader: &str) -> (Vec<String>, Vec<usize>) {
            let mods: Vec<_> = mods.iter().map(|name| self.root.join(name)).collect();
            let found = find_shared_files(&self.root, &mods, loader).unwrap();
            let names = found.files.iter().map(|file| file.to_string_lossy().replace('\\', "/")).collect();
            (names, found.users)
        }
    }

    const CONTROLLER: &str = "namespace = Outfits\\Menu\n[Constants]\nglobal persist $outfit = 0\n[ResourceMenu]\nfilename = Textures\\menu.dds\n";

    #[test]
    fn a_controller_and_the_files_it_loads_are_kept_once() {
        let fixture = collection(&[
            ("Controller.ini", CONTROLLER),
            ("Textures/menu.dds", "dds"),
            ("readme.txt", "notes"),
            ("A/a.ini", "[TextureOverrideA]\nhash = 1\nif $\\Outfits\\Menu\\outfit == 0\nendif\n"),
            ("B/b.ini", "[TextureOverrideB]\nhash = 2\n; $\\Outfits\\Menu\\outfit only mentioned in a comment\n"),
        ]);
        let expected = vec!["Controller.ini".to_owned(), "Textures/menu.dds".to_owned()];
        assert_eq!(fixture.shared(&["A", "B"], ""), (expected, vec![0]));
        // The whole collection as one Mod leaves nothing outside it.
        assert_eq!(fixture.shared(&[""], ""), (vec![], vec![]));
    }

    #[test]
    fn namespaces_are_followed_and_those_of_an_imported_mod_are_not_copied() {
        let fixture = collection(&[
            (
                "Shared/Controller.ini",
                &CONTROLLER.replace("filename = Textures\\menu.dds\n", "run = CommandList\\Outfits\\Keys\\Apply\n"),
            ),
            ("Shared/Keys.ini", "namespace = Outfits\\Keys\n[CommandListApply]\n"),
            ("Shared/DISABLED_Controller.ini", CONTROLLER),
            ("Unused/Other.ini", "namespace = Unrelated\n[Constants]\n"),
            ("Unused/Base.ini", "namespace = Outfits\n[Constants]\nglobal $shown = 1\n"),
            ("Chars/A/a.ini", "[TextureOverrideA]\nrun = CommandList\\OUTFITS\\menu\\Toggle\n"),
            ("Chars/B/b.ini", "namespace = Outfits\\B\n[TextureOverrideB]\nhash = 2\n"),
            ("Chars/C/c.ini", "[TextureOverrideC]\nif $\\Outfits\\B\\shown\nendif\n"),
        ]);
        let expected = vec!["Shared/Controller.ini".to_owned(), "Shared/Keys.ini".to_owned()];
        assert_eq!(fixture.shared(&["Chars/A", "Chars/B", "Chars/C"], ""), (expected, vec![0]));
    }

    #[test]
    fn a_namespace_nothing_refers_to_is_left_out() {
        let fixture = collection(&[
            ("Controller.ini", CONTROLLER),
            ("A/a.ini", "[TextureOverrideA]\nhash = 1\n"),
            ("B/b.ini", "[TextureOverrideB]\nhash = 2\n"),
        ]);
        assert_eq!(fixture.shared(&["A", "B"], ""), (vec![], vec![]));
    }

    const PACKAGE: &str = "version=1\nrequires=base-textures,entry-parts\nentry=control.ini\npart=parts/one.efpart\n";

    #[test]
    fn efmr_keeps_the_whole_declared_package_and_follows_shader_includes() {
        let panel = format!("{PACKAGE}entry=skin.ini\n");
        let fixture = collection(&[
            ("A/ef-vulkan.mod", PACKAGE),
            ("A/control.efvk", "[Present]"),
            ("A/parts/one.efpart", "run = CommandList\\Wardrobe\\Show"),
            ("A/control.ini", "[Present]\nrun=CommandList\\Legacy\\Run"),
            ("A/parts/orphan.efpart", "run=CommandList\\Unused\\Run"),
            ("A/old.efvk", "run=CommandList\\Unused\\Run"),
            ("Panel/ef-vulkan.mod", &panel),
            ("Panel/control.efvk", "namespace=Wardrobe\n[CommandListShow]"),
            ("Panel/parts/one.efpart", "run=CommandList\\Keys\\Use\n[ResourceThumb]\nfilename=assets/icon.dds"),
            ("Panel/skin.efvk", "[CustomShaderRead]\ncs = shaders/skin.hlsl"),
            ("Panel/shaders/skin.hlsl", "#include \"base.hlsli\"\n"),
            ("Panel/shaders/base.hlsli", "float a;"),
            ("Panel/assets/icon.dds", "needed"),
            ("Panel/assets/other.dds", "other"),
            ("Panel/parts/assets/icon.dds", "wrong root"),
            ("Panel/old.efvk", "namespace=Wardrobe\n[Constants]"),
            ("keys.vkini", "namespace=Keys\n[CommandListUse]\n"),
            ("keys.ini", "namespace=Fallback\n[Constants]"),
            ("unused.ini", "namespace=Unused\n[Present]"),
            ("legacy.ini", "namespace=Legacy\n[Present]"),
        ]);
        let expected = [
            "keys.vkini",
            "Panel/assets/icon.dds",
            "Panel/control.efvk",
            "Panel/ef-vulkan.mod",
            "Panel/parts/one.efpart",
            "Panel/shaders/base.hlsli",
            "Panel/shaders/skin.hlsl",
            "Panel/skin.efvk",
        ];
        let (mut files, users) = fixture.shared(&["A"], "efmr");
        files.sort_by_key(|file| file.to_lowercase());
        assert_eq!((files, users), (expected.map(str::to_owned).to_vec(), vec![0]));
        assert_eq!(fixture.shared(&["A"], "efmi").0, ["legacy.ini"]);
    }

    #[test]
    fn a_broken_package_falls_back_to_vkini() {
        let fixture = collection(&[
            ("A/ef-vulkan.mod", "version=1\nrequires=base-textures,entry-parts\nentry=a.ini\npart=missing.efpart"),
            ("A/a.efvk", "[Present]\nrun=CommandList\\Invalid\\Cmd"),
            (
                "A/a.vkini",
                "[Present]\nrun=CommandList\\Active\\Cmd ; $\\Invalid\\x\n[Resource]\nfilename = Assets\\Invalid\\Other.dds",
            ),
            ("A/a.ini", "[Present]\nrun=CommandList\\Invalid\\Cmd"),
            ("a.vkini", "namespace=Active\n[Present]"),
            ("a.ini", "namespace=Invalid\n[Present]"),
            ("bad.ini", "namespace=Invalid\n[Present]"),
        ]);
        assert_eq!(fixture.shared(&["A"], "efmr"), (vec!["a.vkini".to_owned()], vec![0]));
    }

    #[test]
    fn a_package_cannot_be_split_from_its_manifest() {
        let fixture = collection(&[
            ("ef-vulkan.mod", "version=1\nrequires=base-textures,entry-parts\nentry=A/script.ini\npart=B/part.efpart"),
            ("A/script.efvk", "[Present]"),
            ("B/part.efpart", "$x = 1"),
            ("C/own.ini", "[Present]"),
        ]);
        let check = |name: &str, loader: &str| assert_separate_entry(&fixture.root, &fixture.root.join(name), loader);
        assert!(check("A", "efmr").unwrap_err().to_string().contains("ef-vulkan.mod"));
        assert!(check("B", "efmr").is_err());
        assert!(check("C", "efmr").is_ok() && check("A", "efmi").is_ok());
        assert!(assert_separate_entry(&fixture.root, &fixture.root, "efmr").is_ok());
    }
}
