//! Folders archives are unpacked to before their contents are known.

use std::{
    env, fs,
    time::{Duration, SystemTime},
};

use crate::{market, prelude::*};

const KEPT: Duration = Duration::from_secs(24 * 60 * 60);

/// Creates `folder_name` (it starts with `.qaqm-`) in the download cache, on the drive of
/// `anchor` or in the system's temporary folder, whichever can be written first.
pub fn root_near(anchor: &Path, folder_name: &str) -> Result<PathBuf> {
    let drive = paths::resolve(anchor).ancestors().last().map(|root| root.join("QAQR_TempExtractCache"));
    let candidates = [
        Some(market::settings::cache_dir().join("QAQR_TempExtract")),
        drive,
        Some(env::temp_dir().join("QAQR_TempExtract")),
    ];
    let mut failure = None;
    for base in candidates.into_iter().flatten() {
        let folder = base.join(folder_name);
        let created = fs::create_dir_all(&base).and_then(|()| {
            remove_abandoned(&base);
            fs::create_dir_all(&folder)
        });
        match created {
            Ok(()) => return Ok(folder),
            Err(error) => {
                warn!("archives cannot be unpacked in {}: {error}", base.display());
                failure = Some(error);
            }
        }
    }
    let message = t!("backend.archives.temp.noWritableTempExtractDirectoryAvailable");
    Err(failure.map_or_else(|| Error::msg(message.clone()), |error| Error::new(error).context(message.clone())))
}

/// Folders of an import that never ended are gone after a day.
fn remove_abandoned(base: &Path) {
    let Ok(entries) = fs::read_dir(base) else { return };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|data| data.modified())
            .is_ok_and(|time| SystemTime::now().duration_since(time).is_ok_and(|age| age > KEPT));
        let ours = entry.file_name().to_string_lossy().to_lowercase().starts_with(".qaqm-");
        if old && ours && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Whether an unpacking program stopped because the drive is full.
pub fn is_disk_space_error(message: &str) -> bool {
    message.contains("空间不足") || message.to_lowercase().contains("not enough space")
}
