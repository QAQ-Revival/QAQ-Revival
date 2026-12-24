//! Loader packages and repair programs that arrive like a Mod.

use std::{env, fs};

use super::paths::{InstallContentType, infer_from_name, package_root, touches_mods};
use crate::{
    archives::extract::{self, ExtractOptions, Purpose, extension},
    fixes,
    games::{definitions, settings},
    prelude::*,
    system,
};

const MOST_FILES: usize = 20_000;
const MOST_BYTES: u64 = 4 << 30;

/// Where a package that is not a Mod goes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ManagedTarget {
    pub content_type: InstallContentType,
    /// What the file name says it is. The user can choose something else.
    pub suggested: InstallContentType,
    pub game_id: String,
    pub importer: String,
    pub path: Option<PathBuf>,
    pub label: String,
    /// Why it cannot be installed now.
    pub error: Option<String>,
}

/// The name of a game for texts.
pub(crate) fn game_name(game_id: &str) -> String {
    let configured = settings::game(game_id).map(|game| game.text("name")).filter(|name| !name.is_empty());
    let built_in = || definitions::builtin_game(game_id).map(|game| game.name.to_owned());
    configured.or_else(built_in).unwrap_or_else(|| game_id.to_owned())
}

/// The game a package is for: the importer's, the one asked for if it exists, or the active one.
pub(crate) fn target_game(game_id: &str, importer: &str) -> String {
    let wanted = definitions::importer_game(&importer.to_uppercase()).unwrap_or(game_id).trim();
    let known = settings::game(wanted).is_some() || definitions::builtin_game(wanted).is_some();
    if known { wanted.to_owned() } else { settings::active_game_id() }
}

/// The target for a package of this type. `game_id` and `importer` may be empty.
pub fn describe_target(content_type: InstallContentType, game_id: &str, importer: &str) -> ManagedTarget {
    let game_id = target_game(game_id, importer);
    let importer = match importer {
        "" => definitions::importer(&game_id).unwrap_or_default().to_owned(),
        importer => importer.to_uppercase(),
    };
    let mut target = ManagedTarget { content_type, suggested: content_type, game_id, importer, ..Default::default() };
    match content_type {
        InstallContentType::Mod => target.importer.clear(),
        InstallContentType::Fixer => {
            target.path = Some(fixes::service::managed_folder(&target.game_id));
            target.label = t!("backend.install.managed.independentFixerTitle", name = game_name(&target.game_id));
        }
        InstallContentType::GamePackageUpdate => {
            // The importer's own folder, also while another loader is the current one.
            let mods = settings::game_paths(&target.game_id).folder_mods.filter(|folder| folder.is_dir());
            match mods.and_then(|mods| package_root(&mods)) {
                Some(root) => {
                    let name = root.file_name().unwrap_or_default().to_string_lossy();
                    let folder = root.display();
                    target.label = t!("backend.install.managed.gamePackageTitle", fileName = name, packageRoot = folder);
                    target.path = Some(root);
                }
                None => target.error = Some(t!("backend.install.managed.validModsPathRequired")),
            }
        }
    }
    target
}

fn is_archive(file: &Path) -> bool {
    matches!(extension(file).as_str(), "zip" | "rar" | "7z" | "exe")
}

/// The target a file or folder suggests by its name, or nothing for an ordinary Mod.
pub fn scan(source: &Path) -> Option<ManagedTarget> {
    let inferred = infer_from_name(source, &settings::active_game_id());
    if inferred.content_type == InstallContentType::Mod {
        return None;
    }
    let data = fs::metadata(source).ok()?;
    if data.is_file() && !is_archive(source) {
        return None;
    }
    Some(describe_target(inferred.content_type, &inferred.game_id, &inferred.importer))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ManagedInstallRequest {
    pub source: PathBuf,
    pub content_type: InstallContentType,
    pub game_id: String,
    pub importer: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ManagedInstallResult {
    pub content_type: InstallContentType,
    pub game_id: String,
    pub importer: String,
    pub target_path: PathBuf,
    pub mod_name: String,
    /// The program of a repair tool.
    pub file_name: String,
    pub copied_files: usize,
}

impl ManagedInstallResult {
    /// What to tell the user.
    pub fn message(&self) -> String {
        match self.content_type {
            InstallContentType::Fixer => t!("mods.managedInstall.fixerUpdated", fileName = self.file_name),
            _ => t!("mods.managedInstall.gamePackageUpdated", copiedFiles = self.copied_files),
        }
    }
}

/// Installs a loader package or a repair program.
pub fn install(request: &ManagedInstallRequest) -> Result<ManagedInstallResult> {
    let source = paths::resolve(&request.source);
    ensure!(!request.source.as_os_str().is_empty(), t!("backend.install.managed.installSourceEmpty"));
    let shown = request.source.display();
    ensure!(source.exists(), t!("backend.install.managed.installSourceMissing", sourcePath = shown));
    let content_type = request.content_type;
    ensure!(content_type != InstallContentType::Mod, t!("backend.install.managed.modInstallFlowRequired"));
    if content_type == InstallContentType::Fixer {
        let game_id = target_game(&request.game_id, "");
        let fixer = fixes::service::install_managed(&source, &game_id)?;
        return Ok(ManagedInstallResult {
            content_type,
            game_id: fixer.game_id,
            target_path: fixer.folder,
            mod_name: fixer.name,
            file_name: fixer.file_name,
            copied_files: fixer.file_count,
            ..Default::default()
        });
    }
    let inferred = infer_from_name(&source, &request.game_id);
    let known = inferred.content_type == content_type;
    let importer = if known && request.importer.is_empty() { &inferred.importer } else { &request.importer };
    let target = describe_target(content_type, if known { &inferred.game_id } else { &request.game_id }, importer);
    let Some(root) = target.path else { bail!(target.error.unwrap_or_default()) };
    let copied = update_package(&source, &root)
        .map_err(|error| system::windows::describe_file_error(error, Some(&request.source), "managed-package-install"))?;
    let importer = if target.importer.is_empty() {
        root.file_name().unwrap_or_default().to_string_lossy().into_owned()
    } else {
        target.importer.clone()
    };
    Ok(ManagedInstallResult {
        content_type,
        game_id: target.game_id,
        mod_name: t!("backend.install.managed.gamePackageUpdate", importerName = importer),
        importer: target.importer,
        target_path: root,
        copied_files: copied,
        ..Default::default()
    })
}

/// A folder that is removed with its contents when the work is done.
struct Unpacked(PathBuf);

impl Drop for Unpacked {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn update_package(source: &Path, root: &Path) -> Result<usize> {
    if source.is_dir() {
        return copy_update(&update_source(source, root), root);
    }
    ensure!(is_archive(source), t!("backend.install.managed.unsupportedUpdateSource"));
    let unpacked = Unpacked(env::temp_dir().join(format!("qaqm-managed-update-{}", uuid::Uuid::new_v4())));
    let options = ExtractOptions { flatten: false, purpose: Purpose::Update, ..Default::default() };
    extract::extract(source, &unpacked.0, &options)?;
    system::files::assert_has_files(&unpacked.0, "Managed update package")?;
    copy_update(&update_source(&unpacked.0, root), root)
}

/// The folder inside a package that corresponds to the loader's: packages come with and without
/// one around their files.
fn update_source(source: &Path, root: &Path) -> PathBuf {
    let name = root.file_name().unwrap_or_default();
    if source.file_name().is_some_and(|own| own.eq_ignore_ascii_case(name)) {
        return source.into();
    }
    if source.join(name).is_dir() {
        return source.join(name);
    }
    let folders = fs::read_dir(source).into_iter().flatten().flatten().filter(|entry| entry.path().is_dir());
    if let [only] = folders.collect::<Vec<_>>().as_slice() {
        let own = only.file_name().to_string_lossy().to_lowercase();
        let part = matches!(own.as_str(), "core" | "shaderfixes" | "mods" | "resources" | "bin");
        let looks_right = ["Core", "ShaderFixes", "Mods", "d3dx.ini", "3DMigoto Loader.exe"]
            .iter()
            .any(|name| only.path().join(name).exists());
        if !part && looks_right {
            return only.path();
        }
    }
    source.into()
}

/// Lists the files of an update as relative paths, without the user's.
fn update_files(source: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut bytes = 0;
    for entry in walkdir::WalkDir::new(source) {
        let entry = entry?;
        let relative = entry.path().strip_prefix(source)?;
        if !entry.file_type().is_file() || touches_mods(relative) {
            continue;
        }
        bytes += entry.metadata()?.len();
        ensure!(files.len() < MOST_FILES && bytes <= MOST_BYTES, t!("backend.install.managed.updateContentTooLarge"));
        files.push(relative.to_path_buf());
    }
    ensure!(!files.is_empty(), t!("backend.install.managed.updateContentEmpty"));
    Ok(files)
}

/// The path without links. Missing folders at its end stay as they are.
fn real_path(path: &Path) -> Result<PathBuf> {
    for existing in path.ancestors() {
        if let Ok(real) = fs::canonicalize(existing) {
            let real = real.to_string_lossy().into_owned();
            let real = match real.strip_prefix(r"\\?\UNC\") {
                Some(share) => format!(r"\\{share}"),
                None => real.strip_prefix(r"\\?\").unwrap_or(&real).to_owned(),
            };
            return Ok(Path::new(&real).join(path.strip_prefix(existing)?));
        }
    }
    bail!(t!("backend.install.managed.unresolvedUpdateTarget", targetPath = path.display()))
}

fn copy_update(source: &Path, root: &Path) -> Result<usize> {
    let named_mods = source.file_name().is_some_and(|name| name.eq_ignore_ascii_case("mods"));
    ensure!(!named_mods, t!("backend.install.managed.modsSourceBlocked"));
    ensure!(!paths::same(source, root), t!("backend.install.managed.sourceEqualsTarget"));
    ensure!(root.is_dir(), t!("backend.install.managed.targetDirectoryMissing", targetRoot = root.display()));
    let files = update_files(source)?;
    let mods = root.join("Mods");
    let (real_root, real_mods) = (real_path(root)?, real_path(&mods)?);
    for relative in &files {
        let target = root.join(relative);
        let shown = relative.display();
        ensure!(!paths::is_inside(&target, &mods), t!("backend.install.managed.protectedModsWrite", relativePath = shown));
        // A link inside the loader's folder can lead elsewhere, also to the Mods.
        let real = real_path(&target)?;
        ensure!(
            paths::is_inside(&real, &real_root),
            t!("backend.install.managed.linkedDirectoryEscape", relativePath = shown)
        );
        ensure!(!paths::is_inside(&real, &real_mods), t!("backend.install.managed.linkedModsWrite", relativePath = shown));
        if let Some(folder) = target.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::copy(source.join(relative), &target)?;
    }
    info!("Updated {} with {} files", root.display(), files.len());
    Ok(files.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, files: &[&str]) {
        for file in files {
            let file = root.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, file.file_name().unwrap().to_string_lossy().as_bytes()).unwrap();
        }
    }

    #[test]
    fn an_update_replaces_the_loader_and_leaves_the_mods() {
        let folder = tempfile::tempdir().unwrap();
        let (root, source) = (folder.path().join("EFMI"), folder.path().join("download"));
        write(&root, &["Mods/安可/mod.ini", "d3dx_user.ini", "Core/old.ini"]);
        write(&source, &["EFMI-Package-1.5/Core/main.ini", "EFMI-Package-1.5/Mods/安可/mod.ini.new", "EFMI-Package-1.5/d3dx_user.ini"]);
        fs::write(root.join("d3dx_user.ini"), "mine").unwrap();
        assert_eq!(update_package(&source, &root).unwrap(), 1);
        assert!(root.join("Core/main.ini").exists() && root.join("Core/old.ini").exists());
        assert!(!root.join("Mods/安可/mod.ini.new").exists());
        assert_eq!(fs::read_to_string(root.join("d3dx_user.ini")).unwrap(), "mine");
        assert!(update_package(&root, &root).is_err());
        write(&source, &["only/Mods/x.ini"]);
        assert!(update_package(&source.join("only/Mods"), &root).is_err());
    }
}
