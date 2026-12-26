//! Finding out what the files and folders chosen for an import hold.

use std::{fs, thread};

use super::{
    INTEGRATED_NAME, ImportItem, ImportKind, ImportMode, ImportPlan, IntegratedCounts, IntegratedOption, SplitOption,
    folder::Folder, integrated, local::is_loose_mod, shared_namespaces::is_script_entry,
};
use crate::{
    archives::{disguised, extract::extension, names::mod_archive_name},
    games::{pak::files as pak, settings},
    install::managed,
    prelude::*,
};

/// Archives larger than this are unpacked by the user.
pub const LARGE_ARCHIVE_BYTES: u64 = 10 * 1024 * 1024 * 1024;
/// How deep a folder is searched for Mods, and into how many levels it can be split.
const SEARCH_DEPTH: usize = 5;
const PLAN_DEPTH: usize = 5;

const ARCHIVES: [&str; 5] = ["zip", "rar", "7z", "exe", "mp4"];
const IMAGES: [&str; 7] = ["png", "jpg", "jpeg", "dds", "webp", "bmp", "gif"];

/// Lists what can be installed from the given files and folders.
pub fn scan_paths(sources: &[PathBuf]) -> Vec<ImportItem> {
    let scan = Scan::new();
    let mut found = Vec::new();
    for source in sources {
        let Ok(data) = fs::metadata(source) else { continue };
        if data.is_file() {
            found.push(Found::of_file(source.clone(), true));
        } else if data.is_dir() {
            let folder = Folder::new(source);
            match managed_item(source).or_else(|| scan.plan_item(&folder)) {
                Some(item) => found.push(item.into()),
                None => found.extend(scan.search_or_whole(&folder).into_iter().map(Found::from)),
            }
        }
    }
    resolve_files(found)
}

/// Like [`scan_paths`] for the contents of one folder the user picked as a source.
pub fn scan_folder(folder: &Path) -> Result<Vec<ImportItem>> {
    let scan = Scan::new();
    fs::read_dir(folder).with_context(|| folder.display().to_string())?;
    let folder = Folder::new(folder);
    if let Some(item) = scan.plan_item(&folder) {
        return Ok(vec![item]);
    }
    let mut found = Vec::new();
    for child in folder.folders() {
        match managed_item(&child.path).or_else(|| scan.recognise(child)) {
            Some(item) => found.push(item.into()),
            None => found.extend(scan.search_or_whole(child).into_iter().map(Found::from)),
        }
    }
    found.extend(folder.files().iter().map(|name| Found::of_file(folder.path.join(name), true)));
    Ok(resolve_files(found))
}

/// The same thing can be reached in two ways; it is listed once.
fn push(items: &mut Vec<ImportItem>, item: ImportItem) {
    let known = |other: &ImportItem| (other.kind, &other.path, &other.name) == (item.kind, &item.path, &item.name);
    if !items.iter().any(known) {
        items.push(item);
    }
}

fn managed_item(source: &Path) -> Option<ImportItem> {
    let target = managed::scan(source)?;
    let folder = source.is_dir();
    let name = if folder { source.file_name() } else { source.file_stem() };
    Some(ImportItem {
        name: name.unwrap_or_default().to_string_lossy().into_owned(),
        path: source.into(),
        kind: if folder { ImportKind::Folder } else { ImportKind::File },
        managed: Some(target),
        ..Default::default()
    })
}

fn folder_item(folder: &Folder) -> ImportItem {
    let name = folder.name();
    ImportItem {
        name: if name.is_empty() { "Mod".into() } else { name },
        path: folder.path.clone(),
        kind: ImportKind::Folder,
        ..Default::default()
    }
}

/// Something in a folder. Files are looked into afterwards, several at once.
enum Found {
    Item(Box<ImportItem>),
    /// With `true` a file without an extension can be a disguised Mod.
    File(PathBuf, bool),
}

impl From<ImportItem> for Found {
    fn from(item: ImportItem) -> Self {
        Self::Item(Box::new(item))
    }
}

impl Found {
    fn of_file(file: PathBuf, extensionless: bool) -> Self {
        match managed_item(&file) {
            Some(item) => item.into(),
            None => Self::File(file, extensionless),
        }
    }
}

fn resolve_files(found: Vec<Found>) -> Vec<ImportItem> {
    let threads = thread::available_parallelism().map_or(4, |count| count.get().min(8));
    let work = found.into_iter().map(|found| {
        move || match found {
            Found::Item(item) => Some(*item),
            Found::File(file, extensionless) => file_item(&file, extensionless).or_else(|| loose_package(&file)),
        }
    });
    let mut items = Vec::new();
    for item in task::parallel(work.collect(), threads).into_iter().flatten() {
        push(&mut items, item);
    }
    items
}

fn is_archive(file: &Path) -> bool {
    ARCHIVES.contains(&extension(file).as_str()) || is_loose_mod(file, &settings::active_game_id())
}

fn file_item(file: &Path, extensionless: bool) -> Option<ImportItem> {
    let extension = extension(file);
    let disguised = match extension.as_str() {
        "mp4" | "zip" => disguised::is_disguised(file),
        "" if extensionless => disguised::is_disguised(file),
        _ => false,
    };
    if !disguised && !is_archive(file) {
        return None;
    }
    let size = fs::metadata(file).map(|data| data.len()).unwrap_or_default();
    Some(ImportItem {
        name: mod_archive_name(file),
        path: file.into(),
        kind: if extension.is_empty() { ImportKind::Disguised } else { ImportKind::File },
        disguised: Some(disguised),
        file_size: size,
        large_archive: size > LARGE_ARCHIVE_BYTES && is_unpacked_by_programs(file),
        ..Default::default()
    })
}

/// An Unreal package lying about: its folder is what can be imported.
fn loose_package(file: &Path) -> Option<ImportItem> {
    let name = file.file_name()?.to_string_lossy().into_owned();
    if !pak::is_package_file(&name) || extension(Path::new(pak::plain_name(&name))) == "sig" {
        return None;
    }
    let folder = file.parent()?;
    let own = |package: &pak::Package| {
        package.complete && package.files.values().any(|member| folder.join(member) == file)
    };
    let package = pak::packages(folder).into_iter().find(own)?;
    Some(ImportItem { name: package.name, path: folder.into(), kind: ImportKind::PakFolder, ..Default::default() })
}

fn is_unpacked_by_programs(file: &Path) -> bool {
    matches!(extension(file).as_str(), "zip" | "rar" | "7z" | "exe")
}

pub fn is_large_archive(file: &Path) -> bool {
    is_unpacked_by_programs(file)
        && fs::metadata(file).is_ok_and(|data| data.is_file() && data.len() > LARGE_ARCHIVE_BYTES)
}

fn size_label(file: &Path) -> String {
    let Ok(data) = fs::metadata(file) else { return t!("backend.install.advice.sizeUnavailable") };
    let in_units = |unit: f64| format!("{:.1}", data.len() as f64 / unit);
    match data.len() {
        size if size >= 1 << 20 => t!("backend.install.advice.mB", progress = in_units(1_048_576.)),
        size if size >= 1 << 10 => t!("backend.install.advice.kB", progress = in_units(1024.)),
        size => t!("backend.install.advice.b", size = size),
    }
}

/// Tells the user to unpack a large archive first.
pub fn large_archive_message(file: &Path) -> String {
    let name = file.file_name().unwrap_or(file.as_os_str()).to_string_lossy();
    [
        t!("backend.imports.batchScan.largeArchiveDetected", fileName = name),
        t!("backend.imports.batchScan.archiveSize", fileSizeLabel = size_label(file)),
        t!("backend.imports.batchScan.extractLargeArchiveFirst"),
    ]
    .join("\n")
}

/// Whether the files of the folder itself make it a Mod.
fn is_mod_folder(folder: &Folder) -> bool {
    let is_script = |name: &String| is_script_entry(name) || pak::is_package_file(name) || extension(Path::new(name)) == "bem";
    let is_image = |name: &String| IMAGES.contains(&extension(Path::new(name)).as_str());
    let packages = |child: &Folder| {
        matches!(child.name().to_lowercase().as_str(), "pak" | "paks") && pak::has_packages(&child.path)
    };
    folder.files().iter().any(is_script)
        || folder.folders().iter().any(packages)
        || folder.visible_folders().next().is_none() && folder.files().iter().any(is_image)
}

/// Whether the folder is a Mod that spreads over folders: each of them looks like a part of one.
fn looks_like_mod_root(folder: &Folder) -> bool {
    const PARTS: [&str; 10] = [
        "meshes", "textures", "resource", "resources", "shaderfixes", "shader", "shaders", "buf", "buffer", "buffers",
    ];
    let is_part = |child: &Folder| {
        is_mod_folder(child)
            || child.visible_folders().any(|inner| PARTS.contains(&inner.name().to_lowercase().as_str()))
    };
    is_mod_folder(folder) || folder.visible_folders().next().is_some() && folder.visible_folders().all(is_part)
}

/// The folders that could be Mods of their own: at least two, and no script beside them.
pub fn multi_mod_folders(folder: &Path) -> Vec<String> {
    multi_mods(&Folder::new(folder))
}

pub(super) fn multi_mods(folder: &Folder) -> Vec<String> {
    let visible = folder.files().iter().filter(|name| !name.starts_with('.'));
    if visible.into_iter().any(|name| is_script_entry(name) || pak::is_package_file(name) || extension(Path::new(name)) == "bem") {
        return Vec::new();
    }
    let names: Vec<_> = folder.visible_folders().filter(|child| child.has_files()).map(Folder::name).collect();
    if names.len() < 2 { Vec::new() } else { names }
}

/// Whether a pack found in `source` could as well be a single Mod, because the folder is called
/// neither `Mods` nor anything else that settles it.
pub fn is_ambiguous_integrated(source: &Path, mods_folder: &Path) -> bool {
    is_ambiguous(&Folder::new(source), mods_folder)
}

pub(super) fn is_ambiguous(source: &Folder, mods_folder: &Path) -> bool {
    let named_mods = |path: &Path| path.file_name().is_some_and(|name| name.eq_ignore_ascii_case("mods"));
    !named_mods(mods_folder) && !named_mods(&source.path) && looks_like_mod_root(source)
}

/// Authors name single Mods `角色-服装`.
fn looks_like_mod_name(name: &str) -> bool {
    name.contains(['-', '_', '—', '－'])
}

/// `根目录/a/b` for the interface.
fn display_path<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let parts = parts.into_iter().map(|part| part.replace('\\', "/")).map(|part| part.trim_matches('/').to_owned());
    parts.filter(|part| !part.is_empty()).collect::<Vec<_>>().join("/")
}

/// A few names for a label.
fn sample(names: &[String]) -> String {
    let shown = names.iter().take(3).map(String::as_str).collect::<Vec<_>>().join("、");
    if names.len() > 3 {
        t!("backend.imports.batchScan.optionSample", shown = shown, count = names.len())
    } else {
        shown
    }
}

/// The one of `candidates` that all the folders are in directly.
fn common_parent<'a>(folders: &[&Folder], candidates: &[&'a Folder]) -> Option<&'a Folder> {
    candidates.iter().find(|parent| folders.iter().all(|folder| folder.path.parent() == Some(&parent.path))).copied()
}

/// One scan. The game cannot change in the middle of it.
struct Scan {
    game_id: String,
}

impl Scan {
    fn new() -> Self {
        Self { game_id: settings::active_game_id() }
    }

    /// The folder as a pack or a Mod, nothing when it is neither.
    fn recognise(&self, folder: &Folder) -> Option<ImportItem> {
        if let Some(library) = integrated::find_in(folder, &self.game_id) {
            let name = folder.name();
            return Some(ImportItem {
                name: if name.is_empty() { INTEGRATED_NAME.into() } else { name },
                path: folder.path.clone(),
                kind: ImportKind::IntegratedPackage,
                integrated: Some(IntegratedCounts::default()),
                integrated_ambiguous: is_ambiguous(folder, &library),
                ..Default::default()
            });
        }
        is_mod_folder(folder).then(|| self.plan_item(folder).unwrap_or_else(|| folder_item(folder)))
    }

    /// Looks for Mods and archives inside a folder that is nothing itself.
    fn search(&self, folder: &Folder, depth: usize, found: &mut Vec<Found>) {
        if depth == 0 {
            return;
        }
        for child in folder.folders() {
            match managed_item(&child.path).or_else(|| self.recognise(child)) {
                Some(item) => found.push(item.into()),
                None => self.search(child, depth - 1, found),
            }
        }
        found.extend(folder.files().iter().map(|name| Found::of_file(folder.path.join(name), false)));
    }

    /// What is inside the folder, or the folder itself when nothing was found.
    fn search_or_whole(&self, folder: &Folder) -> Vec<ImportItem> {
        let mut found = Vec::new();
        self.search(folder, SEARCH_DEPTH, &mut found);
        let items = resolve_files(found);
        if items.is_empty() { vec![folder_item(folder)] } else { items }
    }

    /// The folder with every way to read it. Nothing when it does not look like Mods at all.
    fn plan_item(&self, folder: &Folder) -> Option<ImportItem> {
        let name = folder.name();
        let package = integrated::inspect_folder(folder, &self.game_id);
        let ambiguous = package.as_ref().is_some_and(|package| is_ambiguous(folder, &package.mods_folder));
        let multi_mods = multi_mods(folder);
        let plan = self.plan(folder, package.as_ref(), ambiguous, &multi_mods);
        if package.is_none() && plan.split_options.is_empty() && !looks_like_mod_root(folder) && !looks_like_mod_name(&name)
        {
            return None;
        }
        Some(ImportItem {
            kind: ImportKind::FolderPlan,
            mode: plan.default_mode,
            split_option: plan.default_split,
            integrated_option: plan.default_integrated,
            integrated: package.map(|package| package.counts),
            integrated_ambiguous: ambiguous,
            multi_mods,
            plan: Some(Box::new(plan)),
            ..folder_item(folder)
        })
    }

    /// Every level the folder can be split at or read as a pack from, and the likeliest of them.
    fn plan(
        &self,
        root: &Folder,
        package: Option<&integrated::IntegratedPackage>,
        ambiguous: bool,
        multi_mods: &[String],
    ) -> ImportPlan {
        let root_name = folder_item(root).name;
        let relative = |path: &Path| path.strip_prefix(&root.path).unwrap_or(path).to_string_lossy().into_owned();
        let mut plan = ImportPlan {
            root: root.path.clone(),
            whole: ImportItem { plan_root: Some(root.path.clone()), ..folder_item(root) },
            ..Default::default()
        };
        let (mut above, mut parents) = (Vec::new(), vec![root]);
        for depth in 0..PLAN_DEPTH {
            let children: Vec<&Folder> =
                parents.iter().flat_map(|parent| parent.visible_folders()).filter(|child| child.has_files()).collect();
            if children.is_empty() {
                break;
            }
            let parent_names: Vec<_> = parents.iter().map(|parent| parent.name()).collect();
            // The folder a pack at this level would be: the only parent, or the one of all parents.
            let library = match parents.as_slice() {
                [parent] => Some(*parent),
                parents => common_parent(parents, &above),
            };
            let siblings = if parents.len() > 1 { t!("backend.imports.batchScan.siblingFolders") } else { String::new() };
            let place = library.map(|library| relative(&library.path)).unwrap_or_default();
            let items: Vec<_> = children
                .iter()
                .map(|child| ImportItem {
                    plan_root: Some(root.path.clone()),
                    relative_path: relative(&child.path),
                    ..folder_item(child)
                })
                .collect();
            plan.split_options.push(SplitOption {
                label: if depth == 0 {
                    t!("backend.imports.batchScan.splitCurrentFolder")
                } else {
                    t!("backend.imports.batchScan.splitNamedFolder", batchPlanOptionSample = sample(&parent_names))
                },
                path_label: display_path([root_name.as_str(), &place, &siblings]),
                description: t!("backend.imports.batchScan.splitFolderDescription", count = items.len()),
                items,
            });
            if let Some(library) = library {
                let option = self.integrated_option(&plan, library, depth, &parent_names);
                plan.integrated_options.push(option);
            }
            above = std::mem::replace(&mut parents, children);
        }
        plan.root_name = root_name;
        let splits = &plan.split_options;
        plan.default_split = splits
            .iter()
            .position(|option| option.items.len() == multi_mods.len())
            .or_else(|| splits.iter().position(|option| option.items.len() > 1))
            .or((!splits.is_empty()).then_some(0));
        plan.default_integrated = package
            .and_then(|package| plan.integrated_options.iter().position(|option| option.item.path == package.mods_folder))
            .or((!plan.integrated_options.is_empty()).then_some(0));
        plan.default_mode = if package.is_some() && !ambiguous {
            ImportMode::Integrated
        } else if looks_like_mod_name(&plan.root_name) || looks_like_mod_root(root) {
            ImportMode::Single
        } else if !multi_mods.is_empty() || splits.iter().any(|option| option.items.len() > 1) {
            ImportMode::Multiple
        } else {
            ImportMode::Single
        };
        plan
    }

    fn integrated_option(
        &self,
        plan: &ImportPlan,
        library: &Folder,
        depth: usize,
        parents: &[String],
    ) -> IntegratedOption {
        let root_name = &plan.whole.name;
        let relative = library.path.strip_prefix(&plan.root).unwrap_or(&library.path).to_string_lossy().into_owned();
        let package = integrated::inspect_folder(library, &self.game_id);
        IntegratedOption {
            label: if depth == 0 {
                t!("backend.imports.batchScan.detectCurrentIntegratedPackage")
            } else {
                t!("backend.imports.batchScan.detectNamedIntegratedPackage", batchPlanOptionSample = sample(parents))
            },
            path_label: display_path([root_name.as_str(), &relative]),
            description: match &package {
                Some(package) => t!(
                    "backend.imports.batchScan.integratedPackageCounts",
                    characterCount = package.counts.characters,
                    modCount = package.counts.mods
                ),
                None => t!("backend.imports.batchScan.integratedPackageDescription"),
            },
            item: ImportItem {
                name: Some(library.name()).filter(|name| !name.is_empty()).unwrap_or_else(|| INTEGRATED_NAME.into()),
                path: library.path.clone(),
                kind: ImportKind::IntegratedPackage,
                mode: ImportMode::Integrated,
                plan_root: Some(plan.root.clone()),
                relative_path: relative,
                integrated: Some(package.map(|package| package.counts).unwrap_or_default()),
                ..Default::default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(files: &[&str]) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for file in files {
            let file = folder.path().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "x").unwrap();
        }
        folder
    }

    fn only(root: &Path, name: &str) -> ImportItem {
        let mut items = scan_paths(&[root.join(name)]);
        assert_eq!(items.len(), 1, "{items:#?}");
        items.remove(0)
    }

    fn names(option: &SplitOption) -> Vec<&str> {
        option.items.iter().map(|item| item.name.as_str()).collect()
    }

    #[test]
    fn a_folder_offers_every_level_it_can_be_split_at() {
        let root = folder(&["Pack/A/one/a.ini", "Pack/A/two/b.ini", "Pack/B/three/c.ini", "Pack/B/empty.txt", "Pack/.hidden/x.ini"]);
        fs::create_dir(root.path().join("Pack/Nothing")).unwrap();
        let item = only(root.path(), "Pack");
        assert_eq!((item.kind, item.name.as_str(), item.mode), (ImportKind::FolderPlan, "Pack", ImportMode::Multiple));
        assert_eq!(item.multi_mods, ["A", "B"]);
        let plan = item.plan.as_ref().unwrap();
        assert_eq!(plan.split_options.iter().map(names).collect::<Vec<_>>(), [vec!["A", "B"], vec!["one", "two", "three"]]);
        assert_eq!(plan.split_options[1].items[2].relative_path, r"B\three");
        assert_eq!(plan.default_split, Some(0));
        // One pack for the folder itself and one for the level below it, which is the same folder.
        assert_eq!(plan.integrated_options.len(), 2);
        assert!(plan.integrated_options.iter().all(|option| option.item.path == root.path().join("Pack")));
    }

    #[test]
    fn folders_that_are_not_parts_of_a_mod_are_several_mods() {
        let root = folder(&["Pack/A/one/a.ini", "Pack/B/deep/er/c.ini", "A-Dress/B/deep/er/c.ini", "A-Dress/C/x/y/c.ini"]);
        assert_eq!(only(root.path(), "Pack").mode, ImportMode::Multiple);
        // A name with a dash is one Mod, whatever is inside.
        assert_eq!(only(root.path(), "A-Dress").mode, ImportMode::Single);
    }

    #[test]
    fn a_mods_folder_is_a_pack_with_its_counts() {
        let root = folder(&["Download/Mods/X/one/a.ini", "Download/Mods/X/note.txt", "Download/Mods/Y/two/b.ini"]);
        let item = only(root.path(), "Download");
        assert_eq!((item.mode, item.integrated_ambiguous), (ImportMode::Integrated, false));
        assert_eq!(item.integrated, Some(IntegratedCounts { characters: 2, mods: 2, items: 3 }));
        let plan = item.plan.as_ref().unwrap();
        let chosen = &plan.integrated_options[item.integrated_option.unwrap()].item;
        assert_eq!((chosen.path.clone(), chosen.relative_path.as_str()), (root.path().join("Download/Mods"), "Mods"));
    }

    #[test]
    fn a_folder_of_downloads_lists_its_archives() {
        let root = folder(&["Files/a.rar", "Files/b.7z", "Files/notes.txt", "Files/c.exe", "other.txt"]);
        // Nothing in the folder is a Mod yet, so it is searched instead of split.
        let items = scan_paths(&[root.path().join("Files"), root.path().join("other.txt"), root.path().join("missing")]);
        let found: Vec<_> = items.iter().map(|item| (item.name.as_str(), item.type_label())).collect();
        assert_eq!(found, [("a", "rar".to_owned()), ("b", "7z".to_owned()), ("c", "exe".to_owned())]);
        assert_eq!(scan_folder(&root.path().join("Files")).unwrap(), items);
        assert!(items.iter().all(|item| item.kind == ImportKind::File && item.disguised == Some(false)));
    }

    #[test]
    fn labels_name_a_few_folders() {
        let names: Vec<_> = ["A", "B", "C", "D"].map(str::to_owned).to_vec();
        assert_eq!(sample(&names[..2]), "A、B");
        assert_eq!(sample(&names), "A、B、C 等 4 项");
        assert_eq!(display_path([r"根\", "", r"a\b"]), "根/a/b");
    }
}
