//! Tools for people who publish Mods.

pub mod access;
pub mod ai;
pub mod cloud;
pub mod export;
pub mod marked;
pub mod marked_move;
pub mod metadata;
pub mod naming;
pub mod naming_batch;
pub mod publish;
mod script;
pub mod tags;
pub mod uploads;

use base64::{Engine as _, prelude::BASE64_STANDARD};

pub use script::LogLevel;

use crate::{
    characters::images::{ImageSource, image_mime_type},
    games::settings,
    mods::preview_gallery,
    prelude::*,
};

/// The time as `Date.toISOString` writes it.
fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// The picture a Mod shows, read into memory.
struct Cover {
    file_name: String,
    /// `png`, `jpg` and so on.
    extension: String,
    bytes: Vec<u8>,
}

impl Cover {
    fn of(mod_folder: &Path) -> Result<Option<Self>> {
        let Some(image) = preview_gallery::find_preview_image(mod_folder, &Default::default()) else { return Ok(None) };
        let file = match &image {
            // The user's own choice, which is in no file.
            ImageSource::Mod { owner, .. } => {
                let Some(stored) = preview_gallery::stored_image(owner)? else { return Ok(None) };
                let file_name = format!("preview.{}", stored.format);
                return Ok(Some(Self { file_name, extension: stored.format, bytes: stored.bytes }));
            }
            ImageSource::File { path, .. } => path.clone(),
            ImageSource::Remote { .. } => image.ensure()?,
        };
        let text = |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
        Ok(Some(Self { file_name: text(file.file_name()), extension: text(file.extension()), bytes: std::fs::read(&file)? }))
    }

    fn mime_type(&self) -> &'static str {
        image_mime_type(&self.extension)
    }

    fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime_type(), BASE64_STANDARD.encode(&self.bytes))
    }
}

/// The Mods folders of the active game: character, Mod folder and the id the market knows it by.
/// Mods that did not come from the market have none.
fn local_mods() -> Result<Vec<LocalMod>> {
    let root = settings::existing_mods_path(&settings::active_game_id())?;
    let folders = |folder: &Path| -> Vec<(String, PathBuf)> {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        let folders = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
        folders.map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path())).collect()
    };
    let mut mods = Vec::new();
    for (character, folder) in folders(&root) {
        for (name, path) in folders(&folder) {
            let id = std::fs::read_to_string(path.join(".qaqmod_id")).ok();
            let id = id.and_then(|id| id.trim().parse().ok()).filter(|id| *id > 0);
            mods.push(LocalMod { character: character.clone(), name, path, market_id: id });
        }
    }
    Ok(mods)
}

struct LocalMod {
    character: String,
    /// The folder's name.
    name: String,
    path: PathBuf,
    market_id: Option<u64>,
}
