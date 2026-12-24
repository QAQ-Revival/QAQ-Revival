//! What to hand to someone who helps, and what can be cleaned.

use qaqr_core::api::{
    desktop,
    maintenance::{self, CacheBucket, CacheKind},
};
use qaqr_ui::prelude::*;

use crate::{
    registry::{SettingsPart, groups},
    status::handler,
    work::{Loaded, act, bytes, read},
};

const HELP: &str = "https://www.qaqm.top/faq";

/// The one thing that runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Work {
    Scan,
    Diagnostics,
    Clean(CacheKind),
    Export,
    Import,
}

#[derive(Default)]
pub struct MaintenancePage {
    buckets: Loaded<Vec<CacheBucket>>,
    working: Option<Work>,
}

impl MaintenancePage {
    pub const FINDS: &[&str] = &[
        "settings.maintenance.exportDiagnostics",
        "settings.maintenance.modTroubleshooting",
        "settings.maintenance.storage",
        "settings.maintenance.cacheNames.downloads",
        "settings.maintenance.cacheNames.components",
        "settings.maintenance.cacheNames.temp",
        "settings.maintenance.cacheNames.covers",
        "settings.maintenance.cacheNames.browser",
        "desktop.settings.presetsFile",
    ];

    /// Notes what runs. False when something else does.
    fn begin(&mut self, work: Work, cx: &mut Context<Self>) -> bool {
        let free = self.working.is_none();
        if free {
            self.working = Some(work);
            cx.notify();
        }
        free
    }

    fn scan(&mut self, cx: &mut Context<Self>) {
        if self.begin(Work::Scan, cx) {
            read(
                cx,
                || Ok(maintenance::maintenance_list_caches()),
                |page| {
                    page.working = None;
                    &mut page.buckets
                },
            );
        }
    }

    fn diagnostics(&mut self, cx: &mut Context<Self>) {
        if self.begin(Work::Diagnostics, cx) {
            act(cx, maintenance::maintenance_export_diagnostics, |page, saved, cx| {
                page.working = None;
                if let Some(Some(saved)) = saved {
                    let path = saved.path.display().to_string();
                    Toast::new(t!("settings.maintenance.diagnosticsExported", path = path))
                        .success()
                        .action(t!("common.actions.open"), move |_, cx| crate::work::reveal(saved.path.clone(), cx))
                        .show(cx);
                }
            });
        }
    }

    fn ask_to_clean(&mut self, bucket: CacheBucket, window: &mut Window, cx: &mut Context<Self>) {
        let agreed = handler(cx, move |page, _, cx| page.clean(bucket.kind, cx));
        Question::new(t!("settings.maintenance.cleanTitle", name = bucket.kind.name()))
            .detail(t!(
                "settings.maintenance.cleanDescription",
                size = bytes(bucket.bytes),
                detail = bucket.kind.details()
            ))
            .action(t!("settings.maintenance.clean"))
            .danger()
            .then(window, cx, agreed);
    }

    fn clean(&mut self, kind: CacheKind, cx: &mut Context<Self>) {
        if self.begin(Work::Clean(kind), cx) {
            act(
                cx,
                move || maintenance::maintenance_clear_cache(kind),
                |page, cleaned, cx| {
                    page.working = None;
                    let Some(cleaned) = cleaned else { return page.scan(cx) };
                    let size = bytes(cleaned.freed);
                    let text = match cleaned.failed {
                        0 => t!("settings.maintenance.cleaned", size = size),
                        count => t!("settings.maintenance.cleanedPartly", size = size, count = count),
                    };
                    Toast::new(text).success().show(cx);
                    page.buckets = Loaded::Ready(cleaned.buckets);
                },
            );
        }
    }

    fn export_presets(&mut self, cx: &mut Context<Self>) {
        if self.begin(Work::Export, cx) {
            act(cx, maintenance::config_export, |page, saved, cx| {
                page.working = None;
                if let Some(Some(path)) = saved {
                    Toast::new(t!("desktop.settings.presetsExported"))
                        .success()
                        .action(t!("common.actions.open"), move |_, cx| crate::work::reveal(path.clone(), cx))
                        .show(cx);
                }
            });
        }
    }

    fn import_presets(&mut self, cx: &mut Context<Self>) {
        if self.begin(Work::Import, cx) {
            act(cx, maintenance::config_import, |page, count, cx| {
                page.working = None;
                if let Some(Some(count)) = count {
                    Toast::new(t!("backend.ipc.settings.presetsImported", importedCount = count)).success().show(cx);
                }
            });
        }
    }

    fn storage(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let busy = self.working.is_some();
        let group = SettingGroup::new(t!("settings.maintenance.storage")).action(
            Button::new("rescan", t!("settings.maintenance.rescan"))
                .small()
                .ghost()
                .icon(Lucide::RefreshCw)
                .loading(self.working == Some(Work::Scan))
                .disabled(busy)
                .on_click(cx.listener(|page, _, _, cx| page.scan(cx))),
        );
        let Some(buckets) = self.buckets.get() else {
            return group.child(self.buckets.placeholder(handler(cx, |page, _, cx| page.scan(cx))));
        };
        group.children(buckets.iter().map(|bucket| {
            let bucket = *bucket;
            let tokens = cx.tokens();
            let some = bucket.bytes > 0;
            let size = div().text_color(if some { tokens.fg } else { tokens.fg3 }).child(match some {
                true => bytes(bucket.bytes),
                false => t!("settings.maintenance.cacheEmpty"),
            });
            let id = SharedString::from(format!("{:?}", bucket.kind));
            SettingRow::new(id.clone(), bucket.kind.name())
                .description(bucket.kind.details())
                .when_some(bucket.blocked, |row, blocked| row.note(Tone::Warning, blocked.label()))
                .control(size)
                .when(some, |row| {
                    row.control(
                        Button::new(("clean", bucket.kind as usize), t!("settings.maintenance.clean"))
                            .loading(self.working == Some(Work::Clean(bucket.kind)))
                            .disabled(busy || bucket.blocked.is_some())
                            .on_click(cx.listener(move |page, _, window, cx| page.ask_to_clean(bucket, window, cx))),
                    )
                })
        }))
    }
}

impl SettingsPart for MaintenancePage {
    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        if shown {
            self.scan(cx);
        }
    }
}

impl Render for MaintenancePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.working.is_some();
        groups()
            .child(
                SettingGroup::new(t!("settings.maintenance.troubleshooting"))
                    .child(
                        SettingRow::new("diagnostics", t!("settings.maintenance.exportDiagnostics"))
                            .description(t!("settings.maintenance.exportDiagnosticsHint"))
                            .control(
                                Button::new("export-diagnostics", t!("settings.maintenance.exportDiagnosticsAction"))
                                    .icon(Lucide::FileArchive)
                                    .loading(self.working == Some(Work::Diagnostics))
                                    .disabled(busy)
                                    .on_click(cx.listener(|page, _, _, cx| page.diagnostics(cx))),
                            ),
                    )
                    .child(
                        SettingRow::new("help", t!("settings.maintenance.modTroubleshooting"))
                            .description(t!("settings.maintenance.helpHint"))
                            .control(
                                Button::new("open-help", t!("settings.maintenance.openHelp"))
                                    .trailing(Lucide::ExternalLink)
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        act(cx, || desktop::open_external_url(HELP), |_, _, _| ());
                                    })),
                            ),
                    ),
            )
            .child(self.storage(cx))
            .child(
                SettingGroup::new(t!("desktop.settings.exchange")).child(
                    SettingRow::new("presets-file", t!("desktop.settings.presetsFile"))
                        .description(t!("desktop.settings.presetsFileHint"))
                        .control(
                            Button::new("export-presets", t!("common.actions.export"))
                                .loading(self.working == Some(Work::Export))
                                .disabled(busy)
                                .on_click(cx.listener(|page, _, _, cx| page.export_presets(cx))),
                        )
                        .control(
                            Button::new("import-presets", t!("common.actions.import"))
                                .loading(self.working == Some(Work::Import))
                                .disabled(busy)
                                .on_click(cx.listener(|page, _, _, cx| page.import_presets(cx))),
                        ),
                ),
            )
    }
}
