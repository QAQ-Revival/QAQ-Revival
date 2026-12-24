//! EFMR's side of the control pipe, `native/efmr/docs/control.md`.

use super::{
    control_pipe::{Connection, Control, ControlError, Failure, Spec},
    efmr_keys::HotkeySnapshot,
};
use crate::{games::settings, install::mi_forks, prelude::*};

pub static SPEC: Spec = Spec {
    name: "EFMR",
    prefix: "efmr/1",
    pipe_name: r"\\.\pipe\EFMR.Control.",
    status_file: "loader-status.json",
    runtime_file: "efmr.dll",
    read_version: mi_forks::pe_version,
    first_version: [1, 1, 0, 248],
    long: &["reload"],
    texts: "backend.efmr.control",
};

/// The scripts of one loaded set, relative to EFMR's folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedScripts {
    pub generation: u32,
    pub files: Vec<String>,
}

pub fn control(root: impl Into<PathBuf>) -> Control {
    Control::new(&SPEC, root)
}

/// Every binding of the running game with its file and what it lost to. Older runtimes do not know the
/// command.
pub(super) fn hotkeys(control: &Control) -> std::result::Result<Option<HotkeySnapshot>, ControlError> {
    let reply = control.session(|connection| connection.request("hotkeys", &[])?.accepted(&SPEC))?;
    // An answer of another form is no snapshot, but the game did answer.
    Ok(reply.read(&SPEC).ok())
}

/// The scripts the game has loaded, all pages in one connection.
pub(super) fn loaded_scripts(control: &Control, generation: u32) -> std::result::Result<LoadedScripts, ControlError> {
    control.session(|connection| read_files(connection, generation))
}

fn read_files(connection: &mut Connection, generation: u32) -> std::result::Result<LoadedScripts, ControlError> {
    #[derive(Deserialize)]
    struct Page {
        generation: Option<u32>,
        files: Vec<String>,
        /// Where the next page starts. The numbers have no other meaning.
        next: Option<u32>,
    }
    let mut files: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut offset = 0;
    loop {
        let page: Page =
            connection.request("files", &[&generation.to_string(), &offset.to_string()])?.read(&SPEC)?;
        if page.generation != Some(generation) {
            return Err(SPEC.error(Failure::Remote { error: "stale".into(), reason: None, detail: None }));
        }
        if page.next.is_some_and(|next| next <= offset) || !page.files.iter().all(|file| is_relative(file)) {
            return Err(SPEC.error(Failure::Protocol));
        }
        // The first spelling of a path stands.
        files.extend(page.files.iter().map(|file| file.replace('/', "\\")).filter(|file| seen.insert(file.to_lowercase())));
        match page.next {
            Some(next) => offset = next,
            None => return Ok(LoadedScripts { generation, files }),
        }
    }
}

fn is_relative(file: &str) -> bool {
    !file.is_empty()
        && !file.starts_with(['/', '\\'])
        && !file.contains([':', '\0'])
        && file.split(['/', '\\']).all(|part| part != "..")
}

/// The control of a game whose loader is EFMR.
pub fn control_for(game_id: &str) -> Option<Control> {
    let loader = settings::primary_loader(game_id).filter(|loader| loader.id == "efmr")?;
    Some(control(paths::data_root().join(loader.data_root?)))
}
