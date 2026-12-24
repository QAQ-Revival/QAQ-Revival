//! Earlier versions started the importers through the XXMI Launcher, whose own configuration held some of the choices.
//! A game that still names that launcher takes them over once: where its importer is, which client it starts and with
//! what. The launcher itself, its configuration and everything in its folder stay as they are.

use std::{env, fs, sync::LazyLock};

use fancy_regex::Regex;

use super::profiles::{WUWA_TIERS, profile, wuwa_root};
use crate::{
    games::{
        definitions::{ENDFIELD, WUTHERING_WAVES, importer},
        installed_programs::DRIVES,
        wuwa::tuning::{FOV, IniFile, edit_ini, ini_value},
    },
    install::mi_forks,
    json_store,
    prelude::*,
    runtime::data_paths,
};

/// Fields of the configuration that named the launcher before each game had its own.
const LEGACY: [&str; 3] = ["xxmiPath", "efmiPath", "loaderPath"];

/// The folder with `Resources\Bin\XXMI Launcher.exe`.
fn launcher_root(launcher: &str) -> Option<PathBuf> {
    let launcher = PathBuf::from(launcher.trim().replace('/', "\\"));
    let named = |path: &Path, name: &str| path.file_name().is_some_and(|own| own.eq_ignore_ascii_case(name));
    let bin = launcher.parent()?;
    let resources = bin.parent()?;
    let known = named(&launcher, "XXMI Launcher.exe") && named(bin, "Bin") && named(resources, "Resources");
    known.then(|| resources.parent().map(Path::to_path_buf))?
}

/// What the launcher keeps of an importer.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct LauncherImporter {
    importer_folder: Value,
    game_folder: Value,
    use_launch_options: Value,
    launch_options: Value,
    configure_game: Value,
    resource_tier: Value,
    resource_tier_warned: Value,
    mesh_lod_distance_lod_base_fov: Value,
}

fn read_importer(root: &Path, name: &str) -> Option<LauncherImporter> {
    let config: Value = json_store::read(&root.join("XXMI Launcher Config.json")).ok()?;
    let importer = config.get("Importers")?.get(name)?.get("Importer")?;
    LauncherImporter::deserialize(importer).ok()
}

/// The tuning page kept the distance at which characters lose their Mods in the launcher as well as in the game.
fn keep_mesh_distance(program: &str, value: &Value) -> Result<()> {
    let (Some(root), Some(value)) = (wuwa_root(Path::new(program)), value.as_f64()) else { return Ok(()) };
    let file = root.join(r"Client\Config\UserEngine.ini");
    let user = IniFile::decode(fs::read(&file).ok().as_deref())?;
    if ini_value(&user.text, FOV).is_none() {
        let text = edit_ini(&user.text, &[("ConsoleVariables", &[(FOV, Some(value))])]);
        mi_forks::write_atomic(&file, Some(&user.encode(&text)))?;
    }
    Ok(())
}

fn adopt(game: &mut GameConfig, root: &Path, settings: &LauncherImporter) -> Result<()> {
    let id = game.id();
    let text = |value: &Value| value.as_str().unwrap_or_default().trim().to_owned();
    let folder = text(&settings.importer_folder);
    let mods = paths::resolve(root.join(&folder)).join("Mods");
    let own = game.text("modFolderPath");
    if !folder.is_empty()
        && mods.exists()
        && (own.is_empty() || data_paths::is_unused_default_mods_path(Path::new(&own), &id))
    {
        game.set("modFolderPath", mods);
    }
    let client = text(&settings.game_folder);
    if game.text("gamePath").is_empty() && !client.is_empty() {
        let programs = profile(&id).map_or(&[][..], |profile| profile.programs);
        let found = programs.iter().map(|name| paths::resolve(root.join(&client).join(name))).find(|file| file.exists());
        game.set("gamePath", found.unwrap_or_default());
    }
    let words = text(&settings.launch_options);
    if settings.use_launch_options == true && !words.is_empty() && game.text("launchArgs").trim().is_empty() {
        game.set("launchArgs", words);
    }
    if settings.configure_game == false {
        game.set("adjustGameSettings", false);
    }
    if id == WUTHERING_WAVES {
        let tier = text(&settings.resource_tier).to_lowercase();
        if settings.resource_tier_warned == true && WUWA_TIERS.contains(&&*tier) {
            game.set("wuwaResourceTier", tier);
        }
        keep_mesh_distance(&game.text("gamePath"), &settings.mesh_lod_distance_lod_base_fov)?;
    }
    Ok(())
}

/// Words for the launcher's own command line, which now would go to the game.
fn without_launcher_words(text: &str) -> String {
    static WORDS: LazyLock<Regex> = LazyLock::new(|| {
        let words = r"--nogui|-n|--xxmi(?:=|\s+)\S+|-x\s+(?:EFMI|WWMI|GIMI|SRMI|ZZMI|XXMI)";
        Regex::new(&format!(r"(?i)(?:^|\s)(?:{words})(?=\s|$)")).expect("a valid expression")
    });
    WORDS.replace_all(text, " ").trim().to_owned()
}

/// Changes the configuration in place and tells whether it did.
pub fn migrate_launcher_settings(config: &mut Config) -> bool {
    let mut changed = false;
    let legacy = LEGACY.map(|name| config.text(name)).into_iter().find(|path| !path.is_empty()).unwrap_or_default();
    for before in config.games() {
        let id = before.id();
        let legacy = if id == ENDFIELD { legacy.as_str() } else { "" };
        if !before.0.contains_key("modLoaderPath") && legacy.is_empty() {
            continue;
        }
        let mut game = before;
        let own = game.text("modLoaderPath");
        let launcher = if own.is_empty() { legacy } else { &own };
        if let Some(name) = importer(&id) {
            let found = launcher_root(launcher).and_then(|root| Some((read_importer(&root, name)?, root)));
            if let Some((settings, root)) = found
                && let Err(error) = adopt(&mut game, &root, &settings)
            {
                warn!("[Importer] The settings of the XXMI Launcher for {name} were only taken over in part: {error:#}");
            }
            let words = game.text("launchArgs");
            if !words.is_empty() {
                game.set("launchArgs", without_launcher_words(&words));
            }
        }
        game.unset("modLoaderPath");
        config.update_game(&id, |entry| *entry = game);
        changed = true;
    }
    for name in LEGACY.into_iter().chain(["managedXxmiRoot"]) {
        changed |= config.0.contains_key(name);
        config.unset(name);
    }
    if let Some(Value::Object(random)) = config.0.get_mut("randomLaunch") {
        changed |= random.shift_remove("xxmi").is_some();
    }
    changed
}

/// Where people keep the XXMI Launcher.
fn launcher_roots() -> Vec<PathBuf> {
    let profile = ["APPDATA", "LOCALAPPDATA"].into_iter().filter_map(env::var_os).filter(|folder| !folder.is_empty());
    let mut roots: Vec<PathBuf> = profile.map(|folder| Path::new(&folder).join("XXMI Launcher")).collect();
    for drive in DRIVES.map(Path::new) {
        roots.extend(["XXMI", "XXMI Launcher", r"mod\xxmi"].map(|folder| drive.join(folder)));
    }
    roots
}

/// Takes the settings of a launcher found on this PC over into `game`. True when it has a Mods folder for it, which
/// the game uses from now on.
pub fn find_launcher_settings(game: &mut GameConfig) -> bool {
    find_in(game, &launcher_roots())
}

fn find_in(game: &mut GameConfig, roots: &[PathBuf]) -> bool {
    let Some(name) = importer(&game.id()) else { return false };
    let before = game.text("modFolderPath");
    roots.iter().any(|root| {
        if let Some(settings) = read_importer(root, name)
            && let Err(error) = adopt(game, root, &settings)
        {
            warn!("[Importer] {}: {error:#}", root.display());
        }
        game.text("modFolderPath") != before
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::{definitions::GENSHIN_IMPACT, test_files::write};

    #[test]
    fn the_launchers_settings_are_taken_over_once_and_it_is_left_as_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let root = paths::resolve(folder.path());
        let launcher = root.join("XXMI");
        let program = launcher.join(r"Resources\Bin\XXMI Launcher.exe");
        let client = write(&root, "ww/Wuthering Waves.exe", "");
        fs::create_dir_all(launcher.join(r"MyZZMI\Mods")).unwrap();
        let settings = json!({ "Importers": {
            "WWMI": { "Importer": { "importer_folder": "WWMI/", "game_folder": root.join("ww"), "use_launch_options": true,
                "launch_options": "-SkipSplash", "resource_tier": "HD", "resource_tier_warned": true,
                "mesh_lod_distance_lod_base_fov": 384 } },
            "ZZMI": { "Importer": { "importer_folder": "MyZZMI/", "configure_game": false } }
        } });
        let file = write(&launcher, "XXMI Launcher Config.json", settings.to_string());
        // The default folder of a game nothing else here uses, so that it is there and empty.
        let default = data_paths::default_mods_path("zzz");
        fs::create_dir_all(&default).unwrap();
        let Value::Object(fields) = json!({
            "xxmiPath": program, "efmiPath": "", "managedXxmiRoot": launcher,
            "randomLaunch": { "manager": true, "xxmi": false },
            "games": [
                { "id": "wuthering-waves", "modLoaderPath": program, "modFolderPath": r"C:\own\Mods", "gamePath": "", "launchArgs": "" },
                { "id": "zzz", "modLoaderPath": program, "modFolderPath": default, "gamePath": "g.exe",
                    "launchArgs": "--nogui --xxmi ZZMI -popupwindow" },
                { "id": "arknights", "modLoaderPath": "", "modFolderPath": "a" }
            ]
        }) else {
            unreachable!()
        };
        let mut config = Config(fields);
        assert!(migrate_launcher_settings(&mut config));
        let expected = json!({ "randomLaunch": { "manager": true }, "games": [
            { "id": "wuthering-waves", "modFolderPath": r"C:\own\Mods", "gamePath": client, "launchArgs": "-SkipSplash",
                "wuwaResourceTier": "hd" },
            { "id": "zzz", "modFolderPath": launcher.join(r"MyZZMI\Mods"), "gamePath": "g.exe",
                "launchArgs": "-popupwindow", "adjustGameSettings": false },
            { "id": "arknights", "modFolderPath": "a" }
        ] });
        assert_eq!(Value::Object(config.0.clone()), expected);
        let engine = fs::read_to_string(root.join(r"ww\Client\Config\UserEngine.ini")).unwrap();
        assert!(engine.contains("DistanceLODBaseFOV=384"));
        assert_eq!(fs::read_to_string(&file).unwrap(), settings.to_string());
        assert!(!migrate_launcher_settings(&mut config));

        let mut fresh = GameConfig::default();
        fresh.set("id", "zzz");
        fresh.set("modFolderPath", &default);
        assert!(find_in(&mut fresh, &[root.join("nowhere"), launcher.clone()]));
        assert_eq!(fresh.text("modFolderPath"), launcher.join(r"MyZZMI\Mods").to_string_lossy());
        fresh.set("id", GENSHIN_IMPACT);
        assert!(!find_in(&mut fresh, &[launcher]));
    }
}
