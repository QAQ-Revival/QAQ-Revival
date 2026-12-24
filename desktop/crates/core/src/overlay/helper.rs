//! Reloading Mods and pressing their keys in the running game.

use std::{os::windows::process::CommandExt, process::Command};

use anyhow::{Result, bail, ensure};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use super::{
    activity,
    helper_paths::{KeyCommand, is_managed},
    hotkey_expression::HotkeyPayload,
};
use crate::{
    games::{
        definitions,
        endfield::{
            control_pipe::{Control, Failure, prefer_channel},
            eff_control, efmr_control,
            native_runtime::LocalRuntime,
            native_runtime_reader::RuntimeReader,
        },
        loader_hotkeys, settings,
    },
    helpers::keys,
    support::config::{self, Fields},
};

/// What the game said about a reload it confirmed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReloadReport {
    pub scripts: u64,
    pub failures: u64,
    /// Mods of an EFF running beside EFMR that could not be refreshed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eff_failed: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reload {
    /// The game reads its Mods only when it starts.
    None,
    /// The reload key was pressed; nothing reports back.
    Keys,
    /// EFMR reloaded and answered.
    Channel(ReloadReport),
}

impl Reload {
    pub fn report(&self) -> Option<&ReloadReport> {
        match self {
            Self::Channel(report) => Some(report),
            _ => None,
        }
    }
}

/// Reloads the Mods of a game, the current one without an id. EFMR reloads through its control
/// pipe and answers when the reload has settled, or fails with the reason it kept the old
/// scripts. Other loaders, and an EFMR the pipe cannot reach, get the reload key.
pub fn trigger_reload(game_id: Option<&str>) -> Result<Reload> {
    trigger_reload_after(game_id, &|| {})
}

/// Like [`trigger_reload`]; `before_keys` runs only when a key is about to be pressed.
pub fn trigger_reload_after(game_id: Option<&str>, before_keys: &dyn Fn()) -> Result<Reload> {
    let game_id = game_id.map_or_else(settings::active_game_id, str::to_owned);
    // A key would only reach whatever the game itself binds to it.
    if definitions::is_pak_game(&game_id) {
        return Ok(Reload::None);
    }
    activity::invalidate();
    activity::prepare(None);
    let control = efmr_control::control_for(&game_id);
    let by_keys = |with_eff| {
        before_keys();
        reload_by_keys(&game_id, control.as_ref(), with_eff).map(|()| Reload::Keys)
    };
    let Some(efmr) = &control else { return by_keys(false) };
    // EFF can run beside EFMR. The reload keys of the two need not be the same.
    let eff = match eff_control::control_for(&game_id).map(|eff| eff.reload()) {
        Some(Err(error)) if error.failure == Failure::NotRunning => None,
        Some(Err(error)) if error.is_unreachable() => return by_keys(true),
        reply => reply,
    };
    let reload = prefer_channel(
        || efmr.reload().map(|reply| ReloadReport { scripts: reply.scripts, failures: reply.failures, eff_failed: None }).map(Reload::Channel),
        |_| by_keys(false),
    )?;
    // EFMR is reloaded whatever became of EFF.
    let eff_failed = eff.transpose()?.map(|reply| reply.failed);
    Ok(match reload {
        Reload::Channel(report) => Reload::Channel(ReloadReport { eff_failed, ..report }),
        reload => reload,
    })
}

/// The key of a chord without its modifiers.
fn main_key(expression: &str) -> Option<String> {
    let pressed = HotkeyPayload::from_expression(expression).pressed;
    pressed.into_iter().find(|key| !key.is_modifier).map(|key| key.code)
}

fn reload_by_keys(game_id: &str, efmr: Option<&Control>, with_eff: bool) -> Result<()> {
    let command = config::read(|config| config.text("overlayAutoReloadCommand"));
    if command.trim().is_empty() {
        return Ok(());
    }
    if !is_managed(&command, KeyCommand::Reload) {
        if let Err(error) = run_command(command.trim()) {
            log::warn!("the reload command failed: {error:#}");
        }
        return Ok(());
    }
    // A key saved since the last reload works only after the next one.
    static LOG: RuntimeReader = RuntimeReader::new();
    let loaded = efmr
        .filter(|efmr| efmr.is_running())
        .and_then(|efmr| LOG.inspect(&efmr.root, &LocalRuntime::default(), None, false).reload_key);
    let custom = loader_hotkeys::custom_reload_keys(game_id, loaded.as_deref())?;
    let press = |binding: Option<&str>| {
        let payload = HotkeyPayload::from_expression(binding.unwrap_or_default());
        if payload.is_applicable() {
            return keys::press(&payload);
        }
        // 3DMigoto reloads on F10 whatever else is bound; EFMR has the one key.
        ensure!(efmr.is_none() || binding.is_none(), payload.unsupported_message());
        keys::press_reload()
    };
    press(custom.as_deref())?;
    // EFF tells its own keys apart by the main key alone, so the same one reloaded it already.
    if with_eff
        && let Some(companion) = loader_hotkeys::companion_reload_keys()
        && main_key(&companion) != main_key(custom.as_deref().unwrap_or("F10"))
    {
        press(Some(&companion))?;
    }
    Ok(())
}

/// Presses a Mod's hotkey, or runs the user's own command for it.
pub fn apply_hotkey(payload: &HotkeyPayload) -> Result<()> {
    ensure!(payload.is_applicable(), payload.unsupported_message());
    let template = config::read(|config| config.text("overlayHotkeyCommandTemplate"));
    ensure!(!template.trim().is_empty(), t!("backend.overlay.helper.hotkeyScriptMissing"));
    if is_managed(&template, KeyCommand::Hotkey) {
        return keys::press(payload);
    }
    run_command(&command_for(template.trim(), payload)).inspect_err(|error| log::warn!("the hotkey command failed: {error:#}"))
}

/// Fills the placeholders of a user's command.
fn command_for(template: &str, payload: &HotkeyPayload) -> String {
    /// `encodeURIComponent` leaves these.
    const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'!')
        .remove(b'~')
        .remove(b'*')
        .remove(b'\'')
        .remove(b'(')
        .remove(b')');
    let keys = payload.command_text();
    let display = if payload.display_keys.is_empty() { keys.clone() } else { payload.display_keys.join(" + ") };
    let raw = if payload.original.is_empty() { display.clone() } else { payload.original.clone() };
    let encoded = keys::encode(payload);
    template
        .replace("{keys}", &keys)
        .replace("{rawEncoded}", &utf8_percent_encode(&raw, COMPONENT).to_string())
        .replace("{displayEncoded}", &utf8_percent_encode(&display, COMPONENT).to_string())
        .replace("{hotkeyBase64}", &encoded)
        .replace("{keysBase64}", &encoded)
        .replace("{display}", &display)
        .replace("{raw}", &raw)
}

/// Runs a line as if it was typed into a console, without showing one.
fn run_command(command: &str) -> Result<()> {
    let output = Command::new("cmd.exe")
        // With /s exactly the outer quotes are taken off.
        .raw_arg(format!("/d /s /c \"{command}\""))
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let code = output.status.code().unwrap_or(-1);
        bail!(if text.is_empty() { t!("backend.overlay.helper.helperExitedWithCode", code = code) } else { text });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_users_command_gets_the_keys_in_every_form() {
        let payload = HotkeyPayload::from_expression("no_shift ctrl ]");
        let command = command_for("x {keys} \"{display}\" {raw}|{rawEncoded}|{displayEncoded}|{unknown} {keys}", &payload);
        assert_eq!(command, "x Ctrl+] \"Ctrl + ]\" no_shift ctrl ]|no_shift%20ctrl%20%5D|Ctrl%20%2B%20%5D|{unknown} Ctrl+]");
        assert_eq!(command_for("{hotkeyBase64}", &payload), keys::encode(&payload));
    }

    #[test]
    fn commands_run_as_typed_and_report_failure() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a b.txt");
        run_command(&format!("echo \"x y\"> \"{}\" & rem \"z\"", file.display())).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), "\"x y\"");
        assert!(run_command("echo gone 1>&2 & exit 3").unwrap_err().to_string().contains("gone"));
        assert!(run_command("exit 3").unwrap_err().to_string().contains('3'));
    }

    #[test]
    fn the_main_key_ignores_modifiers_and_spelling() {
        assert_eq!(main_key("no_modifiers VK_F10"), main_key("ctrl f10"));
        assert_ne!(main_key("F10"), main_key("F11"));
    }
}
