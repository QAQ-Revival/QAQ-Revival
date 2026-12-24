//! Endfield's HDR and Vulkan runtime, picture enhancement, DLSS 5 and the 3D preview of Mods.

use crate::{
    games::{
        endfield::{hdr, preview3d, vulkan},
        enhance::service as enhance,
    },
    install::mi_forks::RuntimeBackend,
    prelude::*,
    task::CancelToken,
};

pub use crate::games::{
    endfield::{
        hdr::{HdrForkUpdate, HdrMode, HdrStatus, VulkanHdrState},
        native_hdr::{HdrCurve, Level, VulkanHdr, VulkanHdrChange},
        preview3d::{Controls, ModelInfo, Preview, Scene},
        vulkan::{BackendChange, Check, ForkBuild, RuntimeChannel, VulkanForkUpdate, VulkanStatus},
        vulkan_packages::OfficialUpdates,
    },
    enhance::{
        dlss5::{self, Dlss5Hotkey, Dlss5Parameter, Dlss5Values},
        driver_profile::{DlssFrames, DlssModel, DlssQuality, DriverChange, DriverChoices, DriverState, GlobalModel},
        optiscaler::{
            Blocked, Dlss5Panel, HostKind, LiveState, NeuralBlocked, NeuralRun, OptiScalerChange, OptiScalerSettings,
            OptiScalerStatus, Upscaler,
        },
        service::{DriverView, EnhanceView, GameFiles, ModelOffer},
    },
};

pub fn endfield_hdr_status() -> Result<HdrStatus> {
    hdr::status()
}

/// The outputs exclude each other. A change takes effect when the game starts next.
pub fn endfield_hdr_set_mode(mode: HdrMode) -> Result<HdrStatus> {
    hdr::set_mode(mode)
}

/// Tunes EFMR's output and returns its settings. Cheap enough for a slider; a running game reads them
/// on F10.
pub fn endfield_hdr_set_vulkan(change: &VulkanHdrChange) -> Result<VulkanHdr> {
    hdr::set_vulkan(change)
}

/// Installs or repairs RenoDX.
pub fn endfield_hdr_install() -> Result<HdrStatus> {
    hdr::install()
}

pub fn endfield_hdr_update_fork() -> Result<HdrForkUpdate> {
    hdr::update_fork()
}

pub fn efmi_vulkan_status() -> Result<VulkanStatus> {
    vulkan::status()
}

/// `confirmed` allows replacing a DLL the manager cannot bring back, see [`VulkanStatus::confirm_replace`].
pub fn efmi_set_backend(backend: RuntimeBackend, confirmed: bool) -> Result<BackendChange> {
    vulkan::set_backend(backend, confirmed)
}

/// Switches between the upstream's build and the repaired one while Vulkan is in use.
pub fn efmi_vulkan_set_channel(channel: RuntimeChannel) -> Result<BackendChange> {
    vulkan::set_channel(channel)
}

pub fn efmi_vulkan_update() -> Result<VulkanStatus> {
    vulkan::update()
}

pub fn efmi_vulkan_update_fork() -> Result<VulkanForkUpdate> {
    vulkan::update_fork()
}

pub fn enhance_status(game_id: &str) -> Result<EnhanceView> {
    enhance::status(game_id)
}

/// The model and multiplier NVIDIA's newest DLL offers on this card.
pub fn enhance_recommend(game_id: &str) -> Result<EnhanceView> {
    enhance::recommend(game_id)
}

pub fn enhance_set_driver(game_id: &str, change: &DriverChange) -> Result<EnhanceView> {
    enhance::set_driver(game_id, change)
}

/// A running game takes everything but another upscaler at once.
pub fn enhance_set_options(game_id: &str, change: &OptiScalerChange) -> Result<EnhanceView> {
    enhance::set_options(game_id, change)
}

/// Changes values of DLSS 5 alone. Cheap enough for a slider while it moves.
pub fn enhance_set_values(game_id: &str, values: &[(Dlss5Parameter, f64)]) -> Result<Dlss5Panel> {
    enhance::set_values(game_id, values)
}

/// Asks for the DLSS 5 model file. Nothing when the user picks none.
pub fn enhance_import_model(game_id: &str) -> Result<Option<EnhanceView>> {
    enhance::import_model(game_id)
}

/// Fetches the DLSS 5 model, about 180 MB, with its progress in the job list. Fails with the
/// cancellation error after [`enhance_cancel_download`].
pub fn enhance_download_model(game_id: &str) -> Result<EnhanceView> {
    enhance::download_model(game_id)
}

pub fn enhance_cancel_download() {
    enhance::cancel_download();
}

/// Switches DLSS 5 in the running game, for comparing. It lasts until the game ends.
pub fn enhance_set_live(game_id: &str, enabled: bool) -> Result<Dlss5Panel> {
    enhance::set_live(game_id, enabled)
}

pub fn enhance_set_hotkey(game_id: &str, hotkey: Dlss5Hotkey) -> Result<EnhanceView> {
    enhance::set_hotkey(game_id, hotkey)
}

/// What the running game says about DLSS 5. Cheap, for asking every second or two.
pub fn enhance_live(game_id: &str) -> Dlss5Panel {
    enhance::panel(game_id)
}

/// DLSS 5 of the current game, for the overlay.
pub fn get_dlss5() -> Dlss5Panel {
    enhance::overlay_panel()
}

/// What the overlay may change. Turning DLSS 5 on for good is the settings page's to do, where its
/// requirements are checked.
pub fn set_dlss5(live: Option<bool>, values: &[(Dlss5Parameter, f64)]) -> Result<Dlss5Panel> {
    enhance::overlay_set(live, values)
}

/// Opens the 3D preview of an EFMR Mod. Drop it to close the preview.
pub fn open_preview_3d(character: &str, mod_name: &str, cancel: &CancelToken) -> Result<Preview> {
    preview3d::open(character, mod_name, cancel)
}
