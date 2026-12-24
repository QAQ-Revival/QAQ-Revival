//! Reading, repairing and saving `config.json`, `config/store.cjs`.

use anyhow::Result;

use super::config::Config;

/// The saved configuration over the defaults, or the backup when the file is damaged.
pub(super) fn load() -> Config {
    todo!()
}

pub(super) fn save(_config: &mut Config) -> Result<()> {
    todo!()
}

pub(super) fn initialize() -> Result<Config> {
    todo!()
}
