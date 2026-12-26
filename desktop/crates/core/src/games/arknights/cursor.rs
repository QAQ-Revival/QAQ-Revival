//! The game's cursor pictures, replaced so that the system's cursor shows.
//!
//! `ArknightsSystemCursor.Cli.exe` does it and keeps the originals in the state folder.

use std::time::Duration;

use super::{
    component, files,
    launch_option::configured_game,
    service,
    worker::{self, Run},
};
use crate::prelude::*;

const PROGRAM: &str = "cursor/ArknightsSystemCursor.Cli.exe";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorMode {
    Game,
    System,
    Missing,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CursorStatus {
    pub game_path: PathBuf,
    pub mode: CursorMode,
    pub enabled: bool,
    pub supported: bool,
    pub game_running: bool,
    pub resource_count: usize,
    pub backup_directory: String,
    /// How many files the last change touched.
    pub changed_files: usize,
}

/// What the program answers.
#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct Answer {
    success: bool,
    error: Option<String>,
    status: Option<Report>,
    changed_files: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Report {
    mode: CursorMode,
    game_running: bool,
    game_directory: String,
    #[serde(default)]
    resources: Option<Vec<Value>>,
    #[serde(default)]
    state_directory: Option<String>,
}

struct Target {
    game: PathBuf,
    state: PathBuf,
}

fn target() -> Result<Target> {
    let game = configured_game()?;
    let state = service::paths().root.join("SystemCursor");
    files::assert_outside_game(&state, Some(&game))?;
    Ok(Target { game, state })
}

fn program() -> Result<PathBuf> {
    let package = component::package().map_err(|_| crate::error::anyhow!(t!("arknights.cursor.componentMissing")))?;
    drop(package);
    let resolve = |name: &str| {
        component::resolve_file(name).map_err(|_| crate::error::anyhow!(t!("arknights.cursor.componentInvalid")))
    };
    resolve(&format!("{PROGRAM}.config"))?;
    resolve(PROGRAM)
}

fn command(action: &str, target: &Target) -> Result<CursorStatus> {
    let program = program()?;
    let folder = target.game.parent().unwrap_or(&target.game);
    let (game, state) = (folder.to_string_lossy(), target.state.to_string_lossy());
    let answer = worker::run(Run {
        measure: None,
        program: &program,
        arguments: &[action, "--game-dir", &game, "--state-dir", &state, "--json"],
        input: String::new(),
        timeout: Duration::from_secs(120),
        reporting: false,
        max_output: 1 << 20,
        cancel: None,
        on_line: None,
    })?;
    let failed = || t!("arknights.cursor.operationFailed");
    let text = String::from_utf8_lossy(&answer.output);
    let found: Answer = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| crate::error::anyhow!(failed()))?;
    if answer.code != Some(0) || !found.success {
        bail!(found.error.filter(|error| !error.is_empty()).unwrap_or_else(failed));
    }
    let report = found.status.filter(|status| paths::same(&status.game_directory, folder));
    let report = report.with_context(|| t!("arknights.cursor.componentInvalid"))?;
    Ok(CursorStatus {
        game_path: target.game.clone(),
        mode: report.mode,
        enabled: matches!(report.mode, CursorMode::System | CursorMode::Missing),
        supported: report.mode != CursorMode::Unsupported,
        game_running: report.game_running,
        resource_count: report.resources.map_or(0, |all| all.len()),
        backup_directory: report.state_directory.unwrap_or_default(),
        changed_files: found.changed_files.unwrap_or(0),
    })
}

pub fn status() -> Result<CursorStatus> {
    command("status", &target()?)
}

/// `game_path` is the one the page showed; the change is refused when it is another by now.
pub fn set_enabled(enabled: bool, game_path: &Path) -> Result<CursorStatus> {
    let target = target()?;
    ensure!(paths::same(game_path, &target.game), t!("arknights.errors.changed"));
    let before = command("status", &target)?;
    ensure!(!before.game_running, t!("arknights.cursor.gameRunning"));
    ensure!(before.supported, t!("arknights.cursor.unsupported"));
    command(if enabled { "enable" } else { "restore" }, &target)
}
