//! Picture enhancement: upscaling, frame generation and DLSS 5.

mod neural;
mod parameters;
mod upscaling;

use std::time::Duration;

use qaqr_core::{
    api::{
        games::GameInfo,
        install::ComponentSource,
        graphics::{
            self, Dlss5Panel, Dlss5Parameter, DlssFrames, DlssModel, DlssQuality, DriverChange, EnhanceView, HostKind,
            OptiScalerChange, Upscaler,
        },
    },
    error::Result,
    jobs::{JOBS_CHANGED, JobStatus},
    task,
};
use qaqr_ui::prelude::*;

use crate::{
    games::placeholder_rows,
    outbox::{Delivery, Outbox, Sends},
    registry::{Head, PageDef, SettingsPart, groups},
    status::{Acting, Acts, Status, act, say},
};

/// How often a running game is asked about DLSS 5: its own key may have switched it.
const LOOK: Duration = Duration::from_millis(1500);

pub fn pages() -> Vec<PageDef> {
    vec![PageDef::game("enhance", |game, window, cx| cx.new(|cx| EnhancePage::new(game, window, cx)).into()).finds(
        "",
        &[
            "settings.enhance.upscalerTitle",
            "settings.enhance.modelTitle",
            "settings.enhance.qualityTitle",
            "settings.enhance.frameGenerationTitle",
            "settings.enhance.neuralTitle",
            "settings.enhance.modelFileTitle",
            "settings.enhance.hotkeyTitle",
            "settings.enhance.parameters.strength.title",
            "settings.enhance.parameters.colour.title",
            "settings.enhance.parameters.scale.title",
            "settings.enhance.parameters.style.title",
        ],
    )]
}

fn text(key: &str) -> String {
    t!(format!("settings.enhance.{key}"))
}

/// Chinese sentences follow each other without a space, English ones do not.
fn sentences(parts: impl IntoIterator<Item = String>) -> String {
    let mut parts = parts.into_iter().filter(|part| !part.is_empty());
    let first = parts.next().unwrap_or_default();
    parts.fold(first, |first, next| t!("settings.enhance.joined", first = first, next = next))
}

pub struct EnhancePage {
    game_id: String,
    game_name: String,
    status: Entity<Status<EnhanceView>>,
    /// The running game's answer, newer than the one in the status.
    panel: Option<Dlss5Panel>,
    values: Outbox<Dlss5Parameter, f64>,
    /// How much of the model is downloaded, 0 to 1.
    progress: Option<f32>,
    /// Every parameter is shown, not only the basic ones.
    all: bool,
    acting: Acting,
    watch: Option<Task<()>>,
}

impl Acts for EnhancePage {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

impl Sends<Dlss5Parameter, f64> for EnhancePage {
    type Answer = Dlss5Panel;

    fn outbox(&mut self) -> &mut Outbox<Dlss5Parameter, f64> {
        &mut self.values
    }

    fn deliver(&self) -> Delivery<Dlss5Parameter, f64, Dlss5Panel> {
        let game = self.game_id.clone();
        Box::new(move |values| graphics::enhance_set_values(&game, &values))
    }

    fn delivered(&mut self, answer: Result<Dlss5Panel>, cx: &mut Context<Self>) {
        match answer {
            Ok(panel) => self.take_panel(panel, cx),
            Err(error) => {
                self.acting.fail(format!("{error:#}"));
                self.status.update(cx, |status, cx| status.refresh(cx));
            }
        }
        cx.notify();
    }
}

impl EnhancePage {
    fn new(game: &GameInfo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let id = game.id.clone();
        Self {
            game_id: game.id.clone(),
            game_name: if game.short_name.is_empty() { game.name.clone() } else { game.short_name.clone() },
            // The NVIDIA App and the game's own files change outside of the manager, so every visit reads them again.
            status: Status::new(&[ComponentSource::Dlss5], move || graphics::enhance_status(&id), window, cx),
            panel: None,
            values: Outbox::default(),
            progress: None,
            all: false,
            acting: Acting::default(),
            watch: None,
        }
    }

    /// The running game's word on DLSS 5, and with it the values it has now.
    fn take_panel(&mut self, panel: Dlss5Panel, cx: &mut Context<Self>) {
        if let Some(settings) = panel.settings {
            self.status.update(cx, |state, cx| {
                let Some(mut view) = state.value().cloned() else { return };
                if let Some(injection) = view.injection.as_mut().filter(|injection| injection.settings != settings) {
                    injection.settings = settings;
                    state.publish(view, cx);
                }
            });
        }
        self.panel = Some(panel);
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let game = self.game_id.clone();
        self.watch = Some(cx.spawn(async move |this, cx| {
            loop {
                let id = game.clone();
                let panel = task::attempt(move || Ok(graphics::enhance_live(&id))).await;
                let go_on = this.update(cx, |this, cx| {
                    // While values are under way the answer may be older than they are.
                    if let Ok(panel) = panel.map(|panel| (!this.values.is_sending()).then_some(panel))
                        && let Some(panel) = panel
                        && this.panel.as_ref() != Some(&panel)
                    {
                        this.take_panel(panel, cx);
                        cx.notify();
                    }
                });
                if go_on.is_err() {
                    break;
                }
                cx.background_executor().timer(LOOK).await;
            }
        }));
    }

    fn change(
        &mut self,
        id: &'static str,
        work: impl FnOnce(&str) -> Result<EnhanceView> + Send + 'static,
        said: String,
        cx: &mut Context<Self>,
    ) {
        let game = self.game_id.clone();
        let done = move |page: &mut Self, view, cx: &mut Context<Self>| {
            page.status.update(cx, |state, cx| state.publish(view, cx));
            say(said, cx);
        };
        act(self, id, task::attempt(move || work(&game)), done, cx);
    }

    fn set_driver(&mut self, change: DriverChange, cx: &mut Context<Self>) {
        self.change("driver", move |game| graphics::enhance_set_driver(game, &change), text("saved"), cx);
    }

    fn follow_global(&mut self, cx: &mut Context<Self>) {
        let change = DriverChange {
            model: Some(DlssModel::Inherit),
            quality: Some(DlssQuality::Inherit),
            frames: Some(DlssFrames::Inherit),
        };
        self.change("restore", move |game| graphics::enhance_set_driver(game, &change), text("restored"), cx);
    }

    fn is_live(&self) -> bool {
        self.panel.as_ref().is_some_and(|panel| panel.live.is_some())
    }

    /// Another upscaler is taken by the next start, the rest by a running game at once.
    fn apply_options(&mut self, change: OptiScalerChange, cx: &mut Context<Self>) {
        let live = change.upscaler.is_none() && self.is_live();
        let said = text(if live { "savedLive" } else { "saved" });
        self.change("options", move |game| graphics::enhance_set_options(game, &change), said, cx);
    }

    /// Bringing OptiScaler into the game for the first time has a risk the user has to accept.
    fn set_options(&mut self, change: OptiScalerChange, window: &mut Window, cx: &mut Context<Self>) {
        let injection = self.status.read(cx).value().and_then(|view| view.injection.clone());
        let Some(injection) = injection else { return };
        let brings = change.neural == Some(true) || change.upscaler == Some(Upscaler::Xess);
        if injection.enabled || !brings {
            return self.apply_options(change, cx);
        }
        let feature = if change.neural == Some(true) { "DLSS 5" } else { "XeSS" };
        let place = if injection.kind == HostKind::Proxy { "confirmProxy" } else { "confirmLoader" };
        let page = cx.weak_entity();
        Question::new(t!("settings.enhance.confirmTitle", game = self.game_name, feature = feature))
            .detail(sentences([text("confirmBody"), text(place)]))
            .action(text("confirm"))
            .warning()
            .then(window, cx, move |_, cx| {
                let _ = page.update(cx, |page, cx| page.apply_options(change, cx));
            });
    }

    fn import_model(&mut self, cx: &mut Context<Self>) {
        let game = self.game_id.clone();
        let work = task::attempt(move || graphics::enhance_import_model(&game));
        let done = |page: &mut Self, view: Option<EnhanceView>, cx: &mut Context<Self>| {
            if let Some(view) = view {
                page.status.update(cx, |state, cx| state.publish(view, cx));
                say(text("modelImported"), cx);
            }
        };
        act(self, "import", work, done, cx);
    }

    fn download_model(&mut self, cx: &mut Context<Self>) {
        self.progress = None;
        self.change("download", graphics::enhance_download_model, t!("desktop.packages.installedModel"), cx);
        // The job list carries the bytes; the call itself ends when the file is in place.
        cx.spawn(async move |this, cx| {
            let mut changes = JOBS_CHANGED.stream();
            while let Some(jobs) = changes.next().await {
                let step = jobs.iter().find_map(|job| {
                    let progress = job.progress.as_ref().filter(|progress| progress.total > 0)?;
                    let own = job.kind == "component-update" && job.status == JobStatus::Running
                        && job.values.get("name") == Some(&t!("backend.enhance.download.name"));
                    own.then(|| progress.done as f32 / progress.total as f32)
                });
                let go_on = this.update(cx, |this, cx| {
                    if step.is_some() && this.progress != step {
                        this.progress = step;
                        cx.notify();
                    }
                    this.acting.is("download")
                });
                if !go_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }
}

impl SettingsPart for EnhancePage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        let view = self.status.read(cx).value();
        let Some(view) = view.filter(|view| view.files.upscaling && view.driver.state.supported) else {
            return head;
        };
        let head = head.description(text("summary"));
        if view.driver.state.profile.is_none() {
            return head;
        }
        let busy = self.acting.is_busy();
        head.action(
            Button::new("restore", text("restore"))
                .icon(Lucide::Undo2)
                .loading(self.acting.is("restore"))
                .disabled(busy)
                .on_click(cx.listener(|page, _, _, cx| page.follow_global(cx))),
        )
        .action(
            Button::new("recommend", text("recommend"))
                .primary()
                .icon(Lucide::Sparkles)
                .tooltip(text("recommendHint"))
                .loading(self.acting.is("recommend"))
                .disabled(busy)
                .on_click(cx.listener(|page, _, _, cx| {
                    page.change("recommend", graphics::enhance_recommend, text("recommended"), cx);
                })),
        )
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.acting.clear();
        self.status.update(cx, |status, cx| status.show(shown, cx));
        if shown {
            self.look(cx);
        } else {
            self.watch = None;
        }
    }
}

impl Render for EnhancePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.status.read(cx);
        let (failure, loading, view) = (state.failure(), state.is_loading(), state.value().cloned());
        let page = groups().children(self.acting.notice()).children(failure);
        let Some(view) = view else {
            return page.when(loading, |page| page.child(placeholder_rows(6)));
        };
        if !view.driver.state.supported {
            return page.child(EmptyState::new(Lucide::MonitorX, text("nvidiaOnly")));
        }
        if !view.files.upscaling {
            return page.child(EmptyState::new(Lucide::Sparkles, t!("settings.enhance.noDlss", game = self.game_name)));
        }
        page.child(self.upscaling(&view, cx)).children(self.frames(&view, cx)).children(self.neural(&view, cx))
    }
}
