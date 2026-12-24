//! Choosing the Mods to upload, and uploading them.

use qaqr_core::{
    api::{
        characters::LocalMod,
        developer::{self as api, BatchMode, LogLevel},
        market,
    },
    task,
};
use qaqr_ui::prelude::*;

use super::CloudSheet;
use crate::market::{
    parts::{self, heading},
    publishing::Tool,
};

impl CloudSheet {
    pub(super) fn upload(&mut self, cx: &mut Context<Self>) {
        let mut request = self.request(BatchMode::Upload);
        if !self.choice.is_all() {
            request.mod_names = self.chosen().map(|local| local.folder_name.clone()).collect();
        }
        self.start(request, false, cx);
    }

    /// Uploads only Mods with a picture that the market does not have.
    pub(super) fn upload_missing_with_picture(&mut self, cx: &mut Context<Self>) {
        if !parts::take_script(&self.publishing, Tool::Cloud, cx) {
            return;
        }
        let mods: Vec<LocalMod> = self.chosen().cloned().collect();
        self.state.items = None;
        self.state.start(t!("market.cloud.checkingImages"), false);
        self.log.open = true;
        self.changed(cx);
        let game_id = self.game_id.clone();
        let total = mods.len() as u32;
        let (sender, receiver) = async_channel::unbounded();
        cx.spawn(async move |this, cx| {
            while let Ok((count, message)) = receiver.recv().await {
                let shown = this.update(cx, |this, cx| {
                    this.state.progress(count, total, message);
                    this.changed(cx);
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let published = task::attempt(move || market::published_mod_names(&game_id)).await;
            let text = match &published {
                Ok(names) => (t!("desktop.developer.upload.known", count = names.len()), LogLevel::Info),
                Err(error) => (t!("desktop.developer.upload.marketFailed", reason = error), LogLevel::Warn),
            };
            this.update(cx, |this, cx| {
                this.state.log(text.0, text.1);
                cx.notify();
            })
            .ok();
            let published = published.unwrap_or_default();
            let checked = task::attempt(move || {
                api::dev_check_uploads(mods, &published, |count, local| {
                    let message = t!("market.cloud.checkingMod", char = local.character_name, modName = local.mod_name);
                    let _ = sender.try_send((count as u32, message));
                })
            })
            .await;
            this.update(cx, |this, cx| {
                let checked = match checked {
                    Ok(checked) => checked,
                    Err(error) => {
                        this.state.stop(Some(error.to_string()));
                        return this.changed(cx);
                    }
                };
                let names = |mods: &[LocalMod]| {
                    let names = mods.iter().map(|local| format!("[{}] {}", local.character_name, local.mod_name));
                    names.collect::<Vec<_>>().join("、")
                };
                for (key, mods) in [
                    ("desktop.developer.upload.withoutPicture", &checked.without_image),
                    ("desktop.developer.upload.published", &checked.published),
                ] {
                    if !mods.is_empty() {
                        this.state.log(t!(key, count = mods.len(), names = names(mods)), LogLevel::Warn);
                    }
                }
                if checked.ready.is_empty() {
                    this.state.log(t!("desktop.developer.upload.nothing"), LogLevel::Warn);
                    this.state.stop(None);
                    return this.changed(cx);
                }
                this.state.log(t!("desktop.developer.upload.starting", count = checked.ready.len()), LogLevel::Info);
                let mut request = this.request(BatchMode::Upload);
                request.mod_names = checked.ready.into_iter().map(|local| local.mod_name).collect();
                this.start(request, true, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The Mods to upload, below their characters.
    pub(super) fn upload_page(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        if let Some(error) = &self.load_error {
            let this = cx.weak_entity();
            return InlineError::new(error.clone())
                .busy(self.loading)
                .on_retry(move |_, cx| {
                    this.update(cx, |this, cx| this.load(cx)).ok();
                })
                .into_any_element();
        }
        if self.shown.is_empty() {
            let text = t!(if self.loading { "common.status.loading" } else { "desktop.developer.upload.noMods" });
            return EmptyState::new(Lucide::Package, text).into_any_element();
        }
        let locked = self.state.running;
        let all = Checkbox::new("all", self.choice.is_all())
            .mixed(!self.choice.is_all() && self.chosen().next().is_some())
            .label(t!("common.actions.selectAll"))
            .disabled(locked)
            .on_change(cx.listener(|this, value: &bool, _, cx| {
                let shown: Vec<LocalMod> = this.shown.iter().map(|index| this.mods[*index].clone()).collect();
                if *value {
                    this.choice.choose_all();
                } else {
                    this.choice.toggle_group(shown.iter());
                }
                cx.notify();
            }));
        let count = format!("{}/{}", self.chosen().count(), self.shown.len());
        let end = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(count))
            .child(all);
        let row = cx.processor(move |this: &mut Self, item: usize, _, cx| {
            let tokens = cx.tokens().clone();
            let local = this.shown.get(item).and_then(|index| this.mods.get(*index));
            let Some(local) = local else { return div().into_any_element() };
            div()
                .size_full()
                .pl(px(30.))
                .pr(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div().flex_1().min_w_0().child(
                        Checkbox::new(("mod", item), this.choice.contains(local))
                            .label(local.mod_name.clone())
                            .disabled(locked)
                            .on_change(cx.listener(move |this, _: &bool, _, cx| {
                                if let Some(local) = this.shown.get(item).and_then(|index| this.mods.get(*index)) {
                                    this.choice.toggle(local);
                                    cx.notify();
                                }
                            })),
                    ),
                )
                .children(local.mod_id.map(|id| {
                    div().flex_none().text_size(text::SMALL).text_color(tokens.fg3).child(format!("#{id}"))
                }))
                .into_any_element()
        });
        let section = cx.processor(move |this: &mut Self, section: usize, _, cx| {
            let tokens = cx.tokens().clone();
            let first: usize = this.sections[..section].iter().sum();
            let range = first..first + this.sections[section];
            let of_section: Vec<&LocalMod> = this.shown[range.clone()].iter().map(|index| &this.mods[*index]).collect();
            let chosen = of_section.iter().filter(|local| this.choice.contains(local)).count();
            let name = of_section.first().map(|local| local.character_name.clone()).unwrap_or_default();
            div().size_full().px(px(4.)).flex().items_center().text_color(tokens.fg).font_weight(FontWeight::SEMIBOLD).child(
                Checkbox::new(("character", section), chosen == of_section.len())
                    .mixed(chosen > 0 && chosen < of_section.len())
                    .label(name)
                    .disabled(locked)
                    .on_change(cx.listener(move |this, _: &bool, _, cx| {
                        let group: Vec<LocalMod> = this.shown[range.clone()].iter().map(|index| this.mods[*index].clone()).collect();
                        this.choice.toggle_group(group.iter());
                        cx.notify();
                    })),
            )
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(heading(t!("market.cloud.localMods"), Some(end.into_any_element()), tokens))
            .child(
                div().flex_1().min_h_0().child(
                    VirtualList::new("mods", &self.mods_list, self.shown.len(), row)
                        .item_height(px(30.))
                        .gap(px(0.))
                        .padding(px(0.))
                        .sections(self.sections.clone(), px(32.), section),
                ),
            )
            .into_any_element()
    }
}
