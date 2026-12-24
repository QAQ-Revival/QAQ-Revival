//! Where the records come from: the address, the log it was found in, and what can be done with it.

use qaqr_core::api::wuwa::{self, GachaExport, pool_name};
use qaqr_ui::prelude::*;

use super::GachaPage;

const CREDIT: &str = "https://github.com/lyndon0na/wuwa-gacha-export";

impl GachaPage {
    /// The address with the ways to find it.
    pub(super) fn source_panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let busy = self.is_busy();
        let known = !self.url.trim().is_empty();
        let path = self.state.as_ref().and_then(|state| state.source_path.clone());
        let label = div().text_size(text::SMALL).text_color(tokens.fg3);
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                Labeled::new(
                    t!("gacha.urlLabel"),
                    TextField::new("url", self.url.clone())
                        .placeholder(t!("gacha.urlPlaceholder"))
                        .mono()
                        .clearable()
                        .disabled(busy)
                        .on_change(cx.listener(|this, text: &SharedString, _, cx| {
                            this.typed = true;
                            this.url = text.clone();
                            cx.notify();
                        })),
                ),
            )
            .children(path.map(|path| {
                let path = path.display().to_string();
                div()
                    .id("source")
                    .text_size(text::SMALL)
                    .text_color(tokens.fg3)
                    .truncate()
                    .tooltip(qaqr_ui::label::tooltip(path.clone()))
                    .child(t!("gacha.source", path = path))
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(
                        Button::new("extract", t!("gacha.extract"))
                            .small()
                            .icon(Lucide::ScanSearch)
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.extract(cx, || wuwa::wuwa_gacha_extract().map(Some));
                            })),
                    )
                    .child(
                        Button::new("folder", t!("gacha.chooseFolder"))
                            .small()
                            .icon(Lucide::FolderOpen)
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| this.extract(cx, wuwa::wuwa_gacha_choose_folder))),
                    )
                    .child(
                        Button::new("log", t!("gacha.chooseLog"))
                            .small()
                            .icon(Lucide::FileText)
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| this.extract(cx, wuwa::wuwa_gacha_choose_log))),
                    )
                    .child(
                        Button::new("copy", t!("gacha.copy"))
                            .small()
                            .icon(Lucide::Copy)
                            .disabled(busy || !known)
                            .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
                    )
                    .child(
                        Button::new("save-url", t!("gacha.saveUrl"))
                            .small()
                            .icon(Lucide::Save)
                            .disabled(busy || !known)
                            .on_click(cx.listener(|this, _, _, cx| this.export(GachaExport::Url, cx))),
                    ),
            )
            .child(label.line_height(relative(1.5)).child(t!("gacha.urlHelp")))
    }

    /// The buttons of the bar once there are records.
    pub(super) fn actions(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let busy = self.is_busy();
        let fetching = self.state.as_ref().is_some_and(|state| state.busy);
        let page = cx.entity().downgrade();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .child(
                Button::new("source-button", t!("gacha.urlLabel")).ghost().icon(Lucide::Link).popover(move |_, cx| {
                    let panel = page.update(cx, |this, cx| this.source_panel(cx).into_any_element());
                    div().w(px(440.)).p(px(16.)).children(panel.ok())
                }),
            )
            .child(Button::new("export", t!("common.actions.export")).icon(Lucide::Upload).disabled(busy).menu(view_menu(
                cx,
                |_, _, cx| {
                    Menu::new()
                        .item(
                            MenuItem::new(t!("gacha.exportJson"))
                                .icon(Lucide::Braces)
                                .on_click(cx.listener(|this, _, _, cx| this.export(GachaExport::Json, cx))),
                        )
                        .item(
                            MenuItem::new(t!("gacha.exportReport"))
                                .icon(Lucide::FileText)
                                .on_click(cx.listener(|this, _, _, cx| this.export(GachaExport::Report, cx))),
                        )
                        .separator()
                        .item(
                            MenuItem::new(t!("gacha.import"))
                                .icon(Lucide::FileInput)
                                .on_click(cx.listener(|this, _, _, cx| this.import(cx))),
                        )
                        .separator()
                        .item(
                            MenuItem::new(t!("gacha.credit"))
                                .icon(Lucide::ExternalLink)
                                .on_click(|_, _, cx| cx.open_url(CREDIT)),
                        )
                },
            )))
            .child(if fetching {
                Button::new("cancel", t!("gacha.cancel")).on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
            } else {
                Button::new("fetch", t!("gacha.fetch"))
                    .primary()
                    .icon(Lucide::RefreshCw)
                    .loading(busy)
                    .tooltip(t!("gacha.instructions"))
                    .on_click(cx.listener(|this, _, _, cx| this.fetch(cx)))
            })
    }

    /// The pool being asked for.
    pub(super) fn progress_line(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let state = self.state.as_ref().filter(|state| state.busy)?;
        let tokens = cx.tokens().clone();
        let (fraction, text) = match &state.progress {
            Some(progress) => (
                Some(progress.current.saturating_sub(1) as f32 / progress.total.max(1) as f32),
                t!("gacha.progress", pool = pool_name(progress.id), current = progress.current, total = progress.total),
            ),
            None => (None, t!("gacha.loading")),
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(ProgressBar::new(fraction).thin())
                .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(text)),
        )
    }

    /// What went wrong, and what the shown records lack.
    pub(super) fn notices(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut notices = Vec::new();
        if let Some(error) = &self.error {
            let dismiss = cx.listener(|this, _: &(), _, cx| {
                this.error = None;
                cx.notify();
            });
            let notice = Notice::new(Tone::Danger, error.clone()).on_dismiss(move |window, cx| dismiss(&(), window, cx));
            notices.push(notice.into_any_element());
        }
        let Some(state) = &self.state else { return notices };
        if let Some(warning) = &state.warning {
            notices.push(Notice::new(Tone::Warning, warning.clone()).into_any_element());
        }
        if let Some(snapshot) = state.snapshot.as_ref().filter(|snapshot| !snapshot.complete) {
            let failed = snapshot.failed_pools.iter().map(|pool| format!("{}：{}", pool_name(pool.id), pool.error));
            let text = failed.collect::<Vec<_>>().join("\n");
            notices.push(if text.is_empty() {
                Notice::new(Tone::Warning, t!("gacha.partial")).into_any_element()
            } else {
                Notice::new(Tone::Warning, text).title(t!("gacha.partial")).into_any_element()
            });
        }
        notices
    }
}
