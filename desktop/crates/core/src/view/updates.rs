//! The list of newer versions behind the update button and its badges.
//!
//! One entry per version row. The list has every variant, also those that are not on screen;
//! nothing is switched to fill it.

use crate::{
    api::graphics,
    games::{
        endfield::{hdr::HdrStatus, vulkan::{RuntimeChannel, VulkanStatus}},
        wuwa::{
            dx12::{self, Dx12Status},
            dx12_components::Dx12Component,
        },
    },
    install::component_updates::PackageUpdates,
    prelude::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateChannel {
    Official,
    Fork,
}

/// What brings a version row up to date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateAction {
    VulkanOfficial,
    VulkanFork,
    /// Puts back the bundled build over an older one.
    VulkanReinstallFork,
    HdrFork,
    Dx12Component(Dx12Component),
    Dx12Fork,
}

impl UpdateAction {
    /// Does it. Read the status of the item's source again afterwards.
    pub fn run(self) -> Result<()> {
        match self {
            Self::VulkanOfficial => graphics::efmi_vulkan_update().map(drop),
            Self::VulkanFork => graphics::efmi_vulkan_update_fork().map(drop),
            Self::VulkanReinstallFork => graphics::efmi_vulkan_set_channel(RuntimeChannel::Fork).map(drop),
            Self::HdrFork => graphics::endfield_hdr_update_fork().map(drop),
            Self::Dx12Component(component) => dx12::update_component(component).map(drop),
            Self::Dx12Fork => dx12::update_fork().map(drop),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateItem {
    pub id: &'static str,
    /// The status it was read from, `vulkan`, `hdr` or `dx12`.
    pub source: &'static str,
    pub name: &'static str,
    /// Nothing for a component with a single line of versions.
    pub channel: Option<UpdateChannel>,
    pub local: String,
    pub latest: String,
    pub action: UpdateAction,
    /// The settings page that shows it.
    pub section: &'static str,
}

const LOADER_PAGE: &str = "loader-components";

pub fn vulkan(status: &VulkanStatus) -> Vec<UpdateItem> {
    let item = |id, channel, local, latest, action| UpdateItem {
        id,
        source: "vulkan",
        name: "XXMI-Libs",
        channel: Some(channel),
        local,
        latest,
        action,
        section: LOADER_PAGE,
    };
    let mut items = Vec::new();
    if status.updates.update_available {
        let latest = status.updates.available.clone().unwrap_or_default();
        let action = UpdateAction::VulkanOfficial;
        items.push(item("vulkan-official", UpdateChannel::Official, status.official_version.clone(), latest, action));
    }
    let outdated = status.channel == Some(RuntimeChannel::Outdated);
    let released = status.fork_updates.update_available;
    if released || outdated {
        let bundled = status.fork.as_ref().and_then(|fork| fork.version.clone()).unwrap_or_default();
        let local = if outdated { t!("settings.efmiVulkan.kinds.outdated") } else { bundled.clone() };
        // A released build is downloaded; a file older than the bundled build is replaced from it.
        let (latest, action) = if released {
            (status.fork_updates.latest.clone().unwrap_or_default(), UpdateAction::VulkanFork)
        } else {
            (bundled, UpdateAction::VulkanReinstallFork)
        };
        items.push(item("vulkan-fork", UpdateChannel::Fork, local, latest, action));
    }
    items
}

/// The row of a fork's released build, when there is a newer one.
fn released(updates: &PackageUpdates) -> Option<String> {
    updates.update_available.then(|| updates.latest.clone().unwrap_or_default())
}

pub fn hdr(status: &HdrStatus) -> Option<UpdateItem> {
    Some(UpdateItem {
        id: "hdr",
        source: "hdr",
        name: "RenoDX + ReShade",
        channel: None,
        latest: released(&status.fork_updates)?,
        local: status.available.as_ref().and_then(|build| build.version.clone()).unwrap_or_default(),
        action: UpdateAction::HdrFork,
        section: "endfield-hdr",
    })
}

pub fn dx12(status: &Dx12Status) -> Vec<UpdateItem> {
    let mut items = Vec::new();
    let components = [
        (Dx12Component::Addon, "addon-official", Some(UpdateChannel::Official)),
        (Dx12Component::Reshade, "reshade-official", None),
    ];
    for (component, id, channel) in components {
        let Some(update) = status.updates.components.get(&component).filter(|update| update.update_available) else {
            continue;
        };
        let latest = update.available_version.clone().unwrap_or_else(|| update.bundled_version.clone());
        items.push(UpdateItem {
            id,
            source: "dx12",
            name: component.name(),
            channel,
            local: update.current_version.clone(),
            latest,
            action: UpdateAction::Dx12Component(component),
            section: LOADER_PAGE,
        });
    }
    if let Some(latest) = released(&status.channel.fork_updates) {
        items.push(UpdateItem {
            id: "addon-fork",
            source: "dx12",
            name: Dx12Component::Addon.name(),
            channel: Some(UpdateChannel::Fork),
            local: status.channel.fork.as_ref().map(|build| build.version.clone()).unwrap_or_default(),
            latest,
            action: UpdateAction::Dx12Fork,
            section: LOADER_PAGE,
        });
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        games::endfield::{vulkan::ForkBuild, vulkan_packages::OfficialUpdates},
        install::mi_forks::RuntimeBackend,
    };

    #[test]
    fn an_old_file_is_replaced_from_the_bundled_build_unless_a_newer_one_was_released() {
        let mut status = VulkanStatus {
            backend: RuntimeBackend::Vulkan,
            enabled: true,
            channel: Some(RuntimeChannel::Fork),
            ready: true,
            checks: Vec::new(),
            confirm_replace: false,
            official_version: "2.0.0".into(),
            fork: Some(ForkBuild { version: Some("2.0.0.3".into()), build: String::new() }),
            updates: OfficialUpdates::default(),
            fork_updates: PackageUpdates::default(),
            mi_root: None,
            game_path: None,
        };
        assert!(vulkan(&status).is_empty());
        status.channel = Some(RuntimeChannel::Outdated);
        let items = vulkan(&status);
        assert_eq!((items[0].latest.as_str(), items[0].action), ("2.0.0.3", UpdateAction::VulkanReinstallFork));
        status.fork_updates = PackageUpdates { latest: Some("2.0.0.4".into()), update_available: true, ..Default::default() };
        let items = vulkan(&status);
        assert_eq!((items[0].latest.as_str(), items[0].action), ("2.0.0.4", UpdateAction::VulkanFork));
        assert_eq!(items[0].local, t!("settings.efmiVulkan.kinds.outdated"));
    }
}
