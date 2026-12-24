//! The launchers of the games' publishers.

use std::{cmp::Ordering, env, fs};

use super::{
    definitions::{
        ARKNIGHTS, AZUR_PROMILIA, ENDFIELD, GENSHIN_IMPACT, NEVERNESS, SILVER_PALACE, STAR_RAIL, WUTHERING_WAVES,
        ZENLESS_ZONE_ZERO,
    },
    installed_programs::{self, DRIVES},
    neverness, promilia,
};
use crate::{
    prelude::*,
    system::registry::{Hive, Key},
};

/// Client folders under `<launcher>\games`: the builds for China and for elsewhere.
const ENDFIELD_GAME_FOLDERS: [&str; 2] = ["Arknights Endfield", "EndField Game"];
const ENDFIELD_STEAM_APP: &str = "4732690";

/// The usual folders of a game's launcher. China's (Hypergryph Launcher) and the global one (GRYPHLINK) differ.
fn launcher_folders(game_id: &str) -> &'static [&'static str] {
    match game_id {
        GENSHIN_IMPACT | ZENLESS_ZONE_ZERO | STAR_RAIL => &["miHoYo Launcher", "HoYoPlay"],
        ARKNIGHTS => &["Hypergryph Launcher"],
        ENDFIELD => &["Hypergryph Launcher", "GRYPHLINK"],
        WUTHERING_WAVES => &["Wuthering Waves", r"Kuro Games\Wuthering Waves", r"KRInstall\Wuthering Waves"],
        NEVERNESS => {
            &["Neverness To Everness", r"Hotta\Neverness To Everness", r"Perfect World Games\Neverness To Everness"]
        }
        SILVER_PALACE => &["SilverPalaceLauncherCN", "SilverPalaceLauncherGlobal", "SilverPalaceLauncherBilibili"],
        _ => &[],
    }
}

/// The programs a game's launcher may be.
fn launcher_names(game_id: &str) -> &'static [&'static str] {
    match game_id {
        NEVERNESS => &neverness::paths::LAUNCHERS,
        AZUR_PROMILIA => &promilia::paths::LAUNCHERS,
        GENSHIN_IMPACT | ZENLESS_ZONE_ZERO | STAR_RAIL => &["launcher.exe", "HoYoPlay.exe"],
        _ => &["launcher.exe"],
    }
}

/// Where the launchers recorded themselves: `install_path` anywhere under `HKCU\Software\<vendor>\Launcher`.
fn recorded_folders(game_id: &str) -> Vec<PathBuf> {
    fn collect(key: &Key, found: &mut Vec<PathBuf>) {
        found.extend(key.path("install_path"));
        for child in key.children() {
            if let Some(child) = key.child(&child) {
                collect(&child, found);
            }
        }
    }
    let vendors: &[&str] = match game_id {
        ARKNIGHTS => &["Hypergryph"],
        ENDFIELD => &["Hypergryph", "GRYPHLINK"],
        _ => &[],
    };
    let mut found = Vec::new();
    for vendor in vendors {
        if let Some(key) = Key::open(Hive::CurrentUser, &format!(r"Software\{vendor}\Launcher")) {
            collect(&key, &mut found);
        }
    }
    found
}

fn default_roots(game_path: Option<&Path>) -> Vec<PathBuf> {
    let drive = game_path.and_then(|path| path.ancestors().last()).map(Path::to_path_buf);
    let programs = ["ProgramFiles", "ProgramFiles(x86)"].into_iter().filter_map(env::var_os).map(PathBuf::from);
    let mut roots: Vec<PathBuf> = Vec::new();
    for root in drive.into_iter().chain(programs).chain(DRIVES.map(PathBuf::from)) {
        if !root.as_os_str().is_empty() && !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots
}

/// Where launchers are looked for beside the game's own folder.
#[derive(Clone, Debug, Default)]
struct Places {
    /// The folders launchers recorded in the registry.
    recorded: Vec<PathBuf>,
    /// The folders that may hold one of the usual names.
    roots: Vec<PathBuf>,
}

impl Places {
    fn of(game_id: &str, game_path: Option<&Path>) -> Self {
        Self { recorded: recorded_folders(game_id), roots: default_roots(game_path) }
    }
}

/// Whether a file is a launcher this game may be opened with.
pub fn is_official_launcher(game_id: &str, file: &Path) -> bool {
    let named = |name: &&str| file.file_name().is_some_and(|own| own.eq_ignore_ascii_case(name));
    file.is_absolute() && launcher_names(game_id).iter().any(named) && file.is_file()
}

/// The launcher picked by the user, or the one found beside the game, in the registry or in a usual folder.
pub fn official_launcher(game: &GameConfig, game_path: Option<&Path>) -> Option<PathBuf> {
    launcher_in(game, game_path, || Places::of(&game.id(), game_path))
}

/// `places` is only asked when there is no launcher beside the game.
fn launcher_in(game: &GameConfig, game_path: Option<&Path>, places: impl FnOnce() -> Places) -> Option<PathBuf> {
    let id = game.id();
    let picked = PathBuf::from(game.text("officialLauncherPath"));
    if !picked.as_os_str().is_empty() {
        // One that is gone has to be corrected by the user, not replaced by that of another installation.
        return is_official_launcher(&id, &picked).then_some(picked);
    }
    if id == AZUR_PROMILIA {
        // Each version of it has a folder of its own, and Japan's has another name.
        return game_path.and_then(promilia::paths::official_launcher);
    }
    let names = launcher_names(&id);
    let find = |folder: &Path| {
        // Neverness to Everness's may sit in a folder of its own.
        let nested = names.iter().filter(|_| id == NEVERNESS).map(|name| folder.join(name.trim_end_matches(".exe")).join(name));
        let own = names.iter().map(|name| folder.join(name));
        own.chain(nested).find(|file| is_official_launcher(&id, file))
    };
    if let Some(found) = game_path.and_then(|path| path.ancestors().skip(1).take(6).find_map(find)) {
        return Some(found);
    }
    let places = places();
    let usual = places.roots.iter().flat_map(|root| launcher_folders(&id).iter().map(|folder| root.join(folder)));
    places.recorded.iter().cloned().chain(usual).find_map(|folder| find(&folder))
}

/// Compares the numbers in two names, `1.10.0` after `1.9.0`.
fn compare_versions(left: &str, right: &str) -> Ordering {
    let numbers = |name: &str| -> Vec<u64> {
        name.split(|letter: char| !letter.is_ascii_digit()).filter_map(|part| part.parse().ok()).collect()
    };
    let (left, right) = (numbers(left), numbers(right));
    let at = |numbers: &[u64], index: usize| numbers.get(index).copied().unwrap_or(0);
    (0..left.len().max(right.len()))
        .map(|index| at(&left, index).cmp(&at(&right, index)))
        .find(|order| order.is_ne())
        .unwrap_or(Ordering::Equal)
}

/// `Games.exe` of Endfield's launcher, of its newest version. The GRYPHLINK build only starts under it; the Steam
/// build has no such check.
pub fn endfield_launch_parent(game: &GameConfig, game_path: Option<&Path>) -> Option<PathBuf> {
    launch_parent_in(game, game_path, || Places::of(ENDFIELD, game_path))
}

fn launch_parent_in(game: &GameConfig, game_path: Option<&Path>, places: impl FnOnce() -> Places) -> Option<PathBuf> {
    let path = game_path.filter(|_| game.id() == ENDFIELD)?;
    if path.components().any(|part| part.as_os_str().eq_ignore_ascii_case("steamapps")) {
        return None;
    }
    let launcher = launcher_in(game, game_path, places)?;
    let entries = fs::read_dir(launcher.parent()?).ok()?.flatten();
    entries
        .map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path().join("Games.exe")))
        .filter(|(_, program)| program.exists())
        .max_by(|left, right| compare_versions(&left.0, &right.0))
        .map(|(_, program)| program)
}

/// The Steam build of Endfield. A Steam bridge folder only holds a starter copy, so the client's data has to be
/// there.
fn steam_endfield(steam: &Path) -> impl Iterator<Item = PathBuf> {
    let folders = installed_programs::steam_folders_in(steam, ENDFIELD_STEAM_APP).into_iter();
    folders.filter(|folder| folder.join("Endfield_Data").exists()).map(|folder| folder.join("Endfield.exe"))
}

/// Places `Endfield.exe` may be, in order: launchers recorded in the registry, their usual folders, Steam.
pub fn endfield_game_path_candidates() -> Vec<PathBuf> {
    endfield_candidates_in(&Places::of(ENDFIELD, None), installed_programs::steam_path().as_deref())
}

fn endfield_candidates_in(places: &Places, steam: Option<&Path>) -> Vec<PathBuf> {
    let usual = places.roots.iter().flat_map(|root| launcher_folders(ENDFIELD).iter().map(|folder| root.join(folder)));
    let launchers = places.recorded.iter().cloned().chain(usual);
    let mut found: Vec<PathBuf> = launchers
        .flat_map(|launcher| ENDFIELD_GAME_FOLDERS.map(|folder| launcher.join("games").join(folder).join("Endfield.exe")))
        .collect();
    found.extend(steam.into_iter().flat_map(steam_endfield));
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::test_files::write;

    struct Fixture(tempfile::TempDir);

    impl Fixture {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }
        fn write(&self, name: &str) -> PathBuf {
            write(self.0.path(), name, "")
        }
        fn places(&self) -> Places {
            Places { recorded: Vec::new(), roots: vec![self.0.path().into()] }
        }
        fn find(&self, game: &GameConfig) -> Option<PathBuf> {
            let path = game.text("gamePath");
            let path = Path::new(&path);
            launcher_in(game, (!path.as_os_str().is_empty()).then_some(path), || self.places())
        }
    }

    fn game(id: &str, path: Option<&Path>) -> GameConfig {
        let mut game = GameConfig::default();
        game.set("id", id);
        game.set("gamePath", path.unwrap_or(Path::new("")));
        game
    }

    #[test]
    fn the_launcher_beside_the_game_is_found_and_a_picked_one_is_kept() {
        let files = Fixture::new();
        let nearby = files.write("miHoYo Launcher/launcher.exe");
        let picked = files.write("custom/launcher.exe");
        let program = files.write("miHoYo Launcher/games/Genshin Impact Game/YuanShen.exe");
        let mut genshin = game(GENSHIN_IMPACT, Some(&program));
        assert_eq!(files.find(&genshin), Some(nearby));
        genshin.set("officialLauncherPath", &picked);
        assert_eq!(files.find(&genshin), Some(picked.clone()));
        fs::remove_file(picked).unwrap();
        assert_eq!(files.find(&genshin), None, "a removed one must not open another installation");
        assert!(!is_official_launcher(GENSHIN_IMPACT, &program));
        assert!(!is_official_launcher(GENSHIN_IMPACT, &files.write("XXMI Launcher.exe")));
    }

    #[test]
    fn a_launcher_elsewhere_and_a_nested_client_are_found() {
        let files = Fixture::new();
        let shared = files.write("HoYoPlay/HoYoPlay.exe");
        for id in [GENSHIN_IMPACT, ZENLESS_ZONE_ZERO, STAR_RAIL] {
            assert_eq!(files.find(&game(id, None)), Some(shared.clone()));
        }
        assert!(!is_official_launcher(ENDFIELD, &shared));
        let launcher = files.write("Neverness To Everness/NTELauncher/NTELauncher.exe");
        let client = files.write("Neverness To Everness/Client/WindowsNoEditor/HT/Binaries/Win64/HTGame.exe");
        assert_eq!(files.find(&game(NEVERNESS, Some(&client))), Some(launcher));
    }

    #[test]
    fn endfield_starts_under_the_newest_games_exe() {
        let files = Fixture::new();
        files.write("Hypergryph Launcher/Launcher.exe");
        files.write("Hypergryph Launcher/1.9.0/Games.exe");
        let newest = files.write("Hypergryph Launcher/1.10.0/Games.exe");
        files.write("Hypergryph Launcher/Cache/readme.txt");
        let parent = |id: &str, path: &Path| launch_parent_in(&game(id, None), Some(path), || files.places());
        let client = files.write("Hypergryph Launcher/games/Arknights Endfield/Endfield.exe");
        assert_eq!(parent(ENDFIELD, &client), Some(newest));
        assert_eq!(parent(ENDFIELD, &files.write("steamapps/common/Endfield/Endfield.exe")), None);
        assert_eq!(parent(ARKNIGHTS, &client), None);
    }

    #[test]
    fn a_recorded_launcher_comes_before_the_usual_folders() {
        let files = Fixture::new();
        let client = files.write("Games/EndField Game/Endfield.exe");
        files.write("GRYPHLINK/Launcher.exe");
        let global = files.write("GRYPHLINK/1.2.0/Games.exe");
        let own = game(ENDFIELD, None);
        assert_eq!(launch_parent_in(&own, Some(&client), || files.places()), Some(global));
        files.write("Custom/Hypergryph Launcher/Launcher.exe");
        let recorded = files.write("Custom/Hypergryph Launcher/1.7.4/Games.exe");
        let places = || Places { recorded: vec![files.0.path().join("Custom/Hypergryph Launcher")], ..files.places() };
        assert_eq!(launch_parent_in(&own, Some(&client), places), Some(recorded));
    }

    #[test]
    fn endfield_is_looked_for_in_steam_only_where_its_data_is() {
        let files = Fixture::new();
        let steam = files.0.path().join("Steam");
        write(&steam, "steamapps/appmanifest_4732690.acf", "\"AppState\"\n{\n\t\"installdir\"\t\t\"Arknights Endfield\"\n}\n");
        let program = write(&steam, "steamapps/common/Arknights Endfield/Endfield.exe", "");
        let found = || endfield_candidates_in(&Places::default(), Some(&steam));
        assert!(found().is_empty());
        fs::create_dir(program.with_file_name("Endfield_Data")).unwrap();
        assert_eq!(found(), [paths::resolve(program)]);
        let places = Places { recorded: vec![r"C:\Elsewhere".into()], roots: vec![r"D:\".into()] };
        let found = endfield_candidates_in(&places, None);
        assert_eq!(found[0], Path::new(r"C:\Elsewhere\games\Arknights Endfield\Endfield.exe"));
        assert!(found.contains(&r"D:\GRYPHLINK\games\EndField Game\Endfield.exe".into()));
    }
}
