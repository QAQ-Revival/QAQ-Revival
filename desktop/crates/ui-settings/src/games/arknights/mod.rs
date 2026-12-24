//! What only Arknights has: its loader's files, picture enhancement, and options of a start.

pub mod input;
pub mod loader;
pub mod quality;

use std::path::PathBuf;

use qaqr_core::api::arknights::{self as api, CursorMode, LaunchOption};
use qaqr_core::error::Result;
use qaqr_core::task;
use qaqr_ui::prelude::*;

use crate::status::{Acting, Acts, Status, act, say};

/// A switch that is applied at the next start and cannot change while the game runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartOption {
    /// The system's cursor in place of the game's.
    Cursor,
    Option(LaunchOption),
}

struct OptionState {
    game_path: PathBuf,
    enabled: bool,
    /// Nothing prevents switching it on.
    supported: bool,
    /// The cursor's files are gone, so it can only be switched off.
    missing: bool,
    game_running: bool,
}

impl StartOption {
    /// Its texts, below `arknights.`.
    fn key(self) -> &'static str {
        match self {
            Self::Cursor => "cursor",
            Self::Option(LaunchOption::OriginalHd) => "originalHD",
            Self::Option(LaunchOption::Window) => "window",
            Self::Option(LaunchOption::Mouse) => "mouse",
        }
    }

    fn text(self, name: &str) -> String {
        t!(format!("arknights.{}.{name}", self.key()))
    }

    fn read(self) -> Result<OptionState> {
        Ok(match self {
            Self::Cursor => api::arknights_cursor_status()?.into(),
            Self::Option(option) => api::arknights_launch_option(option)?.into(),
        })
    }

    fn set(self, enabled: bool, game_path: &std::path::Path) -> Result<OptionState> {
        Ok(match self {
            Self::Cursor => api::arknights_set_system_cursor(enabled, game_path)?.into(),
            Self::Option(option) => api::arknights_set_launch_option(option, enabled, game_path)?.into(),
        })
    }
}

impl From<api::CursorStatus> for OptionState {
    fn from(status: api::CursorStatus) -> Self {
        Self {
            enabled: status.enabled,
            supported: status.supported,
            missing: status.mode == CursorMode::Missing,
            game_running: status.game_running,
            game_path: status.game_path,
        }
    }
}

impl From<api::LaunchOptionStatus> for OptionState {
    fn from(status: api::LaunchOptionStatus) -> Self {
        Self {
            enabled: status.enabled,
            supported: status.supported,
            missing: false,
            game_running: status.game_running,
            game_path: status.game_path,
        }
    }
}

/// One such switch as a row of settings.
pub struct OptionRow {
    option: StartOption,
    /// Something above it turned it off as well.
    locked: bool,
    status: Entity<Status<OptionState>>,
    acting: Acting,
}

impl Acts for OptionRow {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

impl OptionRow {
    pub fn new(option: StartOption, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let status = Status::new(&[], move || option.read(), window, cx);
        Self { option, locked: false, status, acting: Acting::default() }
    }

    pub fn show(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.acting.clear();
        self.status.update(cx, |status, cx| status.show(shown, cx));
    }

    pub fn lock(&mut self, locked: bool, cx: &mut Context<Self>) {
        if self.locked != locked {
            self.locked = locked;
            cx.notify();
        }
    }

    fn switch(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let option = self.option;
        let Some(game_path) = self.status.read(cx).value().map(|state| state.game_path.clone()) else { return };
        let done = move |row: &mut Self, state, cx: &mut Context<Self>| {
            row.status.update(cx, |status, cx| status.publish(state, cx));
            let said = match (option, enabled) {
                (_, true) => "enabled",
                (StartOption::Cursor, false) => "restored",
                (_, false) => "disabled",
            };
            say(option.text(said), cx);
        };
        act(self, "switch", task::attempt(move || option.set(enabled, &game_path)), done, cx);
    }
}

impl Render for OptionRow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let option = self.option;
        let status = self.status.read(cx);
        let state = status.value();
        let error = self.acting.error().or_else(|| status.error()).cloned();
        let note = match (error, state) {
            (Some(error), _) => Some((Tone::Danger, error)),
            (None, Some(state)) if state.game_running => Some((Tone::Warning, option.text("gameRunning").into())),
            (None, Some(state)) if state.missing => Some((Tone::Warning, option.text("missing").into())),
            (None, Some(state)) if !state.supported => Some((Tone::Warning, option.text("unsupported").into())),
            _ => None,
        };
        let title = if option == StartOption::Cursor { "useSystem" } else { "label" };
        let enabled = state.is_some_and(|state| state.enabled);
        let changeable = state.is_some_and(|state| !state.game_running && (state.supported || state.enabled));
        let mut row = SettingRow::new(option.key(), option.text(title))
            .description(option.text("hint"))
            .disabled(self.locked)
            .control(
                Switch::new(option.key(), enabled)
                    .disabled(self.locked || !changeable || self.acting.is_busy())
                    .on_change(cx.listener(|row, on: &bool, _, cx| row.switch(*on, cx))),
            );
        if let Some((tone, text)) = note {
            row = row.note(tone, text);
        }
        row
    }
}
