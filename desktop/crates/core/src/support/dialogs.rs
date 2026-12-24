//! Questions a service asks the user in the middle of its work, Electron's `dialog`.
//!
//! They block the calling worker until answered. File pickers are the system's; messages are
//! drawn by the window through the [`Host`] it registers.

use std::{path::PathBuf, sync::OnceLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MessageKind {
    #[default]
    Info,
    Question,
    Warning,
    Error,
}

/// Electron's `showMessageBox` options.
#[derive(Clone, Debug, Default)]
pub struct Message {
    pub kind: MessageKind,
    pub title: String,
    pub message: String,
    pub detail: String,
    /// The answers, left to right. Empty means one button that closes the message.
    pub buttons: Vec<String>,
    pub default_id: usize,
    /// The answer when the dialog is dismissed.
    pub cancel_id: usize,
}

pub trait Host: Send + Sync {
    /// Shows the message and returns the index of the chosen button.
    fn show(&self, message: Message) -> usize;
}

static HOST: OnceLock<Box<dyn Host>> = OnceLock::new();

pub fn set_host(host: impl Host + 'static) {
    let _ = HOST.set(Box::new(host));
}

/// Without a window, as in tests, a message is answered as if dismissed.
pub fn show(message: Message) -> usize {
    match HOST.get() {
        Some(host) => host.show(message),
        None => message.cancel_id,
    }
}

/// Asks before going on. `action` names the button that agrees.
pub fn confirm(kind: MessageKind, title: impl Into<String>, detail: impl Into<String>, action: impl Into<String>) -> bool {
    show(Message {
        kind,
        title: title.into(),
        detail: detail.into(),
        buttons: vec![crate::t!("common.actions.cancel"), action.into()],
        default_id: 1,
        cancel_id: 0,
        ..Default::default()
    }) == 1
}

#[derive(Clone, Debug, Default)]
pub struct FileFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct PickOptions {
    pub title: String,
    pub default_path: Option<PathBuf>,
    pub filters: Vec<FileFilter>,
}

fn picker(options: &PickOptions) -> rfd::FileDialog {
    let mut dialog = rfd::FileDialog::new().set_title(&options.title);
    if let Some(path) = &options.default_path {
        if path.is_dir() {
            dialog = dialog.set_directory(path);
        } else {
            if let Some(folder) = path.parent().filter(|folder| folder.is_dir()) {
                dialog = dialog.set_directory(folder);
            }
            if let Some(name) = path.file_name() {
                dialog = dialog.set_file_name(name.to_string_lossy());
            }
        }
    }
    for filter in &options.filters {
        dialog = dialog.add_filter(&filter.name, &filter.extensions);
    }
    dialog
}

pub fn pick_file(options: &PickOptions) -> Option<PathBuf> {
    picker(options).pick_file()
}

pub fn pick_files(options: &PickOptions) -> Vec<PathBuf> {
    picker(options).pick_files().unwrap_or_default()
}

pub fn pick_folder(options: &PickOptions) -> Option<PathBuf> {
    picker(options).pick_folder()
}

pub fn save_file(options: &PickOptions) -> Option<PathBuf> {
    picker(options).save_file()
}
