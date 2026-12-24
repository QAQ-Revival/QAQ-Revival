//! Endfield's HDR: one of three ways, or none, and how EFMR's own output is tuned.

use qaqr_core::{
    api::{
        endfield::{self, HdrOffReason, HdrReport},
        graphics::{self, HdrCurve, HdrMode, HdrStatus, Level, VulkanHdr, VulkanHdrChange},
        install::ComponentSource,
    },
    error::Result,
    install::mi_forks::RuntimeBackend,
    task,
};
use qaqr_ui::prelude::*;

use super::efmr::state::Efmr;
use crate::{
    games::{
        client::{check_button, last_checked},
        open_path, placeholder_rows, source_button,
    },
    outbox::{Delivery, Outbox, Sends, send},
    registry::{Head, PageDef, SettingsPart, groups},
    status::{Acting, Acts, Status, act, say},
    versions::{Component, ForkRelease, VersionRow, VersionState},
};

const SOURCE: &str = "https://github.com/QAQ-Revival/renodx";
/// Offered when a brightness is first set by hand, in nits.
const PEAK: f64 = 1000.;
const WHITE: f64 = 280.;

pub fn page() -> PageDef {
    PageDef::game("endfield-hdr", |_, window, cx| cx.new(|cx| HdrPage::new(window, cx)).into()).finds(
        "",
        &[
            "settings.endfieldHdr.vulkanTitle",
            "settings.endfieldHdr.nativeTitle",
            "settings.endfieldHdr.sceneWhite",
            "settings.endfieldHdr.uiWhite",
            "settings.endfieldHdr.peak",
            "settings.endfieldHdr.highlights",
            "settings.endfieldHdr.curve",
        ],
    )
}

fn text(key: &str) -> String {
    t!(format!("settings.endfieldHdr.{key}"))
}

/// A value of the output that has its own row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Tuning {
    Scene,
    Interface,
    Peak,
    Highlights,
    Curve,
}

#[derive(Clone, Copy, Debug)]
enum Value {
    Level(Level),
    Factor(f64),
    Curve(HdrCurve),
}

pub struct HdrPage {
    status: Entity<Status<HdrStatus>>,
    /// Takes the reload that hands the values to a running game.
    efmr: Entity<Efmr>,
    acting: Acting,
    tuning: Outbox<Tuning, Value>,
    /// What the last start with EFMR logged about its output.
    last_run: Option<HdrReport>,
}

impl Acts for HdrPage {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

impl Sends<Tuning, Value> for HdrPage {
    type Answer = VulkanHdr;

    fn outbox(&mut self) -> &mut Outbox<Tuning, Value> {
        &mut self.tuning
    }

    fn deliver(&self) -> Delivery<Tuning, Value, VulkanHdr> {
        Box::new(|values| {
            let mut change = VulkanHdrChange::default();
            for value in values {
                match value {
                    (Tuning::Scene, Value::Level(level)) => change.paper_white = Some(level),
                    (Tuning::Interface, Value::Level(level)) => change.ui_white = Some(level),
                    (Tuning::Peak, Value::Level(level)) => change.peak = Some(level),
                    (Tuning::Highlights, Value::Factor(factor)) => change.highlights = Some(factor),
                    (Tuning::Curve, Value::Curve(curve)) => change.curve = Some(curve),
                    _ => {}
                }
            }
            graphics::endfield_hdr_set_vulkan(&change)
        })
    }

    fn delivered(&mut self, answer: Result<VulkanHdr>, cx: &mut Context<Self>) {
        let answer = answer.map(|settings| {
            self.status.update(cx, |state, cx| {
                if let Some(mut status) = state.value().cloned() {
                    status.vulkan_hdr.settings = Some(settings);
                    state.publish(status, cx);
                }
            });
        });
        if answer.is_err() {
            self.status.update(cx, |status, cx| status.refresh(cx));
        }
        self.efmr.update(cx, |efmr, cx| efmr.saved(answer, cx));
    }
}

fn mode_of(status: &HdrStatus) -> HdrMode {
    match status {
        HdrStatus { vulkan: true, .. } => HdrMode::Vulkan,
        HdrStatus { native: true, .. } => HdrMode::Native,
        HdrStatus { auto: true, .. } => HdrMode::Auto,
        _ => HdrMode::Off,
    }
}

impl HdrPage {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let updates = cx.updates();
        cx.observe(&updates, |_, _, cx| cx.notify()).detach();
        let sources = &[ComponentSource::Hdr, ComponentSource::Efmr, ComponentSource::Vulkan];
        Self {
            status: Status::new(sources, graphics::endfield_hdr_status, window, cx),
            efmr: Efmr::of(window, cx),
            acting: Acting::default(),
            tuning: Outbox::default(),
            last_run: None,
        }
    }

    fn busy(&self, cx: &App) -> bool {
        self.acting.is_busy() || cx.updates().read(cx).working().is_some()
    }

    fn look_at_last_run(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let record = task::attempt(endfield::efmr_runtime).await;
            let _ = this.update(cx, |this, cx| {
                this.last_run = record.ok().flatten().and_then(|record| record.hdr);
                cx.notify();
            });
        })
        .detach();
    }

    fn change(
        &mut self,
        id: &'static str,
        work: impl FnOnce() -> Result<HdrStatus> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let work = updates::perform("hdr", work, cx);
        let done = |page: &mut Self, status, cx: &mut Context<Self>| {
            page.status.update(cx, |state, cx| state.publish(status, cx));
            say(text("saved"), cx);
        };
        act(self, id, work, done, cx);
    }

    fn update_fork(&mut self, cx: &mut Context<Self>) {
        let work = updates::perform("hdr", graphics::endfield_hdr_update_fork, cx);
        let done = |page: &mut Self, update: graphics::HdrForkUpdate, cx: &mut Context<Self>| {
            let key = if update.applied { "updated" } else { "downloaded" };
            page.status.update(cx, |state, cx| state.publish(update.status, cx));
            say(t!(format!("settings.endfieldHdr.{key}"), version = update.updated), cx);
        };
        act(self, "update", work, done, cx);
    }

    /// The ways as one choice: they exclude each other.
    fn modes(&self, status: &HdrStatus, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mode = mode_of(status);
        let dx11 = status.backend.is_none_or(|backend| backend == RuntimeBackend::Dx11);
        let vulkan = if status.vulkan_hdr.ready { "vulkanDescription" } else { "vulkanNeedsEfmr" };
        let native = if dx11 { "nativeDescription" } else { "renodxNeedsDx11" };
        RadioList::new("hdr-mode", mode)
            .option(HdrMode::Off, t!("desktop.hdr.off"))
            .description(t!("desktop.hdr.offHint"))
            .option(HdrMode::Vulkan, text("vulkanTitle"))
            .description(text(vulkan))
            .disabled(!status.vulkan && !status.vulkan_hdr.can_use)
            .option(HdrMode::Native, text("nativeTitle"))
            .description(text(native))
            .disabled(!status.native && !status.can_use_native)
            .option(HdrMode::Auto, "Windows Auto HDR")
            .description(text("autoDescription"))
            .disabled(status.game_path.is_none())
            .locked(self.busy(cx))
            .on_change(cx.listener(|page, mode: &HdrMode, _, cx| {
                let mode = *mode;
                page.change("mode", move || graphics::endfield_hdr_set_mode(mode), cx);
            }))
    }

    fn notes(&self, status: &HdrStatus, cx: &App) -> Vec<Notice> {
        let primary = cx.session().read(cx).game().and_then(|game| game.primary_loader.clone());
        let primary = primary.as_deref();
        let mut notes = Vec::new();
        if status.conflict {
            notes.push(Notice::new(Tone::Danger, text("conflict")));
        }
        if status.vulkan_hdr.settings.as_ref().is_some_and(|settings| settings.read_only) {
            notes.push(Notice::new(Tone::Warning, t!("backend.endfieldHdr.vulkanProtected")));
        }
        // A way stays chosen while the other loader is current, but a start then goes without it.
        if status.vulkan && primary == Some("efmi") {
            notes.push(Notice::new(Tone::Info, text("vulkanIdle")));
        } else if status.native && primary == Some("efmr") {
            notes.push(Notice::new(Tone::Info, text("renodxIdle")));
        }
        if let Some(report) = self.last_run.filter(|_| status.vulkan) {
            notes.push(match report {
                HdrReport::On { peak: Some(peak), .. } => {
                    Notice::new(Tone::Success, t!("settings.endfieldHdr.lastRunOn", peak = peak))
                }
                HdrReport::On { peak: None, .. } => Notice::new(Tone::Success, text("lastRunOnDefault")),
                HdrReport::Off { reason } => {
                    let reason = match reason {
                        HdrOffReason::Disabled => "disabled",
                        HdrOffReason::Display => "display",
                        HdrOffReason::Failed => "failed",
                        HdrOffReason::Other => "other",
                    };
                    let reason = text(&format!("lastRunReasons.{reason}"));
                    Notice::new(Tone::Warning, t!("settings.endfieldHdr.lastRunOff", reason = reason))
                }
            });
        }
        notes
    }

    /// A brightness that the runtime chooses or the user sets.
    fn level(
        &self,
        field: Tuning,
        name: &str,
        level: Level,
        range: [f64; 2],
        start: f64,
        automatic: bool,
        cx: &mut Context<Self>,
    ) -> SettingRow {
        let id = SharedString::from(name.to_owned());
        let nits = match level {
            Level::Nits(nits) => Some(nits),
            Level::Auto => None,
        };
        let slider = nits.map(|nits| {
            div().w(px(280.)).child(
                Slider::new(SharedString::from(format!("{name}-value")), nits)
                    .range(range[0], range[1])
                    .step(1.)
                    .unit(text("nits"))
                    .field()
                    .on_commit(cx.listener(move |page, nits: &f64, _, cx| {
                        send(page, [(field, Value::Level(Level::Nits(*nits)))], cx);
                    })),
            )
        });
        let source = automatic.then(|| {
            Segmented::new(SharedString::from(format!("{name}-source")), nits.is_some())
                .small()
                .option(false, text("peakAuto"))
                .option(true, text("peakManual"))
                .on_change(cx.listener(move |page, manual: &bool, _, cx| {
                    let level = if *manual { Level::Nits(start) } else { Level::Auto };
                    send(page, [(field, Value::Level(level))], cx);
                }))
        });
        SettingRow::new(id, text(name))
            .description(text(&format!("{name}Hint")))
            .control(div().flex().flex_wrap().items_center().gap(px(10.)).children(slider).children(source))
    }

    fn tuning(&self, settings: &VulkanHdr, cx: &mut Context<Self>) -> SettingGroup {
        let white = [80., 500.];
        let start = match settings.paper_white {
            Level::Nits(nits) => nits,
            Level::Auto => WHITE,
        };
        let mut group = SettingGroup::new(text("vulkanTuning")).description(text("vulkanTuningHint"));
        // Before it calibrated itself, the runtime had one white for everything.
        group = match settings.ui_white {
            None => group.child(self.level(Tuning::Scene, "paperWhite", settings.paper_white, white, start, false, cx)),
            Some(interface) => group
                .child(self.level(Tuning::Scene, "sceneWhite", settings.paper_white, white, start, true, cx))
                .child(self.level(Tuning::Interface, "uiWhite", interface, white, start, true, cx)),
        };
        group
            .child(self.level(Tuning::Peak, "peak", settings.peak, [400., 10000.], PEAK, true, cx))
            .child(
                SettingRow::new("highlights", text("highlights")).description(text("highlightsHint")).control(
                    div().w(px(280.)).child(
                        Slider::new("highlights", settings.highlights)
                            .range(0., 2.)
                            .step(0.05)
                            .unit("×")
                            .marks([1.])
                            .field()
                            .on_commit(cx.listener(|page, factor: &f64, _, cx| {
                                send(page, [(Tuning::Highlights, Value::Factor(*factor))], cx);
                            })),
                    ),
                ),
            )
            .child(
                SettingRow::new("curve", text("curve")).description(text("curveHint")).control(
                    Segmented::new("curve", settings.curve)
                        .option(HdrCurve::Gamma22, "Gamma 2.2")
                        .option(HdrCurve::Srgb, "sRGB")
                        .on_change(cx.listener(|page, curve: &HdrCurve, _, cx| {
                            send(page, [(Tuning::Curve, Value::Curve(*curve))], cx);
                        })),
                ),
            )
    }

    fn component(&self, status: &HdrStatus, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let busy = self.busy(cx);
        let installed = status.local.is_some();
        let build = status.local.as_ref().or(status.available.as_ref());
        let held = status.available.as_ref().and_then(|build| build.version.as_deref());
        let release = ForkRelease::new(Some(&status.fork_updates), held, VersionState::Current);
        let row = VersionRow::new("hdr", text("bundled"))
            .in_use(status.native && installed)
            .local(build.and_then(|build| build.version.clone()))
            .build(build.map(|build| build.build.clone()))
            .latest(release.latest.clone(), release.state)
            .action(release.released.then(|| {
                Button::new("update", t!("settings.mi.update"))
                    .small()
                    .tooltip(text("updateHint"))
                    .loading(self.acting.is("update"))
                    .disabled(busy)
                    .on_click(cx.listener(|page, _, _, cx| page.update_fork(cx)))
            }));
        let install = Button::new("install", text(if installed { "reinstall" } else { "install" }))
            .small()
            .loading(self.acting.is("install"))
            .disabled(busy || status.available.is_none())
            .on_click(cx.listener(|page, _, _, cx| page.change("install", graphics::endfield_hdr_install, cx)));
        // While EFMI runs over Vulkan the choice above already says what is missing.
        let dx11 = status.backend.is_none_or(|backend| backend == RuntimeBackend::Dx11);
        let missing: Vec<_> = status.checks.iter().filter(|check| dx11 && !check.ok).collect();
        let checks = (!missing.is_empty()).then(|| {
            let list = missing
                .into_iter()
                .fold(CheckList::new(), |list, check| list.item(false, format!("{}：{}", check.title, check.message)));
            div().flex().flex_col().gap(px(6.)).child(text("requirements")).child(list)
        });
        let root = status.root.clone();
        let mut component = Component::new("RenoDX + ReShade").description(text("componentDescription"));
        if installed {
            component = component.action(
                IconButton::new("folder", Lucide::FolderOpen, text("openFolder"))
                    .on_click(move |_, _, cx| open_path(&root, cx)),
            );
        }
        component
            .action(source_button("source", SOURCE))
            .action(install)
            .row(row)
            .note(status.available.is_none().then(|| Notice::new(Tone::Warning, text("bundleMissing"))))
            .note(status.fork_updates.error.clone().map(|error| Notice::new(Tone::Warning, error)))
            .note(checks)
    }
}

impl SettingsPart for HdrPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        Efmr::head(&self.efmr, head.description(text("summary")), cx).action(check_button(cx).tooltip(last_checked(cx)))
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.acting.clear();
        self.status.update(cx, |status, cx| status.show(shown, cx));
        if shown {
            self.look_at_last_run(cx);
        }
    }
}

impl Render for HdrPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.status.read(cx);
        let (failure, loading, value) = (state.failure(), state.is_loading(), state.value().cloned());
        let page = groups().children(self.acting.notice()).children(failure);
        let Some(status) = value else {
            return page.when(loading, |page| page.child(placeholder_rows(6)));
        };
        let settings = status.vulkan_hdr.settings.clone().filter(|settings| status.vulkan && !settings.read_only);
        page.child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(self.modes(&status, cx))
                .when(self.acting.is("mode"), |modes| {
                    modes.child(
                        div()
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(Spinner::new())
                            .child(text("processing")),
                    )
                })
                .children(self.notes(&status, cx)),
        )
        .children(settings.map(|settings| self.tuning(&settings, cx)))
        .child(self.component(&status, cx))
    }
}
