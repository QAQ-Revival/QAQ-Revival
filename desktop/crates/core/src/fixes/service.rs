//! Repair programs installed through the manager, and the ones the user points to.
//!
//! An installed program lies in `<profile>\fix\<game>\user`: each version in a folder of its own
//! below `runtimes`, and `active-fixer.json` naming the one in use, with `.bak` for the one before.

use std::{env, fs, sync::LazyLock};

use regex::Regex;

use super::independent_fixer::{FixerAnswer, FixerHost, IndependentFixer};
use crate::{
    archives::extract::{self, ExtractOptions, extension},
    characters::skins,
    dialogs,
    games::{definitions, settings},
    install::managed::{game_name, target_game},
    json_store,
    prelude::*,
    support::{collate, hash},
    system,
};

const MANIFEST: &str = "active-fixer.json";
const RUNTIMES: &str = "runtimes";
/// The rules of the Wuthering Waves program, which does nothing without them.
const RULES: &str = "config.json";
const MOST_FILES: usize = 10_000;
const MOST_BYTES: u64 = 1 << 30;
const SEARCH_DEPTH: usize = 6;

/// A repair program that was just installed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstalledFixer {
    pub game_id: String,
    pub folder: PathBuf,
    pub program: PathBuf,
    pub sha256: String,
    pub file_name: String,
    pub file_count: usize,
    /// The text for results: the game's name with what was installed.
    pub name: String,
}

/// `active-fixer.json`. Paths are relative to its folder.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Manifest {
    schema_version: u32,
    game_id: String,
    executable: String,
    runtime_root: String,
    original_name: String,
    sha256: String,
    config_version: String,
    config_sha256: String,
    installed_at: String,
    file_count: usize,
    total_bytes: u64,
}

/// Where the programs of a game are installed.
pub(crate) fn managed_folder(game_id: &str) -> PathBuf {
    paths::profile_dir().join("fix").join(game_id).join("user")
}

/// The game a request means. Fails for one the manager does not know.
fn requested_game(game_id: &str) -> Result<String> {
    let game_id = if game_id.trim().is_empty() { settings::active_game_id() } else { game_id.trim().to_owned() };
    let known = settings::game(&game_id).is_some() || definitions::builtin_game(&game_id).is_some();
    let shown = if game_id.is_empty() { t!("backend.fixes.service.emptyGame") } else { game_id.clone() };
    ensure!(known, t!("backend.fixes.service.invalidGame", gameId = shown));
    Ok(game_id)
}

fn needs_rules(game_id: &str) -> bool {
    game_id == definitions::WUTHERING_WAVES
}

/// Checks the rules of the Wuthering Waves program and returns their version.
fn rules_version(file: &Path) -> Result<String> {
    let rules: Value = json_store::read_text(file)
        .and_then(|text| Ok(serde_json::from_str(&text)?))
        .map_err(|error| Error::msg(t!("backend.fixes.service.invalidConfig", reason = format!("{error:#}"))))?;
    let version = rules["version"]["current_version"].as_str().unwrap_or_default().trim();
    ensure!(!version.is_empty(), t!("backend.fixes.service.configVersionMissing"));
    for key in ["start_processing", "process_file_start", "no_need_fix"] {
        let text = rules["lang"][key]["zh"].as_str().unwrap_or_default();
        ensure!(!text.trim().is_empty(), t!("backend.fixes.service.configLogMissing", key = key));
    }
    let characters = rules["characters"].as_object().map_or(0, Map::len);
    ensure!(characters > 0, t!("backend.fixes.service.configRulesMissing"));
    Ok(version.to_owned())
}

/// An installed program that is complete and unchanged.
struct Active {
    /// The file it was read from: the manifest or its backup.
    source: PathBuf,
    manifest: Manifest,
    program: PathBuf,
}

/// The installed program: the one of the manifest, or the one before when that is damaged.
fn active(folder: &Path, game_id: &str) -> Option<Active> {
    let read = |source: PathBuf| -> Result<Option<Active>> {
        if !source.exists() {
            return Ok(None);
        }
        let manifest: Manifest = json_store::read(&source)?;
        ensure!(manifest.schema_version == 1, "unknown manifest");
        let program = paths::resolve(folder.join(&manifest.executable));
        let runtime = match manifest.runtime_root.as_str() {
            "" => program.parent().unwrap_or(folder).to_path_buf(),
            root => paths::resolve(folder.join(root)),
        };
        let own = |path: &Path| paths::is_inside(path, folder) && !paths::same(path, folder);
        ensure!(own(&program) && own(&runtime) && runtime.is_dir(), "its program is missing or lies elsewhere");
        ensure!(hash::sha256_file(&program)?.eq_ignore_ascii_case(&manifest.sha256), "its program was changed");
        if needs_rules(game_id) {
            let rules = runtime.join(RULES);
            ensure!(hash::sha256_file(&rules)?.eq_ignore_ascii_case(&manifest.config_sha256), "its rules were changed");
            rules_version(&rules)?;
        }
        Ok(Some(Active { source, manifest, program }))
    };
    [folder.join(MANIFEST), folder.join(format!("{MANIFEST}.bak"))].into_iter().find_map(|source| {
        read(source.clone()).unwrap_or_else(|error| {
            warn!("the repair program of {} is not used: {error:#}", source.display());
            None
        })
    })
}

/// Every EXE a few levels deep, with its depth.
fn programs(root: &Path) -> Vec<(PathBuf, usize)> {
    let entries = walkdir::WalkDir::new(root).max_depth(SEARCH_DEPTH).into_iter().flatten();
    entries
        .filter(|entry| entry.file_type().is_file() && extension(entry.path()) == "exe")
        .map(|entry| (entry.path().to_path_buf(), entry.depth() - 1))
        .collect()
}

/// Picks the repair program of a package. Two that fit equally well are not guessed between.
fn choose_program(root: &Path, source_name: &str) -> Result<PathBuf> {
    static REPAIR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|[\s._-])fix(?:er|tool)?(?:$|[\s._-])|修复").unwrap());
    let source_name = source_name.to_lowercase();
    let mut candidates: Vec<(i64, PathBuf)> = programs(root)
        .into_iter()
        .map(|(file, depth)| {
            let name = file.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
            let mut score = -4 * depth as i64;
            if REPAIR.is_match(&name) {
                score += 100;
            }
            if ["unins", "uninstall", "setup", "update", "crash"].iter().any(|other| name.starts_with(other)) {
                score -= 200;
            }
            if !source_name.is_empty() && (source_name.contains(&name) || name.contains(&source_name)) {
                score += 20;
            }
            (score, file)
        })
        .collect();
    candidates.sort_by(|(left, left_file), (right, right_file)| {
        right.cmp(left).then_with(|| collate::compare(&left_file.to_string_lossy(), &right_file.to_string_lossy()))
    });
    let best = candidates.first().map(|(score, _)| *score);
    let equal = candidates.iter().filter(|(score, _)| Some(*score) == best).count();
    ensure!(equal < 2, t!("backend.fixes.service.ambiguousExecutables"));
    let Some((_, file)) = candidates.into_iter().next() else { bail!(t!("backend.fixes.service.executableMissing")) };
    Ok(file)
}

/// The folder to copy: the program's own, or for Wuthering Waves the nearest one with the rules.
fn runtime_root(program: &Path, package: &Path, game_id: &str) -> Result<PathBuf> {
    let folder = program.parent().unwrap_or(package);
    if !needs_rules(game_id) {
        return Ok(folder.into());
    }
    for folder in folder.ancestors().take_while(|folder| paths::is_inside(folder, package)) {
        if folder.join(RULES).is_file() {
            rules_version(&folder.join(RULES))?;
            return Ok(folder.into());
        }
    }
    bail!(t!("backend.fixes.service.wuwaConfigMissing"))
}

/// Files to copy as relative paths, and their size. Settings of the previous user stay behind.
fn runtime_files(root: &Path) -> Result<(Vec<PathBuf>, u64)> {
    let (mut files, mut bytes) = (Vec::new(), 0);
    for entry in walkdir::WalkDir::new(root) {
        let entry = entry?;
        if !entry.file_type().is_file() || entry.file_name().eq_ignore_ascii_case("settings.json") {
            continue;
        }
        bytes += entry.metadata()?.len();
        ensure!(files.len() < MOST_FILES && bytes <= MOST_BYTES, t!("backend.fixes.service.runtimeTooLarge"));
        files.push(entry.path().strip_prefix(root)?.to_path_buf());
    }
    Ok((files, bytes))
}

/// A package to install from. The temporary copy of a file is removed afterwards.
struct Package {
    root: PathBuf,
    temporary: bool,
}

impl Drop for Package {
    fn drop(&mut self) {
        if self.temporary {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

impl Package {
    fn open(source: &Path) -> Result<Self> {
        if fs::metadata(source).with_context(|| source.display().to_string())?.is_dir() {
            return Ok(Self { root: source.into(), temporary: false });
        }
        let root = env::temp_dir().join(format!("qaqm-fixer-install-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root)?;
        let package = Self { root, temporary: true };
        match extension(source).as_str() {
            "exe" => copy_program(source, &package.root)?,
            "zip" | "rar" | "7z" => extract::extract(source, &package.root, &ExtractOptions::default())?,
            _ => bail!(t!("backend.fixes.service.unsupportedSourceType")),
        }
        system::files::assert_has_files(&package.root, "Fixer package")?;
        Ok(package)
    }
}

/// A single EXE comes with the files repair programs are known to keep beside themselves, not
/// with everything in the folder it was downloaded to.
fn copy_program(program: &Path, target: &Path) -> Result<()> {
    const FILES: [&str; 4] = ["config.json", "translations.json", "language.json", "lang.json"];
    const FOLDERS: [&str; 2] = ["lang", "locales"];
    fs::copy(program, target.join(program.file_name().unwrap_or_default()))?;
    for entry in fs::read_dir(program.parent().unwrap_or(Path::new("")))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let kind = entry.file_type()?;
        if kind.is_file() && FILES.contains(&name.as_str()) {
            fs::copy(entry.path(), target.join(entry.file_name()))?;
        } else if kind.is_dir() && FOLDERS.contains(&name.as_str()) {
            system::files::copy_directory_recursive(&entry.path(), &target.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// Puts a manifest in place and keeps the one before as its backup.
fn replace_manifest(folder: &Path, game_id: &str, manifest: &Manifest) -> Result<()> {
    let write = |file: &Path, manifest: &Manifest| -> Result<()> {
        Ok(fs::write(file, serde_json::to_string_pretty(manifest)? + "\n")?)
    };
    let (current, backup) = (folder.join(MANIFEST), folder.join(format!("{MANIFEST}.bak")));
    // The backup is in use while the manifest is damaged. It must not be lost to a damaged one.
    if let Some(active) = active(folder, game_id).filter(|active| active.source != current) {
        write(&current, &active.manifest)?;
    }
    let new = folder.join(format!("{MANIFEST}.tmp"));
    write(&new, manifest)?;
    if current.exists() {
        fs::rename(&current, &backup)?;
    }
    if let Err(error) = fs::rename(&new, &current) {
        let _ = fs::rename(&backup, &current);
        let _ = fs::remove_file(&new);
        return Err(error.into());
    }
    Ok(())
}

/// Copies a repair program from a folder, an archive or an EXE below the user's settings and
/// makes it the one in use. The previous one stays when anything goes wrong.
pub fn install_managed(source: &Path, game_id: &str) -> Result<InstalledFixer> {
    let game_id = target_game(game_id, "");
    skins::assert_safe_path_segment(&game_id, &t!("backend.validation.gameId"))?;
    install_into(&managed_folder(&game_id), source, &game_id)
}

fn install_into(folder: &Path, source: &Path, game_id: &str) -> Result<InstalledFixer> {
    let source = paths::resolve(source);
    let source_name = if source.is_dir() { source.file_name() } else { source.file_stem() };
    let source_name = source_name.unwrap_or_default().to_string_lossy().into_owned();
    let package = Package::open(&source)?;
    let program = choose_program(&package.root, &source_name)?;
    let root = runtime_root(&program, &package.root, game_id)?;
    let (files, total_bytes) = runtime_files(&root)?;
    let sha256 = hash::sha256_file(&program)?;
    let version = format!("{}-{:x}", &sha256[..16], chrono::Utc::now().timestamp_millis());
    let runtime = folder.join(RUNTIMES).join(&version);
    let program_name = program.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let relative_program = program.strip_prefix(&root)?;
    let mut replaced = false;
    let mut install = || -> Result<InstalledFixer> {
        for file in &files {
            let target = runtime.join(file);
            if let Some(folder) = target.parent() {
                fs::create_dir_all(folder)?;
            }
            fs::copy(root.join(file), target)?;
        }
        let installed = runtime.join(relative_program);
        ensure!(
            hash::sha256_file(&installed).is_ok_and(|copied| copied == sha256),
            t!("backend.fixes.service.executableChecksumFailed")
        );
        let mut manifest = Manifest {
            schema_version: 1,
            game_id: game_id.into(),
            executable: format!("{RUNTIMES}\\{version}\\{}", relative_program.display()),
            runtime_root: format!("{RUNTIMES}\\{version}"),
            original_name: program_name.clone(),
            sha256: sha256.clone(),
            installed_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            file_count: files.len(),
            total_bytes,
            ..Default::default()
        };
        if needs_rules(game_id) {
            let rules = runtime.join(RULES);
            manifest.config_version = rules_version(&rules)?;
            manifest.config_sha256 = hash::sha256_file(&rules)?;
            let same = manifest.config_sha256 == hash::sha256_file(root.join(RULES))?;
            ensure!(same, t!("backend.fixes.service.configChecksumFailed"));
        }
        replace_manifest(folder, game_id, &manifest)?;
        replaced = true;
        let active = active(folder, game_id).filter(|active| paths::same(&active.program, &installed));
        ensure!(active.is_some(), t!("backend.fixes.service.activeVersionInvalid"));
        Ok(InstalledFixer {
            game_id: game_id.into(),
            folder: runtime.clone(),
            program: installed,
            sha256: sha256.clone(),
            file_name: program_name.clone(),
            file_count: files.len(),
            name: t!("backend.fixes.service.managedFixerName", gameName = game_name(game_id)),
        })
    };
    let result = install();
    match &result {
        Ok(installed) => info!("Installed the repair program {} for {game_id}", installed.program.display()),
        Err(_) => {
            if replaced {
                let _ = fs::remove_file(folder.join(MANIFEST));
                let _ = fs::rename(folder.join(format!("{MANIFEST}.bak")), folder.join(MANIFEST));
            }
            let _ = fs::remove_dir_all(&runtime);
        }
    }
    result
}

/// The program installed through the manager, or the override of older versions.
fn installed(game_id: &str) -> Option<PathBuf> {
    if let Some(active) = active(&managed_folder(game_id), game_id) {
        return Some(active.program);
    }
    let folder = paths::profile_dir().join("fix").join(game_id);
    let program = folder.join("_override.exe");
    (program.exists() && (!needs_rules(game_id) || folder.join(RULES).exists())).then_some(program)
}

const SAVED_PATHS: &str = "independentFixerPaths";

struct Desktop;

impl FixerHost for Desktop {
    fn saved_path(&self, game_id: &str) -> Option<PathBuf> {
        let path = config::read(|config| config.value(SAVED_PATHS)[game_id].as_str().map(PathBuf::from));
        path.filter(|path| !path.as_os_str().is_empty())
    }

    fn save_path(&self, game_id: &str, program: &Path) -> Result<()> {
        config::update(|config| {
            let mut saved: Map<String, Value> = config.get(SAVED_PATHS);
            saved.insert(game_id.into(), program.to_string_lossy().into());
            config.set(SAVED_PATHS, saved);
            Ok(())
        })
        .with_context(|| t!("backend.fixes.service.savePathFailed"))
    }

    fn installed(&self, game_id: &str) -> Option<PathBuf> {
        installed(game_id)
    }

    fn choose(&self, game_id: &str) -> Option<PathBuf> {
        let game = game_name(game_id);
        let (select, fixer) =
            (t!("backend.fixes.service.selectPrefix"), t!("backend.fixes.service.independentFixerSuffix"));
        dialogs::pick_file(&dialogs::PickOptions {
            title: format!("{select}{game}{fixer}"),
            filters: vec![dialogs::FileFilter {
                name: t!("backend.fixes.service.executableFilter"),
                extensions: vec!["exe".into()],
            }],
            ..Default::default()
        })
    }

    fn launch(&self, program: &Path, folder: &Path) -> Result<()> {
        system::launch::start(program, folder, &[] as &[&str])
    }
}

static FIXER: IndependentFixer<Desktop> = IndependentFixer::new(Desktop);

/// The program the game's Mods are repaired with. The game in use when `game_id` is empty.
pub fn program(game_id: &str) -> Result<Option<PathBuf>> {
    Ok(FIXER.resolve(&requested_game(game_id)?))
}

pub fn open(game_id: &str) -> FixerAnswer {
    FIXER.open(&requested_game(game_id)?)
}

pub fn select(game_id: &str) -> FixerAnswer {
    FIXER.select(&requested_game(game_id)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(folder: &Path, files: &[(&str, &str)]) {
        for (name, contents) in files {
            let file = folder.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, contents).unwrap();
        }
    }

    const RULES_TEXT: &str = r#"{"version":{"current_version":"3.0"},"characters":{"安可":{}},"lang":{
        "start_processing":{"zh":"a"},"process_file_start":{"zh":"b"},"no_need_fix":{"zh":"c"}}}"#;

    #[test]
    fn a_program_is_installed_with_its_rules_and_the_last_good_one_stays() {
        let root = tempfile::tempdir().unwrap();
        let (folder, source) = (root.path().join("user"), root.path().join("WuWa Fixer 3"));
        write(&source, &[
            ("config.json", RULES_TEXT),
            ("settings.json", "private"),
            ("bin/wuwa_fixer.exe", "first"),
            ("bin/uninstall.exe", "other"),
        ]);
        let game = definitions::WUTHERING_WAVES;
        let first = install_into(&folder, &source, game).unwrap();
        assert_eq!((first.file_name.as_str(), first.file_count), ("wuwa_fixer.exe", 3));
        assert!(!first.folder.join("settings.json").exists());
        assert_eq!(active(&folder, game).unwrap().manifest.config_version, "3.0");

        fs::write(source.join("bin/wuwa_fixer.exe"), "second").unwrap();
        let second = install_into(&folder, &source, game).unwrap();
        assert_eq!(active(&folder, game).unwrap().program, second.program);
        // Damaged files are not started; the version before takes over.
        fs::write(&second.program, "changed").unwrap();
        assert_eq!(active(&folder, game).unwrap().program, first.program);

        fs::write(source.join("config.json"), "{}").unwrap();
        assert!(install_into(&folder, &source, game).is_err());
        assert_eq!(active(&folder, game).unwrap().program, first.program);
        // Installing over a damaged manifest keeps the good one as the way back.
        fs::write(source.join("config.json"), RULES_TEXT).unwrap();
        let third = install_into(&folder, &source, game).unwrap();
        fs::remove_file(&third.program).unwrap();
        assert_eq!(active(&folder, game).unwrap().program, first.program);
    }

    #[test]
    fn a_package_with_two_equal_programs_is_refused() {
        let root = tempfile::tempdir().unwrap();
        write(root.path(), &[("a.exe", ""), ("b.exe", "")]);
        assert!(choose_program(root.path(), "xyz").is_err());
        assert_eq!(choose_program(root.path(), "a tool").unwrap(), root.path().join("a.exe"));
        write(root.path(), &[("deep/ZZZ 修复 v2.exe", "")]);
        assert_eq!(choose_program(root.path(), "xyz").unwrap(), root.path().join("deep/ZZZ 修复 v2.exe"));
        assert!(choose_program(&root.path().join("empty"), "").is_err());
    }
}
