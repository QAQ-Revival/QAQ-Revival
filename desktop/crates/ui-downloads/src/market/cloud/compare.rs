//! What the cloud drives have and the market does not.

use qaqr_core::api::developer::BatchMode;
use qaqr_ui::prelude::*;

use super::CloudSheet;
use crate::market::parts::heading;

impl CloudSheet {
    pub(super) fn publish_pending(&mut self, cx: &mut Context<Self>) {
        let mut request = self.request(BatchMode::Replace);
        request.mod_ids = self.pending.iter().copied().collect();
        if !request.mod_ids.is_empty() {
            self.start(request, false, cx);
        }
    }

    pub(super) fn compare_page(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(items) = &self.state.items else {
            let text = t!(if self.state.running { "common.status.loading" } else { "desktop.developer.compareHint" });
            return EmptyState::new(Lucide::CloudCog, text).into_any_element();
        };
        let waiting = items.iter().filter(|item| item.is_pending()).count();
        let end = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(Badge::new(t!("market.cloud.pendingCount", filterCount = waiting)).tone(Tone::Warning))
            .child(Badge::new(t!("market.cloud.publishedCount", filterCount = items.len() - waiting)).tone(Tone::Success))
            .when(waiting > 0, |end| {
                end.child(Button::new("all-pending", t!("market.cloud.selectPending")).ghost().small().on_click(cx.listener(
                    |this, _, _, cx| {
                        let items = this.state.items.iter().flatten().filter(|item| item.is_pending());
                        this.pending = items.map(|item| item.id).collect();
                        cx.notify();
                    },
                )))
            });
        let row = cx.processor(|this: &mut Self, index: usize, _, cx| {
            let item = this.state.items.as_ref().and_then(|items| items.get(index));
            let Some(item) = item else { return div().into_any_element() };
            let name = if item.char.is_empty() { item.name.clone() } else { format!("[{}] {}", item.char, item.name) };
            let (id, pending) = (item.id, item.is_pending());
            let label: AnyElement = if pending {
                Checkbox::new(("pending", index), this.pending.contains(&id))
                    .label(name)
                    .disabled(this.state.running)
                    .on_change(cx.listener(move |this, _: &bool, _, cx| {
                        if !this.pending.remove(&id) {
                            this.pending.insert(id);
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            } else {
                div().pl(px(26.)).truncate().child(name).into_any_element()
            };
            div()
                .size_full()
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().child(label))
                .child(div().flex_none().text_size(text::SMALL).text_color(cx.tokens().fg3).child(format!("#{id}")))
                .child(Badge::new(item.status.clone()).tone(if pending { Tone::Warning } else { Tone::Success }))
                .into_any_element()
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(heading(t!("market.cloud.compareSummary", count = items.len()), Some(end.into_any_element()), tokens))
            .child(
                div().flex_1().min_h_0().child(
                    VirtualList::new("items", &self.items_list, items.len(), row).item_height(px(32.)).gap(px(0.)).padding(px(0.)),
                ),
            )
            .into_any_element()
    }
}
