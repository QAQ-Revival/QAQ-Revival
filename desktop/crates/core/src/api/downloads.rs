//! The download list and where downloads are kept.
//!
//! Attachments of posts and MEGA shares are one list here; the calls for one task take its id,
//! whatever it is. [`DOWNLOADS`] tells about every change, a few times a second while something is
//! fetched.

pub use crate::market::{
    archive_downloads::AttachmentRequest,
    center::{DownloadList, ImportSource},
    download_task::{
        Cleared, DOWNLOADS, DownloadAction, DownloadEvent, DownloadFault, DownloadStatus, DownloadTask, Provider,
    },
    mega::task_manager::{MegaPick, MegaRequest},
    settings::DownloadSettings,
};
use crate::{
    market::{center, settings},
    prelude::*,
    system::files,
};

/// `attachmentTasks` and `megaRevivalTasks`.
pub fn download_tasks() -> DownloadList {
    center::list()
}

/// `attachmentDownload`. An error with a [`verify_url`](crate::api::sites::verify_url) asks the
/// user to visit the site first.
pub fn download_attachment(request: &AttachmentRequest) -> Result<DownloadTask> {
    let input = json!({ "source": request.source, "loader": request.loader, "gameId": request.post.game_id });
    operation_log::run("attachment:download", input, || center::download_attachment(request))
}

/// `megaRevivalDownload`. Returns a task for every share, with those that were in the list already.
pub fn download_mega(request: &MegaRequest) -> Result<Vec<DownloadTask>> {
    operation_log::run("mega:revival-download", json!({ "name": request.name }), || center::download_mega(request))
}

/// `attachmentControl` and `megaRevivalControl`.
pub fn control_download(task_id: &str, action: DownloadAction) -> Result<()> {
    operation_log::run("attachment:control", json!({ "id": task_id }), || center::control(task_id, action))
}

/// The same with the action `delete`. Files go to the recycle bin; when that fails the task stays.
pub fn delete_download(task_id: &str, delete_files: bool) -> Result<()> {
    operation_log::run("attachment:control", json!({ "id": task_id }), || center::delete(task_id, delete_files))
}

/// `attachmentClear` and `megaRevivalClear`: takes every ended task off the list.
pub fn clear_downloads(delete_files: bool) -> Result<Cleared> {
    operation_log::run("attachment:clear", (), || center::clear(delete_files))
}

/// `attachmentOpen` and `megaRevivalOpen`: shows the file in Explorer, or opens the folder.
pub fn open_download_folder(task_id: &str) -> Result<()> {
    operation_log::run("attachment:open", json!({ "id": task_id }), || {
        let path = center::location(task_id)?;
        if path.is_dir() { files::open_path(&path) } else { files::reveal(&path) }
    })
}

/// `downloadSourcePaths`: what to give the import scan to install a finished download, as often as
/// wanted. `loader` replaces the one picked for the download, `Some("")` leaves it to the import.
pub fn download_import_source(task_id: &str, loader: Option<&str>) -> Result<ImportSource> {
    operation_log::run("downloads:source-paths", json!({ "id": task_id, "loader": loader }), || center::import_source(task_id, loader))
}

/// `marketGetDownloadSettings`.
pub fn get_download_settings() -> DownloadSettings {
    settings::read()
}

/// `marketSelectDownloadCacheDir`: asks for a folder. Nothing when the user closed the dialog.
pub fn select_download_cache_dir() -> Result<Option<DownloadSettings>> {
    operation_log::choose("market:select-download-cache-dir", (), settings::select_cache_dir)
}

/// `marketResetDownloadCacheDir`.
pub fn reset_download_cache_dir() -> Result<DownloadSettings> {
    operation_log::run("market:reset-download-cache-dir", (), settings::reset_cache_dir)
}
