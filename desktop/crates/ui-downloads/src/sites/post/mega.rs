//! The MEGA shares of a post: which to fetch, and the keys and passwords some of them need.

use qaqr_core::api::{
    downloads::MegaPick,
    sites::{MegaKind, MegaShare, Post},
};
use qaqr_ui::prelude::*;

use super::{
    PostSheet,
    files::{progress_of, status_text, task_button},
};
use crate::sites::transfers::{Transfer, mega_key};

#[derive(Default)]
pub(super) struct MegaForm {
    picks: Vec<Pick>,
}

struct Pick {
    share: MegaShare,
    chosen: bool,
    key: SharedString,
    password: SharedString,
}

impl MegaForm {
    pub fn new(post: &Post) -> Self {
        let pick = |share: &MegaShare| Pick {
            share: share.clone(),
            chosen: true,
            key: SharedString::default(),
            password: SharedString::default(),
        };
        Self { picks: post.mega_links.iter().map(pick).collect() }
    }

    fn chosen(&self) -> impl Iterator<Item = &Pick> {
        self.picks.iter().filter(|pick| pick.chosen)
    }
}

impl PostSheet {
    /// `only` when the post has nothing else to download.
    pub(super) fn render_mega(&mut self, only: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let count = self.mega.picks.len();
        if count == 0 {
            return None;
        }
        let tokens = cx.tokens().clone();
        let rows: Vec<AnyElement> = (0..count).map(|index| self.render_share(index, cx)).collect();
        let (progress, status, trouble, control) = {
            let transfers = self.shared.transfers.read(cx);
            match transfers.state(&mega_key(self.post())) {
                Transfer::Idle => (None, None, None, None),
                Transfer::Starting => (None, None, None, Some(None)),
                Transfer::Failed(failure) => (None, None, Some(failure.message.to_string()), None),
                Transfer::Listed(task) => {
                    let trouble = Some(task.error_text()).filter(|text| !text.is_empty());
                    (progress_of(task), Some(status_text(task)), trouble, Some(task_button(task, self.character())))
                }
            }
        };
        let chosen = self.mega.chosen().count();
        let control = match control {
            Some(Some(button)) => button,
            starting => {
                let label = if count > 1 {
                    t!("downloads.archive.downloadSelected", selectedCount = chosen)
                } else {
                    t!("common.actions.download")
                };
                let button = Button::new("mega", label)
                    .icon(Lucide::Download)
                    .small()
                    .loading(starting.is_some())
                    .disabled(chosen == 0)
                    .tooltip(t!("downloads.archive.saveLocationHint"))
                    .on_click(cx.listener(|this, _, _, cx| this.fetch_mega(cx)));
                if only { button.primary() } else { button }.into_any_element()
            }
        };
        Some(
            div()
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .rounded(radius::CARD)
                .bg(tokens.control)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(div().font_weight(FontWeight::MEDIUM).child("MEGA"))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(text::SMALL)
                                .text_color(tokens.fg3)
                                .children(status),
                        )
                        .child(control),
                )
                .children(rows)
                .when_some(progress, |form, progress| form.child(ProgressBar::new(progress).id("mega").thin()))
                .when_some(trouble, |form, text| {
                    form.child(div().text_size(text::SMALL).text_color(tokens.danger).child(text))
                })
                .into_any_element(),
        )
    }

    fn render_share(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let pick = &self.mega.picks[index];
        let kind = match pick.share.kind {
            _ if pick.share.needs_password => t!("downloads.archive.passwordProtected"),
            MegaKind::Folder => t!("downloads.archive.folderLink"),
            MegaKind::Encrypted => t!("downloads.archive.encryptedShare"),
            MegaKind::File | MegaKind::Protected => t!("downloads.archive.fileLink"),
        };
        let label = format!("{kind} {}", index + 1);
        let head = if self.mega.picks.len() > 1 {
            Checkbox::new(("share", index), pick.chosen)
                .label(label)
                .on_change(cx.listener(move |this, chosen: &bool, _, cx| {
                    this.mega.picks[index].chosen = *chosen;
                    cx.notify();
                }))
                .into_any_element()
        } else {
            div().text_size(text::SMALL).text_color(tokens.fg2).child(kind).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(head)
            .when(pick.share.needs_password, |share| {
                share.child(
                    TextField::new(("password", index), pick.password.clone())
                        .password()
                        .small()
                        .max_length(1024)
                        .disabled(!pick.chosen)
                        .placeholder(t!("downloads.archive.passwordPlaceholder"))
                        .on_change(cx.listener(move |this, text: &SharedString, _, _| {
                            this.mega.picks[index].password = text.clone();
                        }))
                        .on_submit(cx.listener(|this, _: &SharedString, _, cx| this.fetch_mega(cx))),
                )
            })
            .when(pick.share.needs_key, |share| {
                share.child(
                    TextField::new(("key", index), pick.key.clone())
                        .password()
                        .small()
                        .max_length(43)
                        .disabled(!pick.chosen)
                        .placeholder(t!("downloads.archive.keyPlaceholder"))
                        .on_change(cx.listener(move |this, text: &SharedString, _, _| {
                            this.mega.picks[index].key = text.clone();
                        }))
                        .on_submit(cx.listener(|this, _: &SharedString, _, cx| this.fetch_mega(cx))),
                )
            })
            .into_any_element()
    }

    fn fetch_mega(&mut self, cx: &mut Context<Self>) {
        let links: Vec<MegaPick> = self
            .mega
            .chosen()
            .map(|pick| MegaPick {
                token: pick.share.token.clone(),
                url: String::new(),
                key: pick.key.trim().to_owned(),
                password: pick.password.to_string(),
            })
            .collect();
        if links.is_empty() {
            return;
        }
        let post = self.post().clone();
        self.shared.transfers.update(cx, |transfers, cx| transfers.fetch_mega(&post, links, cx));
    }
}
