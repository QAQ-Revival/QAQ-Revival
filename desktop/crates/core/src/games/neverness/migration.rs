//! Before Pak became a loader of its own, its enabled Mods lived in the game (`Paks\MOD\<character>\<Mod>`) and the
//! disabled ones in a folder beside NEMI. Both move into the library, where enabled is a matter of the name.

use std::{fs, io};

use super::paths::Client;
use crate::{
    games::{definitions::DISABLED_PREFIX, pak::files},
    install::mi_forks,
    prelude::*,
};

/// A folder of earlier versions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub folder: PathBuf,
    pub enabled: bool,
}

fn folders(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let folders = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
    let mut names: Vec<_> = folders.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn move_folder(from: &Path, to: &Path) -> io::Result<()> {
    let parent = to.parent().unwrap_or(to);
    fs::create_dir_all(parent)?;
    match fs::rename(from, to) {
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            // The game is often on another drive. The original goes only once the copy is complete.
            let name = to.file_name().unwrap_or_default().to_string_lossy();
            let partial = parent.join(format!(".{name}.moving"));
            let _ = fs::remove_dir_all(&partial);
            copy_folder(from, &partial)?;
            fs::rename(&partial, to)?;
            fs::remove_dir_all(from)
        }
        result => result,
    }
}

/// Moves the Mods and returns how many there were. `character_name` turns a folder's name into the character's
/// current one and `moved` hears of every move. Anything that is not one of the manager's Mods stays put.
pub fn migrate_mods(
    sources: &[Source],
    target: &Path,
    character_name: impl Fn(&str) -> String,
    mut moved: impl FnMut(&Path, &Path),
) -> Result<usize> {
    let mut count = 0;
    for source in sources {
        for character in folders(&source.folder) {
            let own = source.folder.join(&character);
            // A folder with packages of its own is a Mod the player put there by hand, not a character.
            let by_hand = |name: &str| {
                let name = name.to_ascii_lowercase();
                [".pak", ".utoc", ".ucas"].iter().any(|extension| name.ends_with(extension))
            };
            if fs::read_dir(&own)?.flatten().any(|entry| by_hand(&entry.file_name().to_string_lossy())) {
                continue;
            }
            for name in folders(&own) {
                let from = own.join(&name);
                let disabled = name.get(..DISABLED_PREFIX.len()).is_some_and(|start| start.eq_ignore_ascii_case(DISABLED_PREFIX));
                let clean = if disabled { &name[DISABLED_PREFIX.len()..] } else { &name };
                if clean.is_empty() || !files::has_packages(&from) {
                    continue;
                }
                let parent = target.join(character_name(&character));
                let prefix = if source.enabled && !disabled { "" } else { DISABLED_PREFIX };
                let taken = |name: &str| parent.join(name).exists() || parent.join(format!("{DISABLED_PREFIX}{name}")).exists();
                let free = std::iter::once(clean.to_owned())
                    .chain((2..).map(|index| format!("{clean} ({index})")))
                    .find(|name| !taken(name))
                    .unwrap_or_default();
                let to = parent.join(format!("{prefix}{free}"));
                move_folder(&from, &to).with_context(|| from.display().to_string())?;
                moved(&from, &to);
                count += 1;
            }
            // Stays when it holds anything else.
            let _ = fs::remove_dir(&own);
        }
    }
    Ok(count)
}

/// Where earlier versions kept them: enabled ones in the game, disabled ones in the folder the user picked, beside
/// NEMI, or at the root of the game's drive.
pub fn legacy_folders(game: &GameConfig, client: Option<&Client>, nemi: &Path) -> Vec<Source> {
    let picked = Some(game.text("nevernessDx12DisabledModsDir")).filter(|folder| !folder.is_empty()).map(PathBuf::from);
    let game_path = PathBuf::from(game.text("gamePath"));
    let drive = game_path.ancestors().last().filter(|root| root.is_absolute());
    let on_drive = drive.into_iter().flat_map(|root| {
        ["QAQR_Neverness_Disabled_Pak_Mods", "QAQManager_Neverness_Disabled_Pak_Mods"].map(|name| root.join(name))
    });
    let enabled = client.map(|client| Source { folder: client.paks.join("MOD"), enabled: true });
    let disabled = picked.into_iter().chain([nemi.join("Disabled-Pak-Mods")]).chain(on_drive);
    enabled
        .into_iter()
        .chain(disabled.map(|folder| Source { folder, enabled: false }))
        .filter(|source| source.folder.exists())
        .collect()
}

/// The plugin earlier versions left beside the client. Only that very file is removed.
const PLUGIN_SHA256: &str = "1374ac9e894e45e802f983958599b7c396b11d2cf8fac9b4556bac73d453798b";

pub fn remove_legacy_plugin(win64: &Path) {
    let folder = win64.join("plugins");
    let file = folder.join("UniversalSigBypasser.asi");
    if mi_forks::file_sha256(&file).as_deref() == Some(PLUGIN_SHA256) && fs::remove_file(&file).is_ok() {
        // Stays when it holds other plugins.
        let _ = fs::remove_dir(&folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::pak::deployment::tests::{list, write};

    #[test]
    fn mods_move_out_of_the_game_with_their_state_and_foreign_files_stay() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        for file in [
            "game/Paks/MOD/薄荷/裙子/a_P.pak",
            "game/Paks/MOD/薄荷/DISABLED_旧/b_P.pak",
            "game/Paks/MOD/手动/own_P.pak",
            "game/Paks/MOD/黑鸟/旧名/d_P.pak",
            "data/NEMI/Disabled-Pak-Mods/薄荷/裙子/c_P.pak",
        ] {
            write(root, file, "");
        }
        fs::create_dir_all(root.join("game/Paks/MOD/空")).unwrap();
        let mut game = GameConfig::default();
        game.set("gamePath", root.join(r"game\NTELauncher.exe"));
        let client = Client { paks: root.join(r"game\Paks"), ..Default::default() };
        let sources = legacy_folders(&game, Some(&client), &root.join(r"data\NEMI"));
        let mut moves = 0;
        let rename = |name: &str| if name == "黑鸟" { "黑羽".into() } else { name.to_owned() };
        let count = migrate_mods(&sources, &root.join(r"data\NTE\Mods"), rename, |_, _| moves += 1).unwrap();
        assert_eq!((count, moves), (4, 4));
        let mut kept: Vec<_> =
            list(&root.join(r"data\NTE\Mods")).into_iter().filter(|name| name.ends_with(".pak")).collect();
        kept.sort();
        let mut expected =
            ["薄荷/DISABLED_旧/b_P.pak", "薄荷/DISABLED_裙子 (2)/c_P.pak", "薄荷/裙子/a_P.pak", "黑羽/旧名/d_P.pak"];
        expected.sort();
        assert_eq!(kept, expected);
        assert_eq!(list(&root.join(r"game\Paks\MOD")), ["手动", "手动/own_P.pak"]);
    }

    #[test]
    fn a_plugin_of_somebody_else_stays() {
        let folder = tempfile::tempdir().unwrap();
        let theirs = write(folder.path(), "plugins/UniversalSigBypasser.asi", "theirs");
        remove_legacy_plugin(folder.path());
        assert!(theirs.exists());
    }
}
