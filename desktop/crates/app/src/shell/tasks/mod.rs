//! What runs and what ran: downloads, work in the background, publishing. A panel under the button in the bar.

mod download;
mod job;
mod row;
mod sheets;

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use gpui_kit::ScrollHandle;
use qaqr_core::{
    api::{
        desktop::{JOB_LINES, JOBS_CHANGED, Job, JobLines, JobStatus, jobs_clear, jobs_list, jobs_log},
        downloads::{self, DOWNLOADS, DownloadEvent, DownloadStatus, DownloadTask},
    },
    error::Result,
    task,
};
use qaqr_ui::prelude::*;

const WIDTH: Pixels = px(420.);
const HEIGHT: Pixels = px(560.);
const LOG_LINES: usize = 500;

/// The log of a job while it is shown.
struct Log {
    lines: Vec<String>,
    /// How many lines the job has written, so a batch that overlaps adds only what is new.
    end: usize,
    scroll: ScrollHandle,
}

pub struct Tasks {
    downloads: Vec<DownloadTask>,
    /// Why saved downloads are missing.
    problems: Vec<String>,
    jobs: Vec<Job>,
    logs: HashMap<String, Log>,
    /// What went wrong with an action on a task, by its id.
    failures: HashMap<String, SharedString>,
    /// Tasks something is being done to.
    busy: HashSet<String>,
    clearing: bool,
    failure: Option<SharedString>,
    shown: bool,
    scroll: ScrollHandle,
}

impl Tasks {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            let mut changes = DOWNLOADS.stream();
            if let Ok(list) = task::attempt(|| Ok(downloads::download_tasks())).await {
                let _ = this.update(cx, |tasks, cx| {
                    (tasks.downloads, tasks.problems) = (list.tasks, list.errors);
                    cx.notify();
                });
            }
            while let Some(event) = changes.next().await {
                if this.update(cx, |tasks, cx| tasks.receive(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let mut changes = JOBS_CHANGED.stream();
            let mut list = jobs_list();
            loop {
                let shown = this.update(cx, |tasks, cx| {
                    tasks.jobs = std::mem::take(&mut list);
                    tasks.logs.retain(|id, _| tasks.jobs.iter().any(|job| job.id == *id));
                    cx.notify();
                });
                let Some(newer) = changes.latest().await else { break };
                if shown.is_err() {
                    break;
                }
                list = newer;
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let mut lines = JOB_LINES.stream();
            while let Some(lines) = lines.next().await {
                if this.update(cx, |tasks, cx| tasks.add_lines(lines, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.observe(&qaqr_ui_downloads::market::publishing(cx), |_, _, cx| cx.notify()).detach();
        let imports = qaqr_ui_library::imports::changes(cx);
        cx.observe(&imports, |_, _, cx| cx.notify()).detach();
        // The times that are shown go on while something runs.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let ticked = this.update(cx, |tasks, cx| {
                    // Shown means that it was drawn since the last tick.
                    if std::mem::take(&mut tasks.shown) && tasks.running(cx) > 0 {
                        cx.notify();
                    }
                });
                if ticked.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            downloads: Vec::new(),
            problems: Vec::new(),
            jobs: Vec::new(),
            logs: HashMap::new(),
            failures: HashMap::new(),
            busy: HashSet::new(),
            clearing: false,
            failure: None,
            shown: false,
            scroll: ScrollHandle::new(),
        }
    }

    fn receive(&mut self, event: DownloadEvent, cx: &mut Context<Self>) {
        match event {
            DownloadEvent::Changed(task) => match self.downloads.iter_mut().find(|other| other.task_id == task.task_id) {
                Some(known) => *known = *task,
                None => self.downloads.insert(0, *task),
            },
            DownloadEvent::Removed(ids) => {
                self.downloads.retain(|task| !ids.contains(&task.task_id));
                self.failures.retain(|id, _| !ids.contains(id));
            }
        }
        cx.notify();
    }

    fn add_lines(&mut self, batch: JobLines, cx: &mut Context<Self>) {
        let Some(log) = self.logs.get_mut(&batch.id) else { return };
        let fresh = batch.end.saturating_sub(log.end).min(batch.lines.len());
        if fresh == 0 {
            return;
        }
        log.end = batch.end;
        log.lines.extend(batch.lines.into_iter().rev().take(fresh).collect::<Vec<_>>().into_iter().rev());
        let excess = log.lines.len().saturating_sub(LOG_LINES);
        log.lines.drain(..excess);
        log.scroll.scroll_to_bottom();
        cx.notify();
    }

    fn toggle_log(&mut self, id: String, cx: &mut Context<Self>) {
        if self.logs.remove(&id).is_none() {
            let JobLines { lines, end, .. } = jobs_log(&id);
            let scroll = ScrollHandle::new();
            scroll.scroll_to_bottom();
            self.logs.insert(id, Log { lines, end, scroll });
        }
        cx.notify();
    }

    fn running_downloads(&self) -> impl Iterator<Item = &DownloadTask> {
        self.downloads.iter().filter(|task| !task.status.is_ended())
    }

    fn running_jobs(&self) -> impl Iterator<Item = &Job> {
        self.jobs.iter().filter(|job| job.status == JobStatus::Running)
    }

    /// How many tasks go on or wait for the user.
    pub fn running(&self, cx: &mut App) -> usize {
        self.running_downloads().count() + self.running_jobs().count() + Self::running_sheets(cx)
    }

    /// How far everything that runs has come, when that is known of something.
    pub fn fraction(&self, cx: &mut App) -> Option<f32> {
        let downloads = self.running_downloads().map(|task| match task.status {
            DownloadStatus::Downloading | DownloadStatus::Paused if task.total > 0 => Some(task.percent as f32 / 100.),
            _ => None,
        });
        let jobs = self.running_jobs().map(job::fraction);
        let parts: Vec<f32> = downloads.chain(jobs).flatten().chain(Self::sheet_fractions(cx)).collect();
        (!parts.is_empty()).then(|| parts.iter().sum::<f32>() / parts.len() as f32)
    }

    /// Shows what went wrong with a task beside it.
    pub fn fail(&mut self, id: &str, reason: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.failures.insert(id.to_owned(), reason.into());
        cx.notify();
    }

    /// Does something to a task off the window's thread.
    fn act(&mut self, id: String, work: impl FnOnce() -> Result<()> + Send + 'static, cx: &mut Context<Self>) {
        if !self.busy.insert(id.clone()) {
            return;
        }
        self.failures.remove(&id);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(work).await;
            let _ = this.update(cx, |tasks, cx| {
                tasks.busy.remove(&id);
                if let Err(error) = result {
                    tasks.fail(&id, format!("{error:#}"), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn clear(&mut self, delete_files: bool, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.clearing, true) {
            return;
        }
        self.failure = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || {
                jobs_clear();
                downloads::clear_downloads(delete_files)
            })
            .await;
            let _ = this.update(cx, |tasks, cx| {
                tasks.clearing = false;
                match result {
                    Ok(cleared) => {
                        if !cleared.failed.is_empty() {
                            let count = cleared.failed.len();
                            tasks.failure = Some(t!("downloads.errors.clearFilesPartial", count = count).into());
                        }
                        for (id, reason) in cleared.failed {
                            tasks.failures.insert(id, reason.into());
                        }
                    }
                    Err(error) => tasks.failure = Some(format!("{error:#}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn ask_to_clear_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ended = self.downloads.len() - self.running_downloads().count();
        let kept = self.running_downloads().count();
        let this = cx.weak_entity();
        let mut question = Question::new(t!("downloads.hints.confirmClearFilesTitle", count = ended))
            .action(t!("downloads.actions.confirmClearAndDelete"))
            .danger();
        if kept > 0 {
            question = question.detail(t!("downloads.hints.confirmClearFilesActiveKept", count = kept));
        }
        question.then(window, cx, move |_, cx| {
            let _ = this.update(cx, |tasks, cx| tasks.clear(true, cx));
        });
    }

    fn render_head(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ended_downloads = self.downloads.len() - self.running_downloads().count();
        let ended = ended_downloads + self.jobs.len() - self.running_jobs().count();
        div()
            .h(px(52.))
            .pl(px(18.))
            .pr(px(10.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .child(
                div().flex_1().text_size(text::LARGE).font_weight(FontWeight::SEMIBOLD).child(t!("downloads.center.title")),
            )
            .when(ended > 0, |head| {
                let records = IconButton::new("clear-records", Lucide::ListX, t!("downloads.actions.clearRecords"));
                let files = IconButton::new("clear-files", Lucide::Trash, t!("downloads.actions.clearRecordsAndFiles"));
                head.child(
                    records
                        .small()
                        .loading(self.clearing)
                        .on_click(cx.listener(|tasks, _, _, cx| tasks.clear(false, cx))),
                )
                .child(
                    files
                        .small()
                        .red()
                        .disabled(ended_downloads == 0 || self.clearing)
                        .on_click(cx.listener(|tasks, _, window, cx| tasks.ask_to_clear_files(window, cx))),
                )
            })
            .child(IconButton::new("download-settings", Lucide::Settings2, t!("downloads.tasks.settings")).small().on_click(
                |_, window, cx| {
                    close_popup(window, cx);
                    session::open(Route::Settings(Some("downloads".into())), cx);
                },
            ))
    }
}

impl Render for Tasks {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        self.shown = true;
        let mut going: Vec<AnyElement> = Vec::new();
        let mut ended: Vec<AnyElement> = Vec::new();
        for (runs, row) in Self::render_sheets(cx) {
            if runs { going.push(row) } else { ended.push(row) }
        }
        for job in self.jobs.clone() {
            let list = if job.status == JobStatus::Running { &mut going } else { &mut ended };
            list.push(self.render_job(&job, cx).into_any_element());
        }
        for task in self.downloads.clone() {
            let list = if task.status.is_ended() { &mut ended } else { &mut going };
            list.push(self.render_download(&task, cx).into_any_element());
        }
        let empty = going.is_empty() && ended.is_empty() && self.problems.is_empty();
        let heading = |text: String| {
            div().px(px(10.)).pt(px(8.)).pb(px(4.)).text_size(text::SMALL).text_color(tokens.fg3).child(text)
        };
        let both = !going.is_empty() && !ended.is_empty();
        let height = (window.viewport_size().height - px(96.)).min(HEIGHT);
        div()
            .id("tasks")
            .w(WIDTH)
            .max_h(height)
            .flex()
            .flex_col()
            .child(self.render_head(cx))
            .children(self.failure.clone().map(|failure| div().px(px(14.)).pb(px(8.)).child(InlineError::new(failure))))
            .when(empty, |panel| {
                panel.child(div().py(px(28.)).child(EmptyState::new(Lucide::ListChecks, t!("desktop.tasks.empty"))))
            })
            .when(!empty, |panel| {
                panel.child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .mb(px(10.))
                        .child(
                            div()
                                .id("tasks-list")
                                .min_h_0()
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .px(px(8.))
                                .children(self.problems.iter().map(|problem| {
                                    div().px(px(6.)).pb(px(6.)).child(InlineError::new(problem.clone()))
                                }))
                                .when(both, |list| list.child(heading(t!("desktop.tasks.running"))))
                                .children(going)
                                .when(both, |list| list.child(heading(t!("desktop.tasks.ended"))))
                                .children(ended),
                        )
                        .child(scrollbar("tasks-scrollbar", &self.scroll, Axis::Vertical, cx)),
                )
            })
    }
}
