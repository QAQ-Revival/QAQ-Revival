//! Warns about Mods folders inside the installation, which an update of the manager would remove.

use std::collections::HashSet;

use crate::{
    dialogs::{self, Message, MessageKind},
    prelude::*,
};

/// Inside the installation folder, but not in its `data`.
pub fn is_dangerous(path: &Path) -> bool {
    is_dangerous_in(path, paths::install_dir())
}

fn is_dangerous_in(path: &Path, install: &Path) -> bool {
    paths::is_inside(path, install) && !paths::is_inside(path, install.join("data"))
}

/// The configured Mods folders with the game they are for.
fn configured_folders(config: &Config) -> Vec<(String, PathBuf)> {
    let mut folders = vec![(t!("backend.games.pathWarning.legacyConfig"), config.text("modsPath"))];
    folders.extend(config.games().iter().map(|game| (game.text("name"), game.text("modFolderPath"))));
    let mut seen = HashSet::new();
    folders
        .into_iter()
        .map(|(game, folder)| (game, PathBuf::from(folder.trim())))
        .filter(|(game, folder)| !folder.as_os_str().is_empty() && seen.insert((game.clone(), paths::comparable(folder))))
        .collect()
}

/// Shows the warning when a configured folder is in danger. True when it was shown.
pub fn warn_at_start() -> bool {
    let folders = config::read(configured_folders);
    let dangerous: Vec<_> = folders.iter().filter(|(_, folder)| is_dangerous(folder)).collect();
    if dangerous.is_empty() {
        return false;
    }
    let install = paths::install_dir().display();
    let mut lines = vec![
        t!("backend.games.pathWarning.installDirectoryDetail", installDir = install),
        String::new(),
        t!("backend.games.pathWarning.dangerousPaths"),
    ];
    let label = t!("backend.games.pathWarning.modsPathLabel");
    lines.extend(dangerous.iter().map(|(game, folder)| format!("- {game} - {label}: {}", folder.display())));
    dialogs::show(Message {
        kind: MessageKind::Warning,
        title: t!("backend.games.pathWarning.title"),
        message: t!("backend.games.pathWarning.managedPathInsideInstallation"),
        detail: lines.join("\n"),
        buttons: vec![t!("backend.games.pathWarning.acknowledge")],
        ..Default::default()
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_folders_an_update_would_remove_are_dangerous() {
        let install = Path::new(r"D:\QAQ-Revival");
        let dangerous = |folder: &str| is_dangerous_in(Path::new(folder), install);
        assert!(dangerous(r"d:\qaq-revival\Mods") && dangerous(r"D:\QAQ-Revival"));
        assert!(!dangerous(r"D:\QAQ-Revival\data\XXMI\EFMI\Mods") && !dangerous(r"D:\QAQ-Revival2\Mods"));
    }
}
