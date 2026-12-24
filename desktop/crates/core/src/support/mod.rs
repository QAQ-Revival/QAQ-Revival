//! What every other module stands on.

#[macro_use]
pub mod i18n;
mod chromium_storage;
pub mod collate;
pub mod config;
mod config_file;
pub mod dialogs;
pub mod error;
pub mod events;
pub mod hash;
pub mod history;
pub mod jobs;
pub mod js;
pub mod json_store;
pub mod logger;
pub mod operation_log;
pub mod paths;
pub mod prefs;
pub mod task;
#[cfg(test)]
pub mod testing;
