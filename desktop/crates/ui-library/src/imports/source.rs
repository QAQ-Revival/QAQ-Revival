//! Where the Mods come from, for an import that was started without files.

use qaqr_core::system::files;
use qaqr_ui::prelude::*;

use super::sheet::ImportSheet;

const PACK_PAGE: &str = "https://www.qaqm.top/download";
const ARCHIVE_TOOL_PAGE: &str = "https://pan.quark.cn/s/64155f7ee7ea";

impl ImportSheet {
    pub(super) fn sources(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Menu {
        Menu::new()
            .item(MenuItem::new(t!("desktop.import.files")).icon(Lucide::FileArchive).on_click(
                cx.listener(|this, _, _, cx| this.flow.update(cx, |flow, cx| flow.pick_files(cx))),
            ))
            .item(MenuItem::new(t!("desktop.import.folder")).icon(Lucide::Folder).on_click(
                cx.listener(|this, _, _, cx| this.flow.update(cx, |flow, cx| flow.pick_folder(cx))),
            ))
    }

    pub(super) fn source(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let link = |id: &'static str, label: String, address: &'static str| {
            Button::new(id, label).small().ghost().trailing(Lucide::ExternalLink).on_click(move |_, window, cx| {
                crate::overview::perform(move || files::open_url(address).map(|()| String::new()), window, cx);
            })
        };
        div()
            .size_full()
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(18.))
                    .rounded(radius::CARD)
                    .border_2()
                    .border_dashed()
                    .border_color(tokens.line_strong)
                    .drag_over::<ExternalPaths>({
                        let (fill, line) = (tokens.accent_soft, tokens.accent);
                        move |style, _, _, _| style.bg(fill).border_color(line)
                    })
                    .child(
                        div()
                            .size(px(64.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(tokens.accent_soft)
                            .child(icon(Lucide::PackageOpen, px(28.), tokens.accent_text)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(text::LARGE)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t!("desktop.import.dropHere")),
                            )
                            .child(
                                div().text_size(text::SMALL).text_color(tokens.fg3).child(t!("desktop.import.supported")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(
                                Button::new("files", t!("desktop.import.files")).primary().icon(Lucide::FileArchive).on_click(
                                    cx.listener(|this, _, _, cx| this.flow.update(cx, |flow, cx| flow.pick_files(cx))),
                                ),
                            )
                            .child(Button::new("folder", t!("desktop.import.folder")).icon(Lucide::Folder).on_click(
                                cx.listener(|this, _, _, cx| this.flow.update(cx, |flow, cx| flow.pick_folder(cx))),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_center()
                    .gap(px(4.))
                    .child(link("get-pack", t!("characters.import.getIntegratedPackage"), PACK_PAGE))
                    .child(link("get-tool", t!("characters.import.getArchiveTool"), ARCHIVE_TOOL_PAGE)),
            )
            .into_any_element()
    }
}
