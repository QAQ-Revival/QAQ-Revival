//! Silver Palace on disk. The launcher keeps the game in a folder of its own beside itself:
//! `<launcher>\Silver Palace\SilverPalaceClient.exe`, with the client proper under `SilverPalace\`.

use std::{fs, sync::LazyLock};

use regex::Regex;

use crate::{
    games::installed_programs::{self, DRIVES},
    prelude::*,
};

pub const EXECUTABLE: &str = "SilverPalaceClient.exe";
pub const PROCESS: &str = "SilverPalaceClient-Win64-Shipping.exe";
const GAME_FOLDERS: [&str; 3] = ["Silver Palace", "Silver Palace BiliBili", "Silver Palace Epic"];
/// The folders of the launchers, and the names of their uninstall entries.
pub const LAUNCHERS: [&str; 3] = ["SilverPalaceLauncherCN", "SilverPalaceLauncherGlobal", "SilverPalaceLauncherBilibili"];
pub const LAUNCHER_PROCESSES: [&str; 3] =
    ["SilverPalaceLauncherCN.exe", "SilverPalaceLauncherGlobal.exe", "SilverPalaceLauncherBilibili.exe"];

/// The installed game. `region` and `version` are empty when nothing tells.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Client {
    pub root: PathBuf,
    pub region: String,
    pub version: String,
    pub paks: PathBuf,
}

fn holds_game(folder: &Path) -> bool {
    folder.join(r"SilverPalace\Content\Paks").is_dir()
}

/// The game's folder for any file or folder in it, or for the launcher beside it.
fn find_root(file: &Path) -> Option<PathBuf> {
    paths::resolve(file).ancestors().take(6).find_map(|folder| {
        if holds_game(folder) {
            return Some(folder.to_path_buf());
        }
        let places = GAME_FOLDERS.iter().flat_map(|name| [folder.join(name), folder.join("Game").join(name)]);
        places.into_iter().find(|place| holds_game(place))
    })
}

fn region(root: &Path) -> &'static str {
    static RECORDED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)LaunchRegion\s*=\s*(\S+)").expect("a valid expression"));
    if root.file_name().is_some_and(|name| name.to_string_lossy().to_lowercase().contains("bilibili")) {
        return "bilibili";
    }
    let text = fs::read_to_string(root.join(r"SilverPalace\Saved\Env\LaunchEnv.ini")).unwrap_or_default();
    match RECORDED.captures(&text) {
        Some(found) if found[1].to_lowercase().starts_with("cn") => "cn",
        Some(_) => "global",
        None => "",
    }
}

/// The game that a file of it belongs to.
pub fn describe(game: &Path) -> Option<Client> {
    static VERSION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)version\s*:\s*(\S+)").expect("a valid expression"));
    let root = find_root(game)?;
    let paks = root.join(r"SilverPalace\Content\Paks");
    let text = fs::read_to_string(paks.join("version.txt")).unwrap_or_default();
    let version = VERSION.captures(&text).map(|found| found[1].to_owned()).unwrap_or_default();
    Some(Client { region: region(&root).into(), version, paks, root })
}

/// The file the manager records for the game, whichever file of it the user picked.
pub fn resolve_game_path(file: &Path) -> Option<PathBuf> {
    find_root(file).map(|root| root.join(EXECUTABLE)).filter(|file| file.exists())
}

pub fn game_path_candidates() -> Vec<PathBuf> {
    let recorded = LAUNCHERS.iter().filter_map(|name| installed_programs::install_folder(name));
    let bases = DRIVES.iter().flat_map(|drive| [PathBuf::from(drive), Path::new(drive).join("Program Files")]);
    let usual = bases.flat_map(|base| LAUNCHERS.map(|name| base.join(name)));
    candidates_in(recorded.chain(usual))
}

fn candidates_in(launchers: impl Iterator<Item = PathBuf>) -> Vec<PathBuf> {
    let bases = launchers.flat_map(|folder| [folder.join("Game"), folder].into_iter().rev());
    bases.flat_map(|base| GAME_FOLDERS.map(|name| base.join(name).join(EXECUTABLE))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::pak::deployment::tests::write;

    #[test]
    fn the_launcher_the_client_and_the_folder_all_name_the_game() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let launcher = write(root, "SilverPalaceLauncherCN/Launcher.exe", "");
        let game = write(root, "SilverPalaceLauncherCN/Silver Palace/SilverPalaceClient.exe", "");
        let inside = "SilverPalaceLauncherCN/Silver Palace/SilverPalace";
        let client = write(root, &format!("{inside}/Binaries/Win64/{PROCESS}"), "");
        write(root, &format!("{inside}/Content/Paks/version.txt"), "version: 1.0.0.0");
        write(root, &format!("{inside}/Saved/Env/LaunchEnv.ini"), "[Env]\nLaunchRegion=cn_release");
        for file in [&launcher, &client, &game] {
            assert_eq!(resolve_game_path(file).as_ref(), Some(&game));
        }
        let found = describe(&game).unwrap();
        assert_eq!((found.region.as_str(), found.version.as_str()), ("cn", "1.0.0.0"));
        assert!(candidates_in([root.join("SilverPalaceLauncherCN")].into_iter()).contains(&game));
    }
}
