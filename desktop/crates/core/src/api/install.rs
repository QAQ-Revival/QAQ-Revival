//! The loaders' components and game updates: versions, installing, switching and updating.

use std::collections::BTreeMap;

use crate::{games::updates, install::xxmi, prelude::*};

pub use crate::{
    games::updates::{
        ClientRegion, ClientState, ClientVersion, GAME_UPDATES_CHANGED, GameUpdates, UpdateItem, UpdateSource,
    },
    install::{
        component_updates::PackageUpdates,
        xxmi::{
            COMPONENTS_CHANGED, ComponentSource, ComponentsChanged, ForkUpdate, IMPORTER_PROGRESS, ImporterComponent,
            ImporterPart, ImporterProgress, ImporterStage, ImporterStatus, LocalBuild, LocalKind, OfficialRelease,
            OfficialUpdate, RepairedBuild, Variant,
        },
    },
};

/// The importer of a game with one: what is installed and what the last check found.
pub fn importer_status(game_id: &str) -> Result<ImporterStatus> {
    operation_log::run("xxmi:status", game_id, || xxmi::status(game_id))
}

pub fn importer_install(game_id: &str) -> Result<()> {
    operation_log::run("xxmi:install", game_id, || xxmi::install(game_id))
}

/// Uses the official or the repaired build. `confirmed` allows replacing files the manager cannot bring back, see
/// [`ImporterComponent::confirm_replace`].
pub fn importer_switch(game_id: &str, part: ImporterPart, variant: Variant, confirmed: bool) -> Result<()> {
    operation_log::run("xxmi:fork-switch", json!({ "gameId": game_id }), || {
        xxmi::change(game_id, part, variant, confirmed)
    })
}

pub fn importer_update_official(game_id: &str, part: ImporterPart) -> Result<OfficialUpdate> {
    operation_log::run("xxmi:update-official", json!({ "gameId": game_id }), || xxmi::update_official(game_id, part))
}

pub fn importer_update_fork(game_id: &str, part: ImporterPart) -> Result<ForkUpdate> {
    operation_log::run("xxmi:fork-update", json!({ "gameId": game_id }), || xxmi::update_fork(game_id, part))
}

/// The record of the last check, without a new one.
pub fn game_update_state(game_id: &str) -> Result<GameUpdates> {
    operation_log::run("game-updates:state", game_id, || updates::state(game_id))
}

/// Checks the client and all components. Without `manual` only when the last check is an hour old.
pub fn game_update_check(game_id: &str, manual: bool) -> Result<GameUpdates> {
    operation_log::run("game-updates:check", json!({ "gameId": game_id }), || updates::check(game_id, manual))
}

pub fn game_update_configure(game_id: &str, enabled: bool, region: ClientRegion) -> Result<GameUpdates> {
    operation_log::run("game-updates:configure", json!({ "gameId": game_id, "enabled": enabled }), || {
        updates::configure(game_id, enabled, region)
    })
}

/// The client and update rows from one read of the installed client.
pub fn game_update_overview(game_id: &str) -> Result<(GameUpdates, Vec<UpdateItem>)> {
    let state = game_update_state(game_id)?;
    let items = updates::available_for(game_id, Ok(state.clone()));
    Ok((state, items))
}

pub fn check_shared_package(game_id: &str) -> Result<String> {
    operation_log::run("game-updates:check-package", game_id, || updates::check_shared(game_id))
}

/// Everything of a game with a newer version.
pub fn game_updates_available(game_id: &str) -> Vec<UpdateItem> {
    updates::available(game_id)
}

/// How many updates the last checks found, by game.
pub fn game_update_counts() -> BTreeMap<String, usize> {
    updates::stored_counts()
}

/// Installs one item of [`game_updates_available`] by its id.
pub fn game_update_apply(game_id: &str, item: &str) -> Result<()> {
    operation_log::run("game-updates:apply", json!({ "gameId": game_id, "id": item }), || {
        updates::update(game_id, item)
    })
}
