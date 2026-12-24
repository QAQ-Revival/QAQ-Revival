//! Files fetched for Mods.

use qaqr_core::{
    api::downloads::{self, DownloadAction, DownloadStatus, DownloadTask, Provider},
    view::{
        downloads::{duration, file_size, now},
        loaders::selectable,
    },
};
use qaqr_ui::prelude::*;

use super::{
    Tasks,
    row::{Mark, Row},
};

/// A size, also when nothing has arrived yet.
fn size(bytes: u64) -> String {
    file_size(bytes).unwrap_or_else(|| "0 B".into())
}

impl Tasks {
    pub(super) fn render_download(&self, task: &DownloadTask, cx: &mut Context<Self>) -> impl IntoElement {
        let done = task.percent as f32 / 100.;
        let known = task.total > 0 || task.percent > 0.;
        let mark = match task.status {
            DownloadStatus::Queued => Mark::Waiting,
            DownloadStatus::Checking => Mark::Running(None),
            DownloadStatus::Downloading => Mark::Running(known.then_some(done)),
            DownloadStatus::Paused => Mark::Paused(done),
            DownloadStatus::Completed => Mark::Done,
            DownloadStatus::Error => Mark::Failed,
            DownloadStatus::Canceled => Mark::Canceled,
        };
        let symbol = if task.provider == Provider::Mega { Lucide::Cloud } else { Lucide::FileArchive };
        let name = if task.name.is_empty() { t!("downloads.tasks.modDownload") } else { task.name.clone() };
        let mut row = Row::new(task.task_id.clone(), name, symbol, mark);
        row = match task.status {
            DownloadStatus::Queued => row.fact(t!("downloads.status.waiting")),
            DownloadStatus::Checking => row.fact(t!("downloads.status.verifying")),
            DownloadStatus::Downloading if task.downloaded == 0 && task.speed == 0. => {
                row.fact(t!("downloads.status.awaitingData"))
            }
            DownloadStatus::Downloading | DownloadStatus::Paused => {
                let paused = task.status == DownloadStatus::Paused;
                let amount = match task.total {
                    0 => size(task.downloaded),
                    total => format!("{} / {}", size(task.downloaded), size(total)),
                };
                row.fact(paused.then(|| t!("downloads.status.paused")))
                    .fact(known.then(|| format!("{:.0}%", task.percent)))
                    .fact(amount)
                    .fact((!paused && task.speed > 0.).then(|| format!("{}/s", size(task.speed as u64))))
            }
            DownloadStatus::Completed => {
                let took = task.updated_at - task.created_at;
                let took = (task.created_at > 0 && took > 0).then(|| duration(took as u64));
                row.fact((task.downloaded > 0).then(|| size(task.downloaded)))
                    .fact(took.map(|took| t!("downloads.jobs.took", duration = took)))
            }
            DownloadStatus::Canceled => row.fact(t!("downloads.status.canceled")),
            DownloadStatus::Error => row,
        };
        if task.provider == Provider::Mega && !task.status.is_ended() {
            let files = match task.files_total {
                0 => t!("downloads.status.resolvingMega"),
                total => t!("downloads.status.fileProgress", filesCompleted = task.files_completed, filesTotal = total),
            };
            let current = [task.current_file.clone(), files];
            let current: Vec<String> = current.into_iter().filter(|part| !part.is_empty()).collect();
            row = row.note(Tone::Neutral, current.join(" · "));
        }
        if task.status != DownloadStatus::Canceled && !task.error.is_empty() {
            row = row.note(Tone::Danger, task.error_text());
        }
        if task.provider == Provider::Archive && task.is_slow(now()) {
            row = row.note(Tone::Warning, t!("downloads.hints.slowNetwork"));
        }
        if let Some(failure) = self.failures.get(&task.task_id) {
            row = row.note(Tone::Danger, failure.clone());
        }
        self.add_actions(row, task, cx)
    }

    fn add_actions(&self, mut row: Row, task: &DownloadTask, cx: &mut Context<Self>) -> Row {
        let busy = self.busy.contains(&task.task_id) || self.clearing;
        let control = |id: &'static str, icon: Lucide, label: String, action: DownloadAction, cx: &mut Context<Self>| {
            let task = task.task_id.clone();
            IconButton::new(id, icon, label).small().disabled(busy).on_click(cx.listener(move |tasks, _, _, cx| {
                let id = task.clone();
                tasks.act(task.clone(), move || downloads::control_download(&id, action), cx);
            }))
        };
        if task.status.can_pause() {
            row = row.action(match task.status {
                DownloadStatus::Paused => {
                    control("resume", Lucide::Play, t!("common.actions.continue"), DownloadAction::Resume, cx)
                }
                _ => control("pause", Lucide::Pause, t!("downloads.actions.pause"), DownloadAction::Pause, cx),
            });
        }
        if matches!(task.status, DownloadStatus::Error | DownloadStatus::Canceled) {
            let label = t!("downloads.actions.retryDownload");
            row = row.action(control("retry", Lucide::RotateCw, label, DownloadAction::Retry, cx));
        }
        if task.status == DownloadStatus::Completed && task.can_import {
            row = row.action(self.import_button(task, busy, cx));
        }
        if task.status.can_cancel() {
            return row.action(control("cancel", Lucide::X, t!("common.actions.cancel"), DownloadAction::Cancel, cx));
        }
        let (id, has_file) = (task.task_id.clone(), task.path.is_some());
        let menu = view_menu(cx, move |_: &mut Self, _, cx| {
            let view = cx.weak_entity();
            let act = |id: &str, work: fn(&str) -> qaqr_core::error::Result<()>| {
                let (view, id) = (view.clone(), id.to_owned());
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    let task = id.clone();
                    let _ = view.update(cx, |tasks, cx| tasks.act(id.clone(), move || work(&task), cx));
                }
            };
            let mut menu = Menu::new();
            if has_file {
                let open = act(&id, downloads::open_download_folder);
                let label = t!("characters.actions.openSource");
                menu = menu.item(MenuItem::new(label).icon(Lucide::FolderOpen).on_click(open)).separator();
            }
            let remove = act(&id, |id| downloads::delete_download(id, false));
            let delete = act(&id, |id| downloads::delete_download(id, true));
            menu.item(MenuItem::new(t!("downloads.actions.deleteTaskOnly")).icon(Lucide::X).on_click(remove)).item(
                MenuItem::new(t!("downloads.actions.deleteTaskAndFiles")).icon(Lucide::Trash).danger().on_click(delete),
            )
        });
        let more = IconButton::new("more", Lucide::Ellipsis, t!("common.actions.more"));
        row.action(more.small().disabled(busy).menu(menu).align_end())
    }

    /// Installs a finished download, as often as wanted. With several loaders the user may name one.
    fn import_button(&self, task: &DownloadTask, busy: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let loaders = cx.session().read(cx).game().map(|game| selectable(game).to_vec()).unwrap_or_default();
        let id = task.task_id.clone();
        let picked = task.loader.clone();
        let hint = t!("downloads.actions.importToCurrentGame");
        let button = Button::new("import", t!("characters.import.title")).small().disabled(busy).tooltip(hint);
        let start = |id: &str, loader: Option<&str>| {
            let (id, loader) = (id.to_owned(), loader.map(str::to_owned));
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                close_popup(window, cx);
                session::import_download(id.clone(), loader.clone(), cx);
            }
        };
        if loaders.is_empty() {
            return button.on_click(start(&id, None));
        }
        button.align_end().menu(move |_, _| {
            let automatic = MenuItem::choice(t!("downloads.reinstall.autoLoader"), picked.is_empty())
                .description(t!("downloads.reinstall.autoLoaderHint"))
                .on_click(start(&id, Some("")));
            Menu::new().item(automatic).items(loaders.iter().map(|loader| {
                let chosen = loader.id == picked;
                let item = MenuItem::choice(t!("downloads.reinstall.toLoader", loader = loader.label), chosen);
                let item = if chosen { item.description(t!("downloads.reinstall.pickedAtDownload")) } else { item };
                item.on_click(start(&id, Some(&loader.id)))
            }))
        })
    }
}
