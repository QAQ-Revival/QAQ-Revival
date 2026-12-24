//! What pages show and remember, without drawing it: names, groups, orders, filters and search.
//!
//! Lists of Mods and characters are shared and stay as the services gave them. Functions here
//! return positions in them, so a page recomputes its order without copying an entry.

pub mod batch;
pub mod categories;
pub mod character_list;
pub mod collections;
pub mod dates;
pub mod downloads;
pub mod efmr_keys;
pub mod gacha;
pub mod installs;
pub mod launch;
pub mod loaders;
pub mod mod_list;
pub mod names;
pub mod overlap;
pub mod presets;
pub mod publish;
pub mod saved_states;
pub mod search;
pub mod sections;
pub mod updates;
pub mod switches;

/// The name preferences are kept under while no game is active.
fn or_default(game_id: &str) -> &str {
    if game_id.is_empty() { "default" } else { game_id }
}
