//! Programs shipped with the manager, and the key commands the configuration holds.

use std::path::PathBuf;

/// A program in the resources folder, such as `texconv.exe`.
pub fn bundled(_name: &str) -> PathBuf {
    todo!()
}

/// What `config.json` holds as `overlayAutoReloadCommand` and `overlayHotkeyCommandTemplate`
/// while the user has not written his own.
pub struct CommandDefaults {
    pub auto_reload: String,
    pub hotkey_template: String,
}

pub fn command_defaults() -> CommandDefaults {
    todo!()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyCommand {
    Reload,
    Hotkey,
}

/// True for a command that means the manager's own key press: empty, or naming a helper that any
/// version of the manager shipped. Anything else is the user's and runs as he wrote it.
pub fn is_managed(_command: &str, _kind: KeyCommand) -> bool {
    todo!()
}
