//! What the settings page does with the tuning presets.

use super::tuning::{Preset, Tuning};
use crate::prelude::*;

pub fn tuning() -> Result<Tuning> {
    todo!()
}

pub fn apply_tuning(_preset: Preset, _revision: &str) -> Result<Tuning> {
    todo!()
}

pub fn restore_tuning(_revision: &str) -> Result<Tuning> {
    todo!()
}

pub fn import_device_profile(_revision: &str) -> Result<Option<Tuning>> {
    todo!()
}
