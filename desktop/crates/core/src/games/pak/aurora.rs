//! Aurora, the loader Pak Mods run on. QAQR downloads the complete official portable archive on
//! request. The launcher and its engine stay together and neither ships with QAQR.

use std::{
    env, fs,
    io::{self, BufReader, Read},
};

use crate::{
    characters::skins::is_safe_path_segment,
    games::{
        genshin::diagnostics::is_x64_program, installed_programs, neverness, running_programs, silver_palace,
        update_versions,
    },
    install::{
        external::{AURORA, Staging, newer},
        mi_forks::ensure_plain,
    },
    json_store,
    net::{self, DownloadOptions},
    prelude::*,
    support::jobs::{self, JobProgress, JobSpec},
    system::windows::file_version,
    task::Solo,
};

pub const PAGE: &str = "https://github.com/Daturaxoxo/Aurora/releases/latest";
pub const EXECUTABLE: &str = "Aurora.exe";

/// Both games share the same quick-start settings and the same managed copy.
pub(super) static OPERATION: Solo = Solo::new();

fn root() -> PathBuf {
    paths::data_root().join("Aurora")
}

pub(super) fn managed() -> PathBuf {
    root().join("portable").join(EXECUTABLE)
}

pub fn find() -> Option<PathBuf> {
    let file = managed();
    if file.is_file() {
        return Some(file);
    }
    installed_programs::install_folder("Aurora").map(|folder| folder.join(EXECUTABLE)).filter(|file| file.is_file())
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
}

/// The 2.4.1 launcher still has 2.0.0 in its Windows resources.
fn manifest_version(file: &Path) -> Option<String> {
    let manifest: Manifest = json_store::read(&file.with_file_name("manifest.json")).ok()?;
    update_versions::version(manifest.version.trim_start_matches('v')).map(str::to_owned)
}

pub(super) fn version(file: &Path) -> Option<String> {
    if !file.file_name()?.eq_ignore_ascii_case(EXECUTABLE) || !file.is_file() {
        return None;
    }
    manifest_version(file).or_else(|| file_version(file).filter(|v| v.numbers != [0; 4]).map(|v| v.text()))
}

fn invalid() -> Error {
    Error::msg(t!("desktop.packages.invalidAurora"))
}

fn unpack(archive: &Path, folder: &Path, version: &str, cancel: &CancelToken) -> Result<()> {
    let mut zip = zip::ZipArchive::new(BufReader::new(fs::File::open(archive)?))?;
    ensure!(zip.len() <= 4096, invalid());
    let mut left = 512_u64 << 20;
    for index in 0..zip.len() {
        cancel.check()?;
        let entry = zip.by_index(index)?;
        let name = entry.name().replace('\\', "/");
        let parts = name.strip_suffix('/').unwrap_or(&name).split('/');
        ensure!(!entry.is_symlink() && parts.into_iter().all(|p| p == p.trim() && is_safe_path_segment(p)), invalid());
        let path = folder.join(name);
        if entry.is_dir() {
            fs::create_dir_all(path)?;
            continue;
        }
        let size = entry.size();
        left = left.checked_sub(size).ok_or_else(invalid)?;
        fs::create_dir_all(path.parent().ok_or_else(invalid)?)?;
        let mut destination = fs::File::create_new(path)?;
        ensure!(io::copy(&mut entry.take(size + 1), &mut destination)? == size, invalid());
    }
    let program = folder.join(EXECUTABLE);
    ensure!(manifest_version(&program).as_deref() == Some(version) && is_x64_program(&program), invalid());
    Ok(())
}

fn idle() -> Result<()> {
    let names = [EXECUTABLE, neverness::paths::PROCESS, silver_palace::paths::PROCESS];
    ensure!(running_programs::running_programs(&names)?.is_empty(), t!("desktop.packages.closeAurora"));
    Ok(())
}

/// Only replace QAQR's folder, never a separately installed or hand-picked launcher.
pub(super) fn install(current: Option<&Path>) -> Result<()> {
    idle()?;
    let release = AURORA.check(false)?;
    let target = managed();
    let directory = target.parent().ok_or_else(invalid)?;
    ensure_plain(directory)?;
    for installed in current.and_then(version).into_iter().chain(version(&target)) {
        ensure!(!newer(&installed, &release.version), t!("desktop.packages.newer"));
    }
    let staging = Staging::new(directory)?;
    let archive = staging.0.join("AuroraPortable.zip");
    let incoming = staging.0.join("new");
    let cancel = CancelToken::new();
    let job = JobSpec::new("component-update", "downloads.jobs.kinds.componentUpdate")
        .value("name", "Aurora")
        .value("version", &release.version)
        .cancel(&cancel);
    jobs::track(job, |job| {
        let options = DownloadOptions::default().limit(256 << 20).sha256(&release.sha256);
        net::download_to_file(
            &release.url,
            &archive,
            options,
            |done, total| {
                job.progress(
                    JobProgress::phase("downloads.jobs.phases.download").of(done, total.unwrap_or_default()).bytes(),
                );
            },
            &cancel,
        )?;
        job.progress(JobProgress::phase("downloads.jobs.phases.install"));
        unpack(&archive, &incoming, &release.version, &cancel)?;
        idle()?;
        cancel.check()?;
        // Keep the previous folder outside staging until the new one is in place.
        let backup = crate::system::files::temporary_beside(directory, "previous");
        let previous = directory.exists();
        if previous {
            ensure!(target.is_file() && manifest_version(&target).is_some(), invalid());
            fs::rename(directory, &backup)?;
        }
        if let Err(error) = fs::rename(&incoming, directory) {
            if previous {
                fs::rename(&backup, directory).with_context(|| backup.display().to_string())?;
            }
            return Err(error.into());
        }
        if previous {
            let _ = fs::remove_dir_all(backup);
        }
        Ok(())
    })
}

/// Makes Aurora's quick start run a game. That start opens no window; it runs the game Aurora has selected, from the
/// folder it has on record, so both are set beforehand. Nothing else in its settings changes, and it need never have
/// been opened. Not to be called while Aurora runs: it keeps its settings in memory.
///
/// `game` is what Aurora calls the game.
pub fn select_game(game: &str, root: &Path) -> Result<()> {
    select_game_in(Path::new(&env::var_os("APPDATA").unwrap_or_default()), game, root)
}

fn select_game_in(app_data: &Path, game: &str, root: &Path) -> Result<()> {
    let file = app_data.join(r"Aurora\UserData\config.json");
    // A file that is there but cannot be read holds the player's settings.
    let mut config = match std::fs::read_to_string(&file) {
        Ok(text) => serde_json::from_str::<Map<String, Value>>(&text).with_context(|| file.display().to_string())?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Map::new(),
        Err(error) => return Err(error).with_context(|| file.display().to_string()),
    };
    let object = |value: Option<Value>| match value {
        Some(Value::Object(fields)) => fields,
        _ => Map::new(),
    };
    let mut games = object(config.get("games").cloned());
    let mut profile = object(games.get(game).cloned());
    let path = Value::from(root.to_string_lossy());
    if config.get("selected_game").and_then(Value::as_str) == Some(game) && profile.get("game_path") == Some(&path) {
        return Ok(());
    }
    profile.insert("game_path".into(), path);
    games.insert(game.into(), profile.into());
    config.insert("selected_game".into(), game.into());
    config.insert("games".into(), games.into());
    json_store::write_pretty(&file, &config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_a_complete_portable_archive_of_the_announced_version_is_accepted() {
        use std::io::Write;
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("release.zip");
        let build = |path: &str| {
            let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("manifest.json", options).unwrap();
            zip.write_all(br#"{"version":"v2.4.1"}"#).unwrap();
            zip.start_file(path, options).unwrap();
            zip.write_all(&crate::games::genshin::diagnostics::tests::library("Aurora")).unwrap();
            zip.finish().unwrap();
        };
        let extract = |name: &str, version| unpack(&archive, &folder.path().join(name), version, &CancelToken::new());
        build(EXECUTABLE);
        extract("ok", "2.4.1").unwrap();
        assert!(extract("wrong", "2.4.2").is_err());
        build("../Aurora.exe");
        assert!(extract("bad", "2.4.1").is_err());
        assert!(!folder.path().join(EXECUTABLE).exists());
    }

    #[test]
    fn aurora_is_given_the_game_without_losing_any_other_setting() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(r"Aurora\UserData\config.json");
        select_game_in(folder.path(), "sp", Path::new("D:/SP")).unwrap();
        assert_eq!(json_store::read::<Value>(&file).unwrap()["selected_game"], "sp");

        let theirs = json!({ "theme": "light", "selected_game": "nte",
            "games": { "nte": { "game_path": "N" }, "sp": { "engine_method": 2 } } });
        fs::write(&file, theirs.to_string()).unwrap();
        select_game_in(folder.path(), "sp", Path::new("D:/SP")).unwrap();
        assert_eq!(
            json_store::read::<Value>(&file).unwrap(),
            json!({ "theme": "light", "selected_game": "sp",
                "games": { "nte": { "game_path": "N" }, "sp": { "engine_method": 2, "game_path": "D:/SP" } } })
        );

        fs::write(&file, "{broken").unwrap();
        assert!(select_game_in(folder.path(), "sp", Path::new("D:/SP")).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "{broken");
    }
}
