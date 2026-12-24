//! The tags a model suggested, collected per game for the people who keep the tag pool.

use std::sync::{Mutex, PoisonError};

use crate::{prelude::*, support::json_store};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SuggestedTags {
    pub all_tags: Vec<String>,
    pub pool_tags: Vec<String>,
    pub new_tags: Vec<String>,
    pub timestamp: String,
}

/// `docs\tags` beside the checkout or in the installation when somebody made it, else the profile.
fn file() -> PathBuf {
    let base = paths::repository().and_then(Path::parent).unwrap_or(paths::install_dir());
    let shared = base.join("docs").join("tags");
    let folder = if shared.is_dir() { shared } else { paths::profile_dir().join("dev").join("tags") };
    folder.join("ai-tag-suggestions.json")
}

pub fn save_suggested_tags(game_id: &str, character_name: &str, mod_name: &str, tags: SuggestedTags) -> Result<()> {
    static WRITER: Mutex<()> = Mutex::new(());
    let _writer = WRITER.lock().unwrap_or_else(PoisonError::into_inner);
    let file = file();
    let mut games: Value = json_store::read::<Map<_, _>>(&file).unwrap_or_default().into();
    games[game_id][character_name][mod_name] = serde_json::to_value(tags)?;
    json_store::write_pretty(&file, &games)
}
