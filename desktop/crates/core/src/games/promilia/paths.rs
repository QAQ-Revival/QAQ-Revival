//! Azur Promilia on disk. Each publisher installs the same game under names of its own:
//!
//! | | game | launcher |
//! | --- | --- | --- |
//! | China, Bilibili | `<install>\AzurPromilia_Game\AzurPromilia.exe` | `<install>\<version>\launcher.exe` |
//! | Taiwan | `<install>\AzurPromilia_TC_game\AzurPromilia.exe` | `<install>\<version>\launcher.exe` |
//! | Japan | `<install>\AZUPRO_JP\AzurPromiliaJP.exe` | `<install>\AZUPRO_JP_Gamelauncher\AZUPRO_JP_Gamelauncher.exe` |
//! | WeGame | `<game>\AzurPromilia.exe` in WeGame's `rail_apps` | `<game>\WeGameLauncher\launcher.exe` |
//! | Korea | `AzurPromilia.exe` | installed and started by Nexon's launcher |
//!
//! The last two only start through their platform. Everything here reads; nothing is written.

use std::{collections::HashSet, fs};

use crate::{
    games::installed_programs::{DRIVES, UNINSTALL, icon_file},
    prelude::*,
    support::collate,
    system::registry::{Hive, Key},
};

const LAUNCHER: &str = "launcher.exe";
const JAPAN_LAUNCHER: &str = "AZUPRO_JP_Gamelauncher.exe";
const JAPAN_LAUNCHER_FOLDER: &str = "AZUPRO_JP_Gamelauncher";
const EXECUTABLE: &str = "AzurPromilia.exe";
const JAPAN_EXECUTABLE: &str = "AzurPromiliaJP.exe";
pub const EXECUTABLES: [&str; 2] = [EXECUTABLE, JAPAN_EXECUTABLE];
pub const LAUNCHERS: [&str; 2] = [LAUNCHER, JAPAN_LAUNCHER];

/// Whose client it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    China,
    Bilibili,
    Taiwan,
    Japan,
    Korea,
    WeGame,
}

impl Region {
    /// Whether the game may be started without its platform.
    pub fn starts_directly(self) -> bool {
        !matches!(self, Self::Korea | Self::WeGame)
    }

    /// The channel in the names of the keys the launchers write: `HKCU\Software\AzurPromilia\35_C000`.
    fn of_channel(key: &str) -> Option<Self> {
        key.split('_').skip(1).find_map(|part| match part {
            "C000" => Some(Self::China),
            "C001" => Some(Self::Bilibili),
            "C500" => Some(Self::Taiwan),
            _ => None,
        })
    }
}

struct Layout {
    region: Region,
    folder: &'static str,
    executable: &'static str,
    installs: &'static [&'static str],
}

const LAYOUTS: [Layout; 3] = [
    Layout {
        region: Region::China,
        folder: "AzurPromilia_Game",
        executable: EXECUTABLE,
        installs: &["AzurPromilia", "AzurPromilia bilibili"],
    },
    Layout {
        region: Region::Taiwan,
        folder: "AzurPromilia_TC_game",
        executable: EXECUTABLE,
        installs: &["AzurPromilia_TC"],
    },
    Layout { region: Region::Japan, folder: "AZUPRO_JP", executable: JAPAN_EXECUTABLE, installs: &["YostarGames"] },
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    pub root: PathBuf,
    pub executable: PathBuf,
    /// Nothing when nothing tells.
    pub region: Option<Region>,
}

impl Client {
    pub fn starts_directly(&self) -> bool {
        self.region.is_none_or(Region::starts_directly)
    }
}

/// A file or folder the registry names, and what its key says about the client.
type Recorded = (PathBuf, Option<Region>);

/// What the launchers and Windows keep in the registry.
trait Records {
    /// The programs in the game folders the launchers of China and Taiwan keep up to date.
    fn games(&self) -> Vec<Recorded>;
    /// The programs of this game that Windows can uninstall, by the file their entry shows the icon of: a launcher or
    /// the game itself.
    fn programs(&self) -> Vec<Recorded>;
}

struct Registry;

impl Records for Registry {
    fn games(&self) -> Vec<Recorded> {
        fn collect(name: &str, key: &Key, found: &mut Vec<Recorded>) {
            if let Some(folder) = key.path("Path").filter(|folder| folder.is_absolute()) {
                let named = key.string("Exe").unwrap_or_default();
                let program = EXECUTABLES.into_iter().find(|name| *name == named).unwrap_or(EXECUTABLE);
                found.push((folder.join(program), Region::of_channel(name)));
            }
            for name in key.children() {
                if let Some(child) = key.child(&name) {
                    collect(&name, &child, found);
                }
            }
        }
        let mut found = Vec::new();
        if let Some(key) = Key::open(Hive::CurrentUser, r"Software\AzurPromilia") {
            collect("AzurPromilia", &key, &mut found);
        }
        found
    }

    fn programs(&self) -> Vec<Recorded> {
        let lists = UNINSTALL.iter().filter_map(|(hive, path)| Key::open(*hive, path));
        let mut found = Vec::new();
        for list in lists {
            for name in list.children() {
                let icon = list.child(&name).and_then(|key| key.string("DisplayIcon"));
                found.extend(icon.and_then(|icon| recorded_program(&name, &icon)));
            }
        }
        found
    }
}

fn recorded_program(key: &str, icon: &str) -> Option<Recorded> {
    let file = PathBuf::from(icon_file(icon.trim()));
    // Japan's entry is recognisable by nothing else.
    if is_named(&file, JAPAN_LAUNCHER) {
        return Some((file, Some(Region::Japan)));
    }
    let own = is_named(&file, LAUNCHER) && key.to_lowercase().starts_with("azurpromilia");
    (own || is_executable(&file)).then(|| (file, Region::of_channel(key)))
}

fn is_named(file: &Path, name: &str) -> bool {
    file.file_name().is_some_and(|own| own.eq_ignore_ascii_case(name))
}

fn is_executable(file: &Path) -> bool {
    EXECUTABLES.iter().any(|name| is_named(file, name))
}

fn folder_names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let folders = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
    folders.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect()
}

fn unique(files: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    files.into_iter().map(paths::resolve).filter(|file| seen.insert(paths::comparable(file))).collect()
}

/// The game's program for any file of it: itself, another file in its folder, or its launcher.
pub fn resolve_game_path(file: &Path) -> Option<PathBuf> {
    let file = paths::resolve(file);
    if is_executable(&file) && file.is_file() {
        return Some(file);
    }
    file.ancestors().skip(1).take(3).find_map(|folder| {
        let own = EXECUTABLES.iter().map(|name| folder.join(name));
        let below = LAYOUTS.iter().map(|layout| folder.join(layout.folder).join(layout.executable));
        own.chain(below).find(|file| file.is_file())
    })
}

pub fn describe_client(game: &Path) -> Option<Client> {
    describe_in(&Registry, game)
}

fn describe_in(records: &dyn Records, game: &Path) -> Option<Client> {
    let executable = resolve_game_path(game)?;
    let root = executable.parent()?.to_path_buf();
    let region = region_of(records, &executable, &root);
    Some(Client { root, executable, region })
}

fn region_of(records: &dyn Records, executable: &Path, folder: &Path) -> Option<Region> {
    let parts: Vec<String> = folder.components().map(|part| part.as_os_str().to_string_lossy().to_lowercase()).collect();
    let within = |name: &str| parts.iter().any(|part| part == name);
    if within("wegameapps") || within("rail_apps") || folder.join("WeGameLauncher").join(LAUNCHER).is_file() {
        return Some(Region::WeGame);
    }
    if parts.iter().any(|part| part.starts_with("nexon")) {
        return Some(Region::Korea);
    }
    if is_named(executable, JAPAN_EXECUTABLE) {
        return Some(Region::Japan);
    }
    let recorded = records.games().into_iter().find(|(file, _)| file.parent().is_some_and(|own| paths::same(own, folder)));
    if let Some((_, Some(region))) = recorded {
        return Some(region);
    }
    let layout = LAYOUTS.iter().find(|layout| is_named(folder, layout.folder))?;
    let bilibili = layout.region == Region::China && parts.iter().any(|part| part.contains("bilibili"));
    Some(if bilibili { Region::Bilibili } else { layout.region })
}

/// Every copy of the official launcher that belongs to a game, the newest first. An update leaves the previous
/// version's folder behind.
pub fn official_launchers(game: &Path) -> Vec<PathBuf> {
    official_launchers_in(&Registry, game)
}

/// The newest launcher that belongs to a game.
pub fn official_launcher(game: &Path) -> Option<PathBuf> {
    official_launchers(game).into_iter().next()
}

fn official_launchers_in(records: &dyn Records, game: &Path) -> Vec<PathBuf> {
    let client = describe_in(records, game);
    let region = client.as_ref().and_then(|client| client.region);
    if region == Some(Region::Korea) {
        return Vec::new();
    }
    if let Some(client) = &client {
        if region == Some(Region::WeGame) {
            return Some(client.root.join("WeGameLauncher").join(LAUNCHER)).filter(|file| file.is_file()).into_iter().collect();
        }
        let install = client.root.parent().unwrap_or(&client.root);
        let mut beside = if region == Some(Region::Japan) {
            vec![install.join(JAPAN_LAUNCHER_FOLDER).join(JAPAN_LAUNCHER)]
        } else {
            let is_version = |name: &String| {
                name.contains('.') && name.split('.').all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
            };
            let mut versions: Vec<_> = folder_names(install).into_iter().filter(is_version).collect();
            versions.sort_by(|left, right| collate::compare_numeric(right, left));
            let mut files: Vec<_> = versions.iter().map(|version| install.join(version).join(LAUNCHER)).collect();
            files.push(install.join(LAUNCHER));
            files
        };
        beside.retain(|file| file.is_file());
        if !beside.is_empty() {
            return beside;
        }
    }
    let fits = |own: Option<Region>| region.is_none() || own.is_none() || own == region;
    let recorded = records.programs().into_iter().filter(|(file, own)| !is_executable(file) && fits(*own));
    unique(recorded.map(|(file, _)| file)).into_iter().filter(|file| file.is_file()).collect()
}

/// Where the game may be, the likeliest first. Not every one exists.
pub fn game_path_candidates() -> Vec<PathBuf> {
    candidates_in(&Registry, &DRIVES.map(PathBuf::from))
}

fn candidates_in(records: &dyn Records, drives: &[PathBuf]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = records.games().into_iter().map(|(file, _)| file).collect();
    for (file, region) in records.programs() {
        if is_executable(&file) {
            found.push(file);
        } else if let Some(install) = file.parent().and_then(Path::parent) {
            let japan = region == Some(Region::Japan);
            let layouts = LAYOUTS.iter().filter(|layout| (layout.region == Region::Japan) == japan);
            found.extend(layouts.map(|layout| install.join(layout.folder).join(layout.executable)));
        }
    }
    for base in drives.iter().flat_map(|drive| ["", "Program Files", "Games"].map(|folder| drive.join(folder))) {
        for layout in &LAYOUTS {
            let installs = layout.installs.iter().map(|install| base.join(install));
            found.extend(installs.map(|install| install.join(layout.folder).join(layout.executable)));
        }
    }
    for apps in drives.iter().map(|drive| drive.join(r"WeGameApps\rail_apps")) {
        let named = |name: &String| {
            let name = name.to_lowercase();
            name.contains("azurpromilia") || name.contains("azur promilia") || name.contains("蓝色星原")
        };
        found.extend(folder_names(&apps).iter().filter(|name| named(name)).map(|name| apps.join(name).join(EXECUTABLE)));
    }
    unique(found)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::games::test_files::write;

    #[derive(Default)]
    struct Fixed(Vec<Recorded>, Vec<Recorded>);

    impl Records for Fixed {
        fn games(&self) -> Vec<Recorded> {
            self.0.clone()
        }
        fn programs(&self) -> Vec<Recorded> {
            self.1.clone()
        }
    }

    #[test]
    fn clients_are_found_from_the_registry_and_usual_folders_and_told_apart() {
        let folder = tempfile::tempdir().unwrap();
        let drive = paths::resolve(folder.path());
        let file = |name: &str| write(&drive, name, "");
        let china = file("Own/Azur/AzurPromilia_Game/AzurPromilia.exe");
        let bilibili = file("B/AzurPromilia_Game/AzurPromilia.exe");
        let japan = file("Yo/AZUPRO_JP/AzurPromiliaJP.exe");
        let japan_launcher = file("Yo/AZUPRO_JP_Gamelauncher/AZUPRO_JP_Gamelauncher.exe");
        let taiwan = file("Program Files/AzurPromilia_TC/AzurPromilia_TC_game/AzurPromilia.exe");
        let wegame = file("WeGameApps/rail_apps/AzurPromilia(2001)/AzurPromilia.exe");
        let nexon = file("Nexon/Azur/AzurPromilia.exe");
        for version in ["1.0.0.9", "1.0.0.30", "1.0.0.30/old"] {
            file(&format!("Own/Azur/{version}/launcher.exe"));
        }
        let games = vec![(china.clone(), Region::of_channel("35_C000")), (bilibili.clone(), Region::of_channel("35_C001"))];
        let icon = format!("\"{}\",0", japan_launcher.display());
        let programs = [("Other", r"C:\Other\launcher.exe"), ("{F00}", icon.as_str())];
        let records = Fixed(games, programs.iter().filter_map(|(key, icon)| recorded_program(key, icon)).collect());

        let candidates = candidates_in(&records, std::slice::from_ref(&drive));
        assert_eq!(candidates[..2], [china.clone(), bilibili.clone()]);
        let there: Vec<_> = candidates.into_iter().filter(|file| file.exists()).collect();
        assert_eq!(there, [&china, &bilibili, &japan, &taiwan, &wegame].map(Clone::clone));

        let region = |file: &Path| {
            let client = describe_in(&records, file).unwrap();
            (client.region.unwrap(), client.starts_directly())
        };
        assert_eq!(region(&china), (Region::China, true));
        assert_eq!(region(&bilibili), (Region::Bilibili, true));
        assert_eq!(region(&taiwan), (Region::Taiwan, true));
        assert_eq!(region(&japan), (Region::Japan, true));
        assert_eq!(region(&wegame), (Region::WeGame, false));
        assert_eq!(region(&nexon), (Region::Korea, false));
        assert_eq!(describe_in(&records, &drive.join(r"nothing\here.exe")), None);

        let launcher = |file: &Path| official_launchers_in(&records, file).into_iter().next();
        assert_eq!(launcher(&china), Some(drive.join(r"Own\Azur\1.0.0.30\launcher.exe")));
        assert_eq!(launcher(&japan), Some(japan_launcher.clone()));
        assert_eq!(launcher(&nexon), None);
        // Whichever file the user picks leads to the game.
        assert_eq!(resolve_game_path(&drive.join(r"Own\Azur\1.0.0.9\launcher.exe")), Some(china));
        assert_eq!(resolve_game_path(&japan_launcher), Some(japan));
    }
}
