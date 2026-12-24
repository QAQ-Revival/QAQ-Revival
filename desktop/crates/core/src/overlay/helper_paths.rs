//! Programs shipped with the manager, and the key commands the configuration holds.

use std::path::PathBuf;

use crate::support::paths;

/// A program in the resources folder, such as `texconv.exe`.
pub fn bundled(name: &str) -> PathBuf {
    paths::resources_dir().join(name)
}

/// What `config.json` holds as `overlayAutoReloadCommand` and `overlayHotkeyCommandTemplate`
/// while the user has not written his own.
pub struct CommandDefaults {
    pub auto_reload: String,
    pub hotkey_template: String,
}

/// These name the helper of the Electron manager. Nothing runs it: [`is_managed`] recognises the
/// name here, and the Electron manager reads the same configuration.
pub fn command_defaults() -> CommandDefaults {
    CommandDefaults {
        auto_reload: "QaqrKeyHelper.exe f10".to_owned(),
        hotkey_template: "QaqrKeyHelper.exe hotkey \"{hotkeyBase64}\"".to_owned(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyCommand {
    Reload,
    Hotkey,
}

/// True for a command that means the manager's own key press: empty, or naming a helper that any
/// version of the manager shipped. Anything else is the user's and runs as he wrote it.
pub fn is_managed(command: &str, kind: KeyCommand) -> bool {
    let command = command.trim().to_lowercase();
    let scripts = match kind {
        KeyCommand::Reload => ["press_f10.py", "press_f10.ps1"],
        KeyCommand::Hotkey => ["press_hotkey.py", "press_hotkey.ps1"],
    };
    let programs = ["qaqmkeyhelper.exe", "qaqrkeyhelper.exe"];
    command.is_empty() || scripts.iter().chain(&programs).any(|name| command.contains(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_of_every_shipped_helper_are_ours() {
        let defaults = command_defaults();
        for (command, kind) in [
            (defaults.auto_reload.as_str(), KeyCommand::Reload),
            (defaults.hotkey_template.as_str(), KeyCommand::Hotkey),
            (r#""D:\QAQ\resources\QaqmKeyHelper.exe" f10"#, KeyCommand::Reload),
            (r#"powershell -File "C:\a\press_f10.ps1""#, KeyCommand::Reload),
            ("python press_hotkey.py {keys}", KeyCommand::Hotkey),
            ("  ", KeyCommand::Hotkey),
        ] {
            assert!(is_managed(command, kind), "{command}");
        }
        assert!(!is_managed("press_f10.py", KeyCommand::Hotkey));
        assert!(!is_managed("nircmd sendkey f10 press", KeyCommand::Reload));
    }
}
