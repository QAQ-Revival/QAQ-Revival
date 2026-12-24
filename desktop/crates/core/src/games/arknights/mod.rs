//! Arknights: a library filed by item, part and version, deployed as rebuilt game bundles.

pub const GAME: &str = "arknights";

pub mod appearance;
pub mod art;
pub mod art_cover;
pub mod bundle_cache;
pub mod bundle_selection;
pub mod catalog;
pub mod comparison_window;
pub mod component;
pub mod content_types;
pub mod cursor;
pub mod deployment;
pub mod effective_preview;
pub mod files;
pub mod filing;
pub mod game_bundles;
pub mod import_pc;
pub mod import_review;
pub mod launch_option;
pub(crate) mod character_library;
pub mod layout;
pub mod library;
pub mod library_cache;
pub mod migration;
pub mod names;
pub mod operators;
pub mod part_counts;
pub mod placement;
pub mod preview;
pub mod preview_worker;
pub mod quality;
pub mod reload;
pub mod resource_groups;
pub mod service;
pub mod settings_migration;
pub mod stat;
pub mod story_index;
pub mod subjects;
#[cfg(test)]
mod testing;
pub mod thumbnails;
pub mod upkeep;
mod worker;
pub mod view;
