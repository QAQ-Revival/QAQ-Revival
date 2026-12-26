//! Arknights: Endfield's loaders and settings.

use crate::{
    dialogs, games::endfield::{better, service}, install::xxmi, prelude::*,
};

pub use crate::games::endfield::{
    better::BetterStatus,
    control_pipe::ControlStatus,
    controls::{ControlGroup, ControlItem, ControlKind, ControlSource, ControlTarget, ControlUse, KeyTrigger, UseKind},
    eff::{EffForkUpdate, EffPaths, EffStatus},
    efmr::{EfmrPaths, EfmrStatus, EfmrUpdate, ProfileSettings},
    efmr_camera_pad::{self, CameraPad, PadField},
    efmr_control::LoadedScripts,
    efmr_diagnostics::{Diagnostic, DiagnosticChange, DiagnosticUpdate, Diagnostics},
    efmr_keys::{
        EfmrHotkeys, FixedBy, FrameworkAction, Inactive, KeyConflict, KeyEdit, KeyGroup, KeyLayout, KeyOrigin, KeyRow,
        KeySource, KeySubject, MenuState, ModKeyKind, ScriptState,
    },
    efmr_shortcuts::{self, Modifiers, Shortcut},
    efmr_weather::{self, Snow, Water},
    native_camera::{CameraAction, CameraFeature, CameraField, CameraSettings, CameraValue},
    native_runtime::{
        Comparison, HdrOffReason, HdrReport, HudReport, RuntimeBuild, RuntimeSnapshot, ScriptCounts, UidReport,
    },
    native_settings::{
        NameSettings, NativeOptions, OptionField, Place, ProfileChange, TEXTURE_SIZES, UidSettings, Visibility,
    },
    vulkan::{Check, ForkBuild, RuntimeChannel},
};

fn when_idle() -> Result<()> {
    ensure!(!xxmi::is_busy(), t!("settings.mi.busy"));
    Ok(())
}

pub fn be_status() -> Result<BetterStatus> {
    operation_log::run("be:status", (), || Ok(better::status()))
}

pub fn be_choose(automatic: bool) -> Result<()> {
    operation_log::run("be:choose", automatic, || {
        if automatic {
            return better::select(None);
        }
        let selected = dialogs::pick_file(&dialogs::PickOptions {
            title: t!("desktop.better.choose"),
            filters: vec![dialogs::FileFilter { name: "BetterEndfieldNext.exe".into(), extensions: vec!["exe".into()] }],
            ..Default::default()
        });
        if let Some(file) = selected {
            better::select(Some(&file))?;
        }
        Ok(())
    })
}

pub fn be_open() -> Result<()> {
    operation_log::run("be:open", (), better::open)
}

pub fn be_check() -> Result<()> {
    operation_log::run("be:check", (), better::check)
}

pub fn be_install() -> Result<()> {
    operation_log::run("be:install", (), better::install)
}

pub fn efmr_status() -> Result<EfmrStatus> {
    operation_log::run("efmr:status", (), || {
        when_idle()?;
        Ok(service::efmr().status())
    })
}

/// What the last start of the game logged. Nothing while EFMR is not installed. A long log takes a moment.
pub fn efmr_runtime() -> Result<Option<RuntimeSnapshot>> {
    operation_log::run("efmr:runtime", (), || {
        when_idle()?;
        Ok(service::efmr().runtime())
    })
}

/// Whether the game that EFMR's loader started still runs. Cheap.
pub fn efmr_is_running() -> bool {
    crate::games::endfield::efmr_control::control(&service::efmr().root).is_running()
}

pub fn efmr_diagnostics() -> Result<Diagnostics> {
    operation_log::run("efmr:diagnostics", (), || service::efmr().diagnostics())
}

pub fn efmr_set_diagnostic(change: DiagnosticChange) -> Result<DiagnosticUpdate> {
    operation_log::run("settings:efmr-diagnostic", change, || {
        when_idle()?;
        service::efmr().set_diagnostic(change)
    })
}

/// Changes what shows of the profile. The game takes it over on its next start or reload, as it does the
/// options and the camera.
pub fn efmr_set_uid(change: ProfileChange) -> Result<ProfileSettings> {
    operation_log::run("efmr:set-uid", (), || {
        when_idle()?;
        service::efmr().set_profile(change)
    })
}

/// Writes one option, or several that only make sense together, and returns all of them.
pub fn efmr_set_option(changes: &[(OptionField, String)]) -> Result<NativeOptions> {
    operation_log::run("efmr:set-option", (), || {
        when_idle()?;
        service::efmr().set_options(changes)
    })
}

/// Writes camera settings in one step and returns all of them.
pub fn efmr_set_camera(changes: &[(CameraField, CameraValue)]) -> Result<CameraSettings> {
    operation_log::run("efmr:set-camera", (), || {
        when_idle()?;
        service::efmr().set_camera(changes)
    })
}

/// Every key of EFMR, as saved and as the running game uses it.
pub fn efmr_hotkeys() -> Result<EfmrHotkeys> {
    operation_log::run("efmr:hotkeys", (), || {
        when_idle()?;
        service::efmr().hotkeys()
    })
}

/// The scripts the running game has loaded. `generation` is that of [`EfmrHotkeys`]; after a reload the
/// answer is an error that says to refresh.
pub fn efmr_loaded_scripts(generation: u32) -> Result<LoadedScripts> {
    operation_log::run("efmr:loaded-scripts", (), || {
        when_idle()?;
        service::efmr().loaded_scripts(generation)
    })
}

/// Downloads the newest package and replaces the installed files with it. The game has to be closed.
pub fn efmr_update() -> Result<EfmrUpdate> {
    operation_log::run("efmr:update", (), || {
        when_idle()?;
        service::efmr().update()
    })
}

pub fn efmr_install() -> Result<EfmrStatus> {
    operation_log::run("efmr:install", (), || {
        when_idle()?;
        service::efmr().install()
    })
}

pub fn eff_status() -> Result<EffStatus> {
    operation_log::run("eff:status", (), || {
        when_idle()?;
        service::eff().status()
    })
}

/// Installs EFF, or removes its files. Its Mods and settings stay.
pub fn eff_set_installed(installed: bool) -> Result<EffStatus> {
    operation_log::run("eff:set-installed", installed, || {
        when_idle()?;
        service::eff().set_installed(installed)
    })
}

pub fn eff_set_enabled(enabled: bool) -> Result<EffStatus> {
    operation_log::run("eff:set-enabled", enabled, || {
        when_idle()?;
        service::eff().switch(enabled)
    })
}

/// Leaves changing Mods to EFF's own panel.
pub fn eff_set_menu_only(enabled: bool) -> Result<EffStatus> {
    operation_log::run("eff:set-menu-only", enabled, || {
        when_idle()?;
        service::eff().set_menu_only(enabled)
    })
}

/// `Official` or `Fork`.
pub fn eff_set_channel(channel: RuntimeChannel) -> Result<EffStatus> {
    operation_log::run("eff:set-channel", channel, || {
        when_idle()?;
        service::eff().set_channel(channel)
    })
}

/// Takes the upstream's newest release.
pub fn eff_update() -> Result<EffStatus> {
    operation_log::run("eff:update", (), || {
        when_idle()?;
        service::eff().update()
    })
}

/// Takes the repaired build the fork released last.
pub fn eff_update_fork() -> Result<EffForkUpdate> {
    operation_log::run("eff:update-fork", (), || {
        when_idle()?;
        service::eff().update_fork()
    })
}
