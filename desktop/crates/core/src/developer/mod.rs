//! Tools for people who publish Mods.

pub mod access;
pub mod ai;
pub mod cloud;
pub mod export;
pub mod marked;
pub mod marked_move;
pub mod metadata;
pub mod naming;
pub mod publish;
mod script;
pub mod tags;

pub use script::LogLevel;

/// The time as `Date.toISOString` writes it.
fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
