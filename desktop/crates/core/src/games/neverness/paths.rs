//! Neverness to Everness on disk. Each region has its own launcher in the installation folder, and the client sits
//! under `Client`, or under `fhd\Client` or `hd\Client` when the player chose another texture pack.

use std::{fs, sync::LazyLock, time::SystemTime};

use regex::Regex;

use crate::{
    games::installed_programs::{self, DRIVES},
    prelude::*,
};

pub const PROCESS: &str = "HTGame.exe";
pub(crate) const STEAM_APPS: [u32; 2] = [4508340, 4706890];
/// Region, launcher and the launcher's data folder.
const REGIONS: [(&str, &str, &str); 3] = [
    ("cn", "NTELauncher.exe", "NTE"),
    ("global", "NTEGlobalLauncher.exe", "NTEGlobal"),
    ("tw", "NTETWLauncher.exe", "NTETW"),
];
pub const LAUNCHERS: [&str; 3] = [REGIONS[0].1, REGIONS[1].1, REGIONS[2].1];
/// The launcher hands over to a program of its own that shows the window.
pub const LAUNCHER_PROCESSES: [&str; 7] = [
    LAUNCHERS[0],
    LAUNCHERS[1],
    LAUNCHERS[2],
    "NTEGame.exe",
    "NTEGlobal.exe",
    "NTEGlobalGame.exe",
    "NTETWGame.exe",
];
/// Programs of the official launcher that start the client. Run directly, they refuse or drop the login.
const INNER: [&str; 4] = ["HTGame.exe", "NTEGame.exe", "NTEGlobalGame.exe", "NTETWGame.exe"];
const CLIENTS: [&str; 3] = ["Client", r"fhd\Client", r"hd\Client"];
const HT: &str = r"WindowsNoEditor\HT";

/// The installed game. Fields are empty when nothing tells.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Client {
    pub root: PathBuf,
    pub region: String,
    pub version: String,
    pub paks: PathBuf,
    pub win64: PathBuf,
}

fn modified(file: &Path) -> SystemTime {
    fs::metadata(file).and_then(|data| data.modified()).unwrap_or(SystemTime::UNIX_EPOCH)
}

/// The client folder in use: the one updated last when an earlier texture pack was left behind.
fn client_folder(root: &Path) -> Option<PathBuf> {
    let clients = CLIENTS.map(|name| root.join(name)).into_iter().filter(|folder| folder.join(HT).exists());
    let updated = |folder: &PathBuf| modified(&folder.join(HT).join(r"Binaries\Win64").join(PROCESS));
    // The first one wins between equals.
    clients.rev().max_by_key(updated)
}

fn stem(launcher: &str) -> &str {
    launcher.trim_end_matches(".exe")
}

fn launcher_in(root: &Path) -> Option<PathBuf> {
    LAUNCHERS
        .iter()
        .flat_map(|name| [root.join(name), root.join(stem(name)).join(name)])
        .find(|file| file.exists())
}

fn is_named(path: &Path, name: &str) -> bool {
    path.file_name().is_some_and(|own| own.eq_ignore_ascii_case(name))
}

/// The installation folder for any file or folder in it.
fn find_root(file: &Path) -> Option<PathBuf> {
    let folders: Vec<&Path> = file.ancestors().take(10).collect();
    if let Some(client) = folders.iter().find(|folder| client_folder(folder).is_some()) {
        let pack = is_named(client, "fhd") || is_named(client, "hd");
        return if pack { client.parent() } else { Some(*client) }.map(Path::to_path_buf);
    }
    let launcher = folders.iter().find(|folder| launcher_in(folder).is_some())?;
    // The launcher may sit in a folder of its own.
    let own = LAUNCHERS.iter().any(|name| is_named(launcher, stem(name)));
    if own { launcher.parent() } else { Some(*launcher) }.map(Path::to_path_buf)
}

pub fn official_launcher(file: &Path) -> Option<PathBuf> {
    launcher_in(&find_root(&paths::resolve(file))?)
}

/// The game that a file of it belongs to, nothing when the client is not there.
pub fn describe(game: &Path) -> Option<Client> {
    static VERSION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)<ResVersion>\s*([^<\s]+)").expect("a valid expression"));
    let root = find_root(&paths::resolve(game))?;
    let client = client_folder(&root)?;
    let launcher = launcher_in(&root);
    let known = REGIONS.iter().find(|region| launcher.as_deref().is_some_and(|file| is_named(file, region.1)));
    let candidates: Vec<_> = REGIONS.iter().filter(|region| known.is_none_or(|known| known == *region)).collect();
    // Not written before the first update.
    let version = candidates.iter().find_map(|region| {
        let text = fs::read_to_string(root.join(region.2).join(r"UserData\Patcher\PatcherSDK\config.xml")).ok()?;
        Some(VERSION.captures(&text)?[1].to_owned())
    });
    Some(Client {
        region: known.map_or("", |region| region.0).into(),
        version: version.unwrap_or_default(),
        paks: client.join(HT).join(r"Content\Paks"),
        win64: client.join(HT).join(r"Binaries\Win64"),
        root,
    })
}

/// The file the manager records: the region's launcher, whichever file of the game was picked.
pub fn resolve_game_path(file: &Path) -> Option<PathBuf> {
    official_launcher(file).or_else(|| {
        let inner = INNER.iter().any(|name| is_named(file, name));
        (file.exists() && !inner).then(|| file.to_path_buf())
    })
}

pub fn game_path_candidates() -> Vec<PathBuf> {
    const NAMES: [&str; 6] = [
        "Neverness To Everness",
        r"Hotta\Neverness To Everness",
        r"Perfect World Games\Neverness To Everness",
        r"PWGame\Neverness To Everness",
        "NTE",
        "異環",
    ];
    let bases = DRIVES.iter().flat_map(|drive| [PathBuf::from(drive), Path::new(drive).join("Program Files")]);
    let roots = bases.flat_map(|base| NAMES.map(|name| base.join(name)));
    roots
        .chain(STEAM_APPS.into_iter().filter_map(|id| installed_programs::steam_folder(&id.to_string())))
        .flat_map(|root| LAUNCHERS.map(|name| [root.join(name), root.join(stem(name)).join(name)]))
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::test_files::write;
    use std::{fs::File, time::Duration};

    #[test]
    fn every_region_texture_pack_and_picked_file_leads_to_the_same_installation() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let launcher = write(root, "NTE/NTEGlobalLauncher.exe", "");
        let old = write(root, "NTE/Client/WindowsNoEditor/HT/Binaries/Win64/HTGame.exe", "");
        let exe = write(root, "NTE/fhd/Client/WindowsNoEditor/HT/Binaries/Win64/HTGame.exe", "");
        write(root, "NTE/NTEGlobal/UserData/Patcher/PatcherSDK/config.xml", "<a><ResVersion>1.6.6</ResVersion></a>");
        let past = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        File::options().write(true).open(&old).unwrap().set_modified(past).unwrap();
        for file in [&launcher, &exe, &root.join("NTE")] {
            assert_eq!(resolve_game_path(file).as_ref(), Some(&launcher));
        }
        let found = describe(&launcher).unwrap();
        assert_eq!((found.region.as_str(), found.version.as_str()), ("global", "1.6.6"));
        assert_eq!(found.win64, exe.parent().unwrap());

        // The Chinese launcher may sit in a folder of its own.
        let nested = write(root, "CN/NTELauncher/NTELauncher.exe", "");
        write(root, "CN/Client/WindowsNoEditor/HT/Content/Paks/a.pak", "");
        assert_eq!(describe(&nested).unwrap().root, root.join("CN"));
        assert_eq!(resolve_game_path(&root.join("missing/HTGame.exe")), None);
    }
}
