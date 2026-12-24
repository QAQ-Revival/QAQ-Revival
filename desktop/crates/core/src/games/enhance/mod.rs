//! Picture enhancement of a game: NVIDIA's own overrides in the driver profile, and OptiScaler for
//! what a driver cannot add (XeSS, DLSS 5).

pub mod dlss5;
pub mod dlss_files;
pub mod driver_profile;
pub mod model_download;
pub mod nvapi;
pub mod optiscaler;
mod optiscaler_ini;
pub mod service;
pub mod signature;
