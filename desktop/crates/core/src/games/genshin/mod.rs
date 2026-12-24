//! Genshin Impact: the environment check, the anti-error session and its catalogs.

pub mod anticrash;
pub mod catalog;
pub mod diagnostics;
mod firewall;
mod junction;
pub mod service;

pub const GAME_ID: &str = "genshin-impact";
