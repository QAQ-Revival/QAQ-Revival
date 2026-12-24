//! EFF's side of the control pipe, `native/eff/docs/control-pipe.md`.

use super::{
    control_pipe::{Control, Spec},
    service,
};
use crate::{games::definitions::ENDFIELD, prelude::*};

pub static SPEC: Spec = Spec {
    name: "EFF",
    prefix: "eff/1",
    pipe_name: r"\\.\pipe\EFF.Control.",
    status_file: "loader-status.json",
    runtime_file: "eff.dll",
    // EFF numbers releases with three parts; the pipe arrived with a fourth.
    read_version: |bytes| {
        let version = super::eff::runtime_version(bytes)?;
        Some(if version.split('.').count() == 3 { version + ".0" } else { version })
    },
    first_version: [2, 0, 35, 14],
    // Hiding and showing go through a reload in EFF.
    long: &["reload", "mods"],
    texts: "backend.eff.control",
};

pub fn control(root: impl Into<PathBuf>) -> Control {
    Control::new(&SPEC, root)
}

/// The control of EFF when it is installed and switched on for this game.
pub fn control_for(game_id: &str) -> Option<Control> {
    let eff = service::eff();
    (game_id == ENDFIELD && eff.is_switched_on()).then(|| control(paths::data_root().join("EFF")))
}
