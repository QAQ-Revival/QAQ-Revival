//! Pictures and links of published Mods that are missing.

use qaqr_core::{api::developer as api, net::qaqm, prefs, task};
use qaqr_ui::prelude::*;

use super::{ADMIN_KEY, CloudSheet, Images};
use crate::market::parts::heading;

impl CloudSheet {
    pub(super) fn fill_images(&mut self, cx: &mut Context<Self>) {
        let key = self.admin_key.trim().to_owned();
        self.images = Images::Running;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || api::dev_fill_missing_images(&key, Some(&qaqm::server_url()))).await;
            this.update(cx, |this, cx| {
                this.images = match result {
                    Ok(images) => Images::Done(images),
                    Err(error) => Images::Failed(error.to_string().into()),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn repair_page(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let filling = matches!(self.images, Images::Running);
        let key = TextField::new("admin-key", self.admin_key.clone())
            .password()
            .placeholder(t!("settings.developer.adminKey"))
            .disabled(filling)
            .on_change(cx.listener(|this, value: &SharedString, _, cx| {
                this.admin_key = value.clone();
                prefs::set(ADMIN_KEY, value.to_string());
                cx.notify();
            }));
        let fill = Button::new("fill", t!("market.cloud.fillMissingImages"))
            .loading(filling)
            .disabled(self.state.running || self.admin_key.trim().is_empty())
            .on_click(cx.listener(|this, _, _, cx| this.fill_images(cx)));
        let result = match &self.images {
            Images::Failed(error) => Some(Notice::new(Tone::Danger, error.clone())),
            Images::Done(images) => {
                let title = t!(
                    "market.cloud.fillImagesSummary",
                    total = images.total,
                    filled = images.filled.len(),
                    skipped = images.skipped.len(),
                    errorCount = images.failed.len()
                );
                let mut lines: Vec<String> = images.filled.iter().map(|item| format!("#{} {}", item.id, item.name)).collect();
                let left_out = images.skipped.iter().chain(&images.failed);
                let left_out: Vec<String> = left_out.map(|item| format!("#{} {}（{}）", item.id, item.name, item.reason)).collect();
                if !left_out.is_empty() {
                    lines.push(format!("{}{}", t!("market.cloud.skippedPrefix"), left_out.join(" · ")));
                }
                let tone = if images.failed.is_empty() { Tone::Success } else { Tone::Warning };
                Some(if lines.is_empty() { Notice::new(tone, title) } else { Notice::new(tone, lines.join("\n")).title(title) })
            }
            _ => None,
        };
        div()
            .id("repair")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(t!("market.cloud.imageRepair"), None, tokens))
            .child(div().text_color(tokens.fg3).text_size(text::SMALL).child(t!("desktop.developer.imagesHint")))
            .child(div().flex().items_center().gap(px(8.)).child(div().flex_1().min_w_0().child(key)).child(fill))
            .children(result)
            .into_any_element()
    }
}
