//! The settings window and the in-game window share the same EFMR switches.

use qaqr_core::{
    api::{
        desktop,
        endfield::{self, Diagnostic, DiagnosticChange, Diagnostics},
    },
    task,
    view::efmr_keys::chord_name,
};
use qaqr_ui::prelude::*;

use Diagnostic::*;

fn text(key: &str) -> String {
    t!(format!("desktop.efmr.diagnostics.{key}"))
}

#[derive(Default)]
pub struct DiagnosticsPanel {
    settings: Option<Diagnostics>,
    error: Option<String>,
    reading: bool,
    saving: Option<&'static str>,
}

struct Shared(WeakEntity<DiagnosticsPanel>);
impl Global for Shared {}

impl DiagnosticsPanel {
    pub fn shared(cx: &mut App) -> Entity<Self> {
        if let Some(panel) = cx.try_global::<Shared>().and_then(|shared| shared.0.upgrade()) {
            return panel;
        }
        let panel = cx.new(|_| Self::default());
        cx.set_global(Shared(panel.downgrade()));
        panel
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.saving.is_some() || self.reading {
            return;
        }
        self.reading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(endfield::efmr_diagnostics).await;
            let _ = this.update(cx, |this, cx| {
                this.reading = false;
                if this.saving.is_none() {
                    this.error = result.as_ref().err().map(ToString::to_string);
                    this.settings = result.ok();
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save(&mut self, change: DiagnosticChange, window: &mut Window, cx: &mut Context<Self>) {
        if self.reading || self.saving.is_some() {
            return;
        }
        self.saving = Some(match change {
            DiagnosticChange::Switch { field, .. } => field.name(),
            DiagnosticChange::Frames(_) => "frames",
        });
        cx.notify();
        let window = window.window_handle();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || endfield::efmr_set_diagnostic(change)).await;
            let _ = this.update(cx, |this, cx| {
                this.saving = None;
                let toast = match result {
                    Ok(update) => {
                        this.settings = Some(update.settings);
                        match update.warning {
                            Some(warning) => Toast::new(warning).warning(),
                            None if update.applied => Toast::new(text("applied")).success(),
                            None => Toast::new(text("saved")).success(),
                        }
                    }
                    Err(error) => {
                        this.refresh(cx);
                        Toast::error(&error)
                    }
                };
                let _ = window.update(cx, |_, window, cx| toast.key("efmr-diagnostics").show_in(window, cx));
                cx.notify();
            });
        })
        .detach();
    }

    fn row(&self, field: Diagnostic, settings: &Diagnostics, disabled: bool, cx: &Context<Self>) -> SettingRow {
        let name = field.name();
        let on = settings.switches.contains(&field);
        let mut row = SettingRow::new(name, text(name)).disabled(disabled);
        if field == Hunting {
            row = row.description(if settings.capture_key == "off" {
                text("unbound")
            } else {
                t!("desktop.efmr.diagnostics.captureKey", key = chord_name(&settings.capture_key))
            });
        } else if !matches!(field, Menu | Controls | Arguments | Luminance | Dispatches) {
            row = row.description(text(&format!("hints.{name}")));
        }
        if field == Probe && on {
            row = row.control(
                Button::new("probe-again", text("again"))
                    .small()
                    .disabled(disabled || self.reading || self.saving.is_some())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.save(DiagnosticChange::Switch { field: Probe, on: true }, window, cx);
                    })),
            );
        }
        if self.saving == Some(name) {
            row = row.control(Spinner::new());
        }
        row.control(Switch::new(name, on).disabled(disabled || self.reading || self.saving.is_some()).on_change(
            cx.listener(move |this, on: &bool, window, cx| {
                this.save(DiagnosticChange::Switch { field, on: *on }, window, cx);
            }),
        ))
    }

    fn captures(&self, settings: &Diagnostics, paused: bool, cx: &Context<Self>) -> SettingGroup {
        let group = SettingGroup::new(text("captureGroup"));
        if settings.hunting_protected {
            return group.child(Notice::new(
                Tone::Warning,
                t!("desktop.efmr.diagnostics.protected", file = "efmr-hunting.ini"),
            ));
        }
        if settings.temporary {
            return group.child(Notice::new(Tone::Info, text("temporary")));
        }
        let group = group.child(self.row(Hunting, settings, paused, cx));
        if !settings.switches.contains(&Hunting) {
            return group;
        }
        let frames = (1..=4).fold(Segmented::new("capture-count", settings.frames).small(), |choices, n| {
            choices.option(n, n.to_string()).disabled(paused || self.reading || self.saving.is_some())
        });
        group
            .child(
                SettingRow::new("frames", text("frames"))
                    .disabled(paused)
                    .when(self.saving == Some("frames"), |row| row.control(Spinner::new()))
                    .control(frames.on_change(cx.listener(|this, n: &u8, window, cx| {
                        this.save(DiagnosticChange::Frames(*n), window, cx);
                    }))),
            )
            .children(Diagnostic::CAPTURES.map(|field| self.row(field, settings, paused, cx)))
    }
}

impl Render for DiagnosticsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().w_full().flex().flex_col().gap(px(18.));
        let Some(settings) = &self.settings else {
            return match &self.error {
                Some(error) => {
                    let panel = cx.weak_entity();
                    page.child(InlineError::new(error.clone()).busy(self.reading).on_retry(move |_, cx| {
                        let _ = panel.update(cx, |this, cx| this.refresh(cx));
                    }))
                }
                None => page.children((0..6).map(|_| Skeleton::new().height(px(48.)))),
            };
        };
        let root = settings.root.clone();
        let folder = Button::new("diagnostic-folder", text("folder")).small().icon(Lucide::FolderOpen).on_click(
            move |_, window, cx| {
                let root = root.clone();
                window
                    .spawn(cx, async move |cx| {
                        if let Err(error) = task::attempt(move || desktop::open_path_in_explorer(&root)).await {
                            let _ = cx.update(|window, cx| Toast::error(&error).show_in(window, cx));
                        }
                    })
                    .detach();
            },
        );
        let mut local = SettingGroup::new(text("local")).action(folder);
        if settings.log_protected {
            local = local.child(Notice::new(
                Tone::Warning,
                t!("desktop.efmr.diagnostics.protected", file = "efmr-diagnostics.ini"),
            ));
        } else {
            local = local.child(self.row(Log, settings, false, cx));
        }
        let paused = !settings.log_protected && !settings.switches.contains(&Log);
        let reports = SettingGroup::new(text("reports"))
            .children(Diagnostic::REPORTS.map(|field| self.row(field, settings, paused, cx)));
        page.when(!settings.supported, |page| page.child(Notice::new(Tone::Warning, text("upgrade"))))
            .child(local.child(self.row(Probe, settings, paused, cx)))
            .child(self.captures(settings, paused, cx))
            .when(!settings.log_protected, |page| page.child(reports))
    }
}
