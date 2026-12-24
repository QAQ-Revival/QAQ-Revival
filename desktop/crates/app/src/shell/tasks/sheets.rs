//! Work whose own sheet was put aside: an import, publishing, the developer's tools. A click opens the sheet again.

use qaqr_core::view::publish::PublishPhase;
use qaqr_ui::prelude::*;
use qaqr_ui_downloads::market::{self, Tool};
use qaqr_ui_library::imports;

use super::{
    Tasks,
    row::{Mark, Row},
};

/// A row, and whether its work goes on.
pub type Line = (bool, AnyElement);

fn open_label() -> String {
    t!("desktop.tasks.open")
}

impl Tasks {
    /// How many of them are at work.
    pub(super) fn running_sheets(cx: &mut App) -> usize {
        let import = imports::background(cx).is_some_and(|import| !import.is_done);
        market::publishing(cx).read(cx).running() + usize::from(import)
    }

    pub(super) fn sheet_fractions(cx: &mut App) -> Vec<f32> {
        let import = imports::background(cx).filter(|import| !import.is_done).and_then(|import| import.fraction);
        let publishing = market::publishing(cx);
        let publishing = publishing.read(cx);
        let tasks = publishing.tasks().iter().filter(|task| task.is_running()).map(|task| Some(task.fraction()));
        let tools = publishing.background().filter(|tool| tool.running).map(|tool| tool.fraction);
        tasks.chain(tools).chain([import]).flatten().collect()
    }

    pub(super) fn render_sheets(cx: &mut Context<Self>) -> Vec<Line> {
        let mut lines = Vec::new();
        lines.extend(render_import(cx));
        let publishing = market::publishing(cx);
        for task in publishing.read(cx).tasks().iter().filter(|task| !task.visible) {
            let id = task.id;
            let mark = match task.state.phase {
                PublishPhase::Form => Mark::Waiting,
                PublishPhase::Publishing => Mark::Running(Some(task.fraction())),
                PublishPhase::Done => Mark::Done,
                PublishPhase::Failed => Mark::Failed,
            };
            let name = format!("{} · {}", task.target.character_name, task.target.mod_name);
            let row = Row::new(format!("publish-{id}"), name, Lucide::CloudUpload, mark)
                .fact(task.title())
                .fact(task.status_text())
                .action(IconButton::new("open", Lucide::Maximize2, open_label()).small().on_click(move |_, window, cx| {
                    close_popup(window, cx);
                    market::publishing(cx).update(cx, |publishing, cx| publishing.show(id, window, cx));
                }))
                .when(!task.is_running(), |row| {
                    let close = IconButton::new("remove", Lucide::X, t!("downloads.jobs.remove")).small();
                    row.action(close.on_click(move |_, _, cx| {
                        market::publishing(cx).update(cx, |publishing, cx| publishing.dismiss(id, cx));
                    }))
                });
            lines.push((task.is_running(), row.into_any_element()));
        }
        for tool in publishing.read(cx).background() {
            let kind = tool.tool;
            let mark = match (tool.running, tool.paused, tool.failed) {
                (true, true, _) => Mark::Paused(tool.fraction.unwrap_or(0.)),
                (true, false, _) => Mark::Running(tool.fraction),
                (false, _, true) => Mark::Failed,
                (false, _, false) => Mark::Done,
            };
            let paused = tool.paused;
            let row = Row::new(format!("tool-{kind:?}"), tool.title.clone(), Lucide::Wrench, mark)
                .fact(tool.detail.to_string())
                // Only naming can be interrupted; the other two are one run of a script.
                .when(tool.running && kind == Tool::Naming, |row| {
                    let (symbol, label) = match paused {
                        true => (Lucide::Play, t!("common.actions.continue")),
                        false => (Lucide::Pause, t!("downloads.actions.pause")),
                    };
                    row.action(IconButton::new("pause", symbol, label).small().on_click(|_, _, cx| {
                        market::publishing(cx).update(cx, |publishing, cx| publishing.pause_naming(cx));
                    }))
                    .action(IconButton::new("cancel", Lucide::X, t!("common.actions.cancel")).small().on_click(|_, _, cx| {
                        market::publishing(cx).update(cx, |publishing, cx| publishing.cancel_naming(cx));
                    }))
                })
                .action(IconButton::new("open", Lucide::Maximize2, open_label()).small().on_click(move |_, window, cx| {
                    close_popup(window, cx);
                    market::publishing(cx).update(cx, |publishing, cx| publishing.show_tool(kind, window, cx));
                }))
                .when(!tool.running, |row| {
                    let close = IconButton::new("remove", Lucide::X, t!("downloads.jobs.remove")).small();
                    row.action(close.on_click(move |_, _, cx| {
                        market::publishing(cx).update(cx, |publishing, cx| publishing.dismiss_tool(kind, cx));
                    }))
                });
            lines.push((tool.running, row.into_any_element()));
        }
        lines
    }
}

fn render_import(cx: &mut App) -> Option<Line> {
    let import = imports::background(cx)?;
    let mark = match (import.is_done, import.needs_answer) {
        (true, _) => Mark::Done,
        (false, true) => Mark::Question,
        (false, false) => Mark::Running(import.fraction),
    };
    let row = Row::new("import", import.title, Lucide::PackagePlus, mark)
        .fact(import.needs_answer.then(|| t!("desktop.tasks.needsAnswer")))
        .action(Button::new("open", open_label()).small().on_click(|_, window, cx| {
            close_popup(window, cx);
            imports::show(window, cx);
        }));
    Some((!import.is_done, row.into_any_element()))
}
