//! Wuthering Waves' engine tuning, DX12 add-on and wish history.

pub use crate::games::wuwa::{
    dx12::{Dx12Channel, Dx12ChannelState, Dx12Check, Dx12Paths, Dx12Status, ForkBuild, ForkUpdate},
    dx12::components::{Dx12Component, Dx12Source, Dx12Update, Dx12Updates, Origin},
    gacha::{FailedPool, FiveStar, POOL_IDS, PoolSummary, Record, Region, Snapshot, Summary, pool_name},
    gacha_service::{GACHA_PROGRESS, GachaExport, GachaProgress, GachaProgressChanged, GachaState},
    tuning::{Preset, PresetInfo, Tuning, TuningPaths, TuningValues},
};
use crate::{
    games::wuwa::{dx12, gacha_service, service},
    prelude::*,
};

pub fn wuwa_get_tuning() -> Result<Tuning> {
    operation_log::run("wuwa:get-tuning", (), service::tuning)
}

/// `revision` is the one of the state the user chose from.
pub fn wuwa_apply_tuning(preset: Preset, revision: &str) -> Result<Tuning> {
    operation_log::run("wuwa:apply-tuning", (), || service::apply_tuning(preset, revision))
}

/// Undoes the last change.
pub fn wuwa_restore_tuning(revision: &str) -> Result<Tuning> {
    operation_log::run("wuwa:restore-tuning", (), || service::restore_tuning(revision))
}

/// Asks for a `DeviceProfiles.ini` and installs it. Nothing when the user backed out.
pub fn wuwa_import_device_profile(revision: &str) -> Result<Option<Tuning>> {
    operation_log::run("wuwa:import-device-profile", (), || service::import_device_profile(revision))
}

pub fn wuwa_dx12_status() -> Result<Dx12Status> {
    operation_log::run("wuwa:dx12-status", (), || dx12::status())
}

pub fn wuwa_dx12_set_enabled(enabled: bool) -> Result<Dx12Status> {
    operation_log::run("wuwa:dx12-set-enabled", enabled, || dx12::set_enabled(enabled))
}

pub fn wuwa_dx12_update_component(component: Dx12Component) -> Result<Dx12Status> {
    operation_log::run("wuwa:dx12-update-component", component, || dx12::update_component(component))
}

pub fn wuwa_dx12_set_channel(channel: Dx12Channel) -> Result<Dx12Status> {
    operation_log::run("wuwa:dx12-set-channel", channel, || dx12::set_channel(channel))
}

pub fn wuwa_dx12_update_fork() -> Result<Dx12Status> {
    operation_log::run("wuwa:dx12-update-fork", (), || dx12::update_fork())
}

/// Before the user agreed, or after [`wuwa_gacha_close`], only `authorized` is set.
pub fn wuwa_gacha_state() -> GachaState {
    gacha_service::state()
}

/// Consent lasts until [`wuwa_gacha_close`] and is never saved. Every method below needs it.
pub fn wuwa_gacha_authorize(accepted: bool) -> Result<GachaState> {
    operation_log::run("wuwa:gacha-authorize", (), || gacha_service::authorize(accepted))
}

/// Ends the consent and a running request. Call it when the window that asked is closed.
pub fn wuwa_gacha_close() {
    gacha_service::revoke();
}

/// Reads the address from the logs of the configured game.
pub fn wuwa_gacha_extract() -> Result<GachaState> {
    operation_log::run("wuwa:gacha-extract", (), gacha_service::extract)
}

/// Asks for the game's folder and reads the address from its logs. Nothing when the user backed out.
pub fn wuwa_gacha_choose_folder() -> Result<Option<GachaState>> {
    operation_log::run("wuwa:gacha-choose-folder", (), gacha_service::choose_folder)
}

/// Asks for a log and reads the address from it. Nothing when the user backed out.
pub fn wuwa_gacha_choose_log() -> Result<Option<GachaState>> {
    operation_log::run("wuwa:gacha-choose-log", (), gacha_service::choose_log)
}

/// Asks the game's server for all pools. Fails with a cancellation when stopped; earlier records
/// stay then, and also when no pool answered with any.
pub fn wuwa_gacha_fetch(url: &str) -> Result<GachaState> {
    operation_log::run("wuwa:gacha-fetch", (), || gacha_service::fetch(url))
}

pub fn wuwa_gacha_cancel() {
    gacha_service::cancel();
}

/// Asks for exported records and takes them over. Nothing when the user backed out.
pub fn wuwa_gacha_import() -> Result<Option<GachaState>> {
    operation_log::run("wuwa:gacha-import", (), gacha_service::import)
}

/// The checked address for the page to put on the clipboard, from `url` or, when that is empty, the current one.
pub fn wuwa_gacha_copy(url: &str) -> Result<String> {
    operation_log::run("wuwa:gacha-copy", (), || gacha_service::address(url))
}

/// Asks where to and saves an export. Nothing when the user backed out.
pub fn wuwa_gacha_export(format: GachaExport, url: &str) -> Result<Option<PathBuf>> {
    operation_log::run("wuwa:gacha-export", (), || gacha_service::export(format, url))
}
