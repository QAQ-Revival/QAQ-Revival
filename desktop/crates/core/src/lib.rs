//! Everything Mira does without a window.
//!
//! The crate is synchronous: functions block, and callers put them on a worker with
//! [`task::run`]. See `desktop/ARCHITECTURE.md`.

/// The desktop product name. Profile paths and update identifiers stay compatible with older installations.
pub const APP_NAME: &str = "Mira";

#[macro_use]
pub mod support;

pub use support::{config, dialogs, error, events, hash, i18n, jobs, json_store, logger, operation_log, paths, prefs, task};

pub mod prelude {
    pub use crate::support::{
        config::{self, Config, Fields, GameConfig},
        error::{Context as _, Error, Result, bail, coded, ensure, error_code, is_canceled},
        events::{Subscription, Topic},
        jobs::{self, JobHandle, JobProgress, JobSpec},
        operation_log, paths, prefs, task,
        task::CancelToken,
    };
    pub use crate::t;
    pub use log::{debug, error, info, warn};
    pub use serde::{Deserialize, Serialize};
    pub use serde_json::{Map, Value, json};
    pub use std::path::{Path, PathBuf};
}

pub mod api;
pub mod archives;
pub mod characters;
pub mod desktop;
pub mod developer;
pub mod fixes;
pub mod games;
pub mod helpers;
pub mod imports;
pub mod install;
pub mod market;
pub mod mods;
pub mod net;
pub mod overlay;
pub mod persist;
pub mod presets;
pub mod runtime;
pub mod system;
pub mod textures;
pub mod view;
