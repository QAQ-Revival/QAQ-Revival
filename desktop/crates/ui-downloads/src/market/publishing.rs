//! What is being published and which developer tools work, also while their sheets are closed.

use std::collections::BTreeMap;

use qaqr_core::{
    api::developer::{self as api, PUBLISH, PublishLinks, PublishStep, PublishUpdate, new_task_id},
    task,
    view::{
        batch::BatchState,
        publish::{PublishPhase, PublishState},
    },
};
use qaqr_ui::{prelude::*, session::PublishTarget};

use super::{cloud::CloudSheet, links::LinksSheet, naming::NamingSheet, parts::in_window, publish::PublishSheet};

/// One Mod being published. It exists from the opened form until its result is dismissed.
pub struct PublishTask {
    pub id: u64,
    pub target: PublishTarget,
    pub state: PublishState,
    /// Its sheet is open.
    pub visible: bool,
    sheet: Entity<PublishSheet>,
    /// The run of the script that is listened to. Reports of an earlier one are ignored.
    run: String,
    done: SharedString,
    save_log: bool,
}

impl PublishTask {
    pub fn title(&self) -> String {
        t!(match self.state.phase {
            PublishPhase::Form => "market.publish.preparing",
            PublishPhase::Publishing => "market.publish.backgroundRunning",
            PublishPhase::Done => "market.publish.completed",
            PublishPhase::Failed => "market.publish.failed",
        })
    }

    /// From 0 to 1.
    pub fn fraction(&self) -> f32 {
        match self.state.phase {
            PublishPhase::Done => 1.,
            PublishPhase::Publishing if self.state.total > 0 => {
                (self.state.step as f32 / self.state.total as f32).clamp(0., 1.)
            }
            _ => 0.,
        }
    }

    pub fn status_text(&self) -> String {
        let state = &self.state;
        if state.phase == PublishPhase::Publishing
            && let Some(metrics) = state.metrics.as_ref().filter(|metrics| !metrics.speed.is_empty())
        {
            let percent = if metrics.percent.is_empty() { String::new() } else { format!("{}% · ", metrics.percent) };
            return format!("R2 {percent}{}", metrics.speed);
        }
        let ended = matches!(state.phase, PublishPhase::Done | PublishPhase::Failed);
        let text = if ended { &state.result } else { &state.message };
        if text.is_empty() { t!("market.publish.expandProgressHint") } else { text.clone() }
    }

    pub fn is_running(&self) -> bool {
        self.state.phase == PublishPhase::Publishing
    }

    /// The id the script's reports carry.
    pub(super) fn run(&self) -> &str {
        &self.run
    }
}

/// A sheet of the developer menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tool {
    /// Names and tags from a model.
    Naming,
    Links,
    Cloud,
}

/// What a tool does while its sheet is closed.
#[derive(Clone, Debug, PartialEq)]
pub struct Background {
    pub tool: Tool,
    pub title: SharedString,
    pub detail: SharedString,
    /// From 0 to 1, nothing before its length is known.
    pub fraction: Option<f32>,
    pub running: bool,
    /// It waits until it is told to go on. Only naming can.
    pub paused: bool,
    pub failed: bool,
}

impl Background {
    pub(super) fn of_batch(tool: Tool, title: String, state: &BatchState) -> Self {
        let result = state.result.as_ref().filter(|_| !state.running);
        let detail = result.map_or_else(
            || state.message.clone(),
            |result| t!("market.cloud.resultSummary", success = result.success, errors = result.errors),
        );
        Self {
            tool,
            title: title.into(),
            detail: detail.into(),
            fraction: state.fraction(),
            running: state.running,
            paused: false,
            failed: result.is_some_and(|result| result.errors > 0),
        }
    }
}

#[derive(Default)]
struct Sheets {
    naming: Option<Entity<NamingSheet>>,
    links: Option<Entity<LinksSheet>>,
    cloud: Option<Entity<CloudSheet>>,
}

#[derive(Default)]
pub struct Publishing {
    tasks: Vec<PublishTask>,
    next: u64,
    sheets: Sheets,
    reports: BTreeMap<Tool, Background>,
    /// The tool whose sheet is open.
    open: Option<Tool>,
    /// The tool that runs the batch script. Only one can, its reports do not say whose they are.
    batch: Option<Tool>,
}

struct Current(Entity<Publishing>);

impl Global for Current {}

pub fn publishing(cx: &App) -> Entity<Publishing> {
    cx.global::<Current>().0.clone()
}

pub(super) fn init(cx: &mut App) {
    let publishing = cx.new(|cx: &mut Context<Publishing>| {
        cx.spawn(async move |this, cx| {
            let mut updates = PUBLISH.stream();
            while let Some(update) = updates.next().await {
                if this.update(cx, |this, cx| this.receive(update, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.subscribe(&cx.session(), |_, _, event: &SessionEvent, cx| {
            if let SessionEvent::PublishRequested(target) = event {
                let (this, target) = (cx.entity(), target.clone());
                in_window(cx, move |window, cx| this.update(cx, |this, cx| this.open(target, window, cx)));
            }
        })
        .detach();
        Publishing::default()
    });
    cx.set_global(Current(publishing));
}

impl Publishing {
    pub fn tasks(&self) -> &[PublishTask] {
        &self.tasks
    }

    pub fn task(&self, id: u64) -> Option<&PublishTask> {
        self.tasks.iter().find(|task| task.id == id)
    }

    fn task_mut(&mut self, id: u64) -> Option<&mut PublishTask> {
        self.tasks.iter_mut().find(|task| task.id == id)
    }

    /// The tools with something to tell whose sheet is closed.
    pub fn background(&self) -> impl Iterator<Item = &Background> {
        self.reports.values().filter(|report| self.open != Some(report.tool))
    }

    /// How many tasks and tools are at work, open or not.
    pub fn running(&self) -> usize {
        self.tasks.iter().filter(|task| task.is_running()).count()
            + self.reports.values().filter(|report| report.running).count()
    }

    /// Opens the form for a Mod, or the sheet of the task it has already.
    pub fn open(&mut self, target: PublishTarget, window: &mut Window, cx: &mut Context<Self>) {
        let unfinished = |task: &&PublishTask| matches!(task.state.phase, PublishPhase::Form | PublishPhase::Publishing);
        let known = self.tasks.iter().filter(unfinished).find(|task| task.target.folder == target.folder);
        let id = match known {
            Some(task) => task.id,
            None => {
                self.next += 1;
                let id = self.next;
                let this = cx.weak_entity();
                let sheet = cx.new(|cx| PublishSheet::new(id, target.clone(), this, window, cx));
                self.tasks.push(PublishTask {
                    id,
                    target,
                    state: PublishState::default(),
                    visible: false,
                    sheet,
                    run: String::new(),
                    done: SharedString::default(),
                    save_log: false,
                });
                id
            }
        };
        self.show(id, window, cx);
    }

    /// Opens the sheet of a task again.
    pub fn show(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.task_mut(id) else { return };
        if task.visible {
            return;
        }
        task.visible = true;
        PublishSheet::open(&task.sheet.clone(), window, cx);
        cx.notify();
    }

    /// Removes a task that is not running.
    pub fn dismiss(&mut self, id: u64, cx: &mut Context<Self>) {
        self.tasks.retain(|task| task.id != id || task.is_running());
        cx.notify();
    }

    pub(super) fn closed(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(task) = self.task_mut(id) {
            task.visible = false;
            if !task.is_running() {
                self.dismiss(id, cx);
            }
            cx.notify();
        }
    }

    /// Begins a run of the script and returns its id. `done` is the result when it says nothing.
    pub(super) fn begin(
        &mut self,
        id: u64,
        message: String,
        links: PublishLinks,
        done: String,
        save_log: bool,
        cx: &mut Context<Self>,
    ) -> String {
        let run = new_task_id();
        if let Some(task) = self.task_mut(id) {
            task.state = PublishState::started(message, links);
            (task.run, task.done, task.save_log) = (run.clone(), done.into(), save_log);
        }
        cx.notify();
        run
    }

    pub(super) fn fail(&mut self, id: u64, run: &str, error: String, cx: &mut Context<Self>) {
        if let Some(task) = self.task_mut(id).filter(|task| task.run == run) {
            task.state.fail(error);
            cx.notify();
        }
    }

    /// Goes back to the form after a failure.
    pub(super) fn edit_again(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(task) = self.task_mut(id).filter(|task| !task.is_running()) {
            task.state.phase = PublishPhase::Form;
            task.state.logs.clear();
            cx.notify();
        }
    }

    fn receive(&mut self, update: PublishUpdate, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.iter_mut().find(|task| task.run == update.task_id) else { return };
        task.state.apply(&update.step, &task.done);
        if task.save_log && matches!(update.step, PublishStep::Finished { .. }) {
            let (name, log) = (task.target.mod_name.clone(), task.state.log_text());
            cx.spawn(async move |_, _| {
                if let Err(error) = task::attempt(move || api::dev_save_log("publish", &name, &log)).await {
                    log::warn!("the publishing log was not saved: {error:#}");
                }
            })
            .detach();
        }
        cx.notify();
    }

    /// Opens the sheet of a developer tool. What it did before is still in it.
    pub fn show_tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        if self.open == Some(tool) {
            return;
        }
        self.open = Some(tool);
        let this = cx.weak_entity();
        match tool {
            Tool::Naming => {
                let sheet = self.sheets.naming.get_or_insert_with(|| cx.new(|cx| NamingSheet::new(this, cx)));
                NamingSheet::open(&sheet.clone(), window, cx);
            }
            Tool::Links => {
                let sheet = self.sheets.links.get_or_insert_with(|| cx.new(|cx| LinksSheet::new(this, cx)));
                LinksSheet::open(&sheet.clone(), window, cx);
            }
            Tool::Cloud => {
                let sheet = self.sheets.cloud.get_or_insert_with(|| cx.new(|cx| CloudSheet::new(this, cx)));
                CloudSheet::open(&sheet.clone(), window, cx);
            }
        }
        cx.notify();
    }

    pub fn dismiss_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        if self.reports.get(&tool).is_some_and(|report| !report.running) {
            self.reports.remove(&tool);
            cx.notify();
        }
    }

    /// Stops a naming run after the Mod it is at. The batch script cannot be stopped.
    pub fn cancel_naming(&mut self, cx: &mut Context<Self>) {
        if let Some(naming) = &self.sheets.naming {
            naming.update(cx, |naming, cx| naming.cancel(cx));
        }
    }

    /// Lets a naming run wait, or go on.
    pub fn pause_naming(&mut self, cx: &mut Context<Self>) {
        if let Some(naming) = &self.sheets.naming {
            naming.update(cx, |naming, cx| naming.pause(cx));
        }
    }

    pub(super) fn tool_closed(&mut self, tool: Tool, cx: &mut Context<Self>) {
        if self.open == Some(tool) {
            self.open = None;
        }
        // A result that was on the screen is known; only work goes on in the background.
        self.dismiss_tool(tool, cx);
        cx.notify();
    }

    pub(super) fn report(&mut self, report: Background, cx: &mut Context<Self>) {
        if !report.running && self.open == Some(report.tool) {
            self.reports.remove(&report.tool);
        } else {
            self.reports.insert(report.tool, report);
        }
        cx.notify();
    }

    /// Takes the batch script for a tool. False while another one has it.
    pub(super) fn take_batch(&mut self, tool: Tool) -> bool {
        let free = self.batch.is_none_or(|owner| owner == tool);
        if free {
            self.batch = Some(tool);
        }
        free
    }

    /// Reports on a run of the batch script and gives the script back once it has ended.
    pub(super) fn report_batch(&mut self, report: Background, cx: &mut Context<Self>) {
        if !report.running && self.batch == Some(report.tool) {
            self.batch = None;
        }
        self.report(report, cx);
    }

    pub(super) fn owns_batch(&self, tool: Tool) -> bool {
        self.batch == Some(tool)
    }
}

#[cfg(feature = "preview")]
impl Publishing {
    pub(super) fn with_sheet(&self, id: u64, cx: &mut App, work: impl FnOnce(&mut PublishSheet, &mut Context<PublishSheet>)) {
        if let Some(task) = self.task(id) {
            task.sheet.clone().update(cx, work);
        }
    }
    pub(super) fn with_naming(&self, cx: &mut App, work: impl FnOnce(&mut NamingSheet, &mut Context<NamingSheet>)) {
        if let Some(sheet) = &self.sheets.naming {
            sheet.update(cx, work);
        }
    }
    pub(super) fn with_cloud(&self, cx: &mut App, work: impl FnOnce(&mut CloudSheet, &mut Context<CloudSheet>)) {
        if let Some(sheet) = &self.sheets.cloud {
            sheet.update(cx, work);
        }
    }
    pub(super) fn with_links(&self, cx: &mut App, work: impl FnOnce(&mut LinksSheet, &mut Context<LinksSheet>)) {
        if let Some(sheet) = &self.sheets.links {
            sheet.update(cx, work);
        }
    }
}
