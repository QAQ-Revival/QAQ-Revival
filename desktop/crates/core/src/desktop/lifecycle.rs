//! What happens before the first window and after the last one.

use anyhow::Result;

use crate::{
    runtime::path_report,
    support::{
        config::{self, Fields},
        i18n, logger,
    },
};

/// Opens the log, reads the configuration and selects the language. Call it once the profile
/// belongs to this process, before anything of another module.
pub fn initialize() -> Result<()> {
    logger::initialize();
    config::initialize()?;
    i18n::set_language(&config::read(|config| config.text("language")));
    Ok(())
}

/// Call it when the games are configured, for tools that look for the manager's folders.
pub fn started() {
    path_report::write();
}

/// Writes what is still waiting. Call it last.
pub fn finish() {
    crate::mods::store::close();
    logger::history().flush();
}
