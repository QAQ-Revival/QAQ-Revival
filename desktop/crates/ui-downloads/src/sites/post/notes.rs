//! Update notes and comments of a GameBanana Mod, read when their tab is opened.

use std::{collections::HashMap, sync::Arc};

use qaqr_core::{
    api::sites::{Comment, NotePage, RichText, UpdateNote, mod_site_comments, mod_site_updates},
    error::Result,
    task,
    view::downloads::short_date,
};
use qaqr_ui::{label::Tone, prelude::*};

use super::{PostSheet, info::Section};
use crate::sites::failure::Failure;

/// A note with its text apart, which the view of texts shares.
struct Written<T> {
    note: T,
    body: Arc<RichText>,
}

trait Note {
    fn take_body(&mut self) -> RichText;
}

impl Note for UpdateNote {
    fn take_body(&mut self) -> RichText {
        std::mem::take(&mut self.body)
    }
}

impl Note for Comment {
    fn take_body(&mut self) -> RichText {
        std::mem::take(&mut self.body)
    }
}

/// A list that grows by a page with every click.
struct Paged<T> {
    items: Vec<Arc<Written<T>>>,
    page: u32,
    more: bool,
    loading: bool,
    failure: Option<Failure>,
}

impl<T> Default for Paged<T> {
    fn default() -> Self {
        Self { items: Vec::new(), page: 0, more: true, loading: false, failure: None }
    }
}

impl<T: Note> Paged<T> {
    fn receive(&mut self, answer: Result<NotePage<T>>) {
        self.loading = false;
        match answer {
            Ok(page) => {
                self.items.extend(page.items.into_iter().map(|mut note| {
                    let body = Arc::new(note.take_body());
                    Arc::new(Written { note, body })
                }));
                (self.page, self.more) = (page.page, page.has_more);
            }
            Err(error) => self.failure = Some(error.into()),
        }
    }

    /// The page to read next, unless one is being read.
    fn begin(&mut self) -> Option<u32> {
        if self.loading {
            return None;
        }
        self.loading = true;
        self.failure = None;
        Some(self.page + 1)
    }
}

pub(super) struct Notes {
    mod_id: String,
    updates: Paged<UpdateNote>,
    comments: Paged<Comment>,
    /// Replies by the comment they answer, while they are unfolded.
    replies: HashMap<String, Paged<Comment>>,
}

impl Notes {
    pub fn new(mod_id: String) -> Self {
        Self { mod_id, updates: Paged::default(), comments: Paged::default(), replies: HashMap::new() }
    }

    fn read_updates(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.updates.begin() else { return };
        let id = self.mod_id.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = task::attempt(move || mod_site_updates(&id, page)).await;
            let _ = this.update(cx, |this, cx| {
                this.updates.receive(answer);
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads comments, or the replies to one.
    fn read_comments(&mut self, parent: Option<String>, cx: &mut Context<Self>) {
        let list = match &parent {
            Some(parent) => self.replies.entry(parent.clone()).or_default(),
            None => &mut self.comments,
        };
        let Some(page) = list.begin() else { return };
        let id = self.mod_id.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let asked = parent.clone();
            let answer = task::attempt(move || mod_site_comments(&id, asked.as_deref(), page)).await;
            let _ = this.update(cx, |this, cx| {
                let list = match &parent {
                    Some(parent) => this.replies.get_mut(parent),
                    None => Some(&mut this.comments),
                };
                if let Some(list) = list {
                    list.receive(answer);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_replies(&mut self, comment: &str, cx: &mut Context<Self>) {
        if self.replies.remove(comment).is_none() {
            self.read_comments(Some(comment.to_owned()), cx);
        }
        cx.notify();
    }
}

impl PostSheet {
    /// Reads the first page of the open tab.
    pub(super) fn read_notes(&mut self, cx: &mut Context<Self>) {
        let Some(notes) = self.notes.clone() else { return };
        let section = self.section;
        notes.update(cx, |notes, cx| match section {
            Section::Updates if notes.updates.page == 0 => notes.read_updates(cx),
            Section::Comments if notes.comments.page == 0 => notes.read_comments(None, cx),
            _ => {}
        });
    }

    pub(super) fn render_notes(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(entity) = self.notes.clone() else { return div().into_any_element() };
        let section = self.section;
        let list = div().flex().flex_col().gap(px(18.));
        if section == Section::Updates {
            let (items, state) = {
                let notes = entity.read(cx);
                (notes.updates.items.clone(), tail_state(&notes.updates))
            };
            let empty = items.is_empty() && matches!(state, Tail::End);
            let more = entity.clone();
            list.when(empty, |list| list.child(quiet(t!("downloads.gamebanana.noUpdates"), cx)))
                .children(items.iter().map(|note| self.render_update(note, cx)))
                .child(tail(state, move |cx| more.update(cx, |notes, cx| notes.read_updates(cx))))
                .into_any_element()
        } else {
            let (items, state) = {
                let notes = entity.read(cx);
                (notes.comments.items.clone(), tail_state(&notes.comments))
            };
            let empty = items.is_empty() && matches!(state, Tail::End);
            let more = entity.clone();
            list.when(empty, |list| list.child(quiet(t!("downloads.gamebanana.noComments"), cx)))
                .children(items.iter().map(|comment| self.render_comment(&entity, comment, cx)))
                .child(tail(state, move |cx| more.update(cx, |notes, cx| notes.read_comments(None, cx))))
                .into_any_element()
        }
    }

    fn render_update(&self, written: &Written<UpdateNote>, cx: &mut Context<Self>) -> AnyElement {
        let note = &written.note;
        let tokens = cx.tokens().clone();
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(note_head(&note.title, note.published, &tokens).when(!note.version.is_empty() && note.version != note.title, |head| {
                head.child(Badge::new(note.version.clone()))
            }))
            .children(note.changes.iter().map(|change| {
                div()
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .when(!change.category.is_empty(), |line| line.child(Badge::new(change.category.clone())))
                    .child(div().flex_1().min_w_0().text_color(tokens.fg2).child(change.text.clone()))
            }))
            .children(self.render_body(&note.id, &written.body, cx))
            .into_any_element()
    }

    fn render_comment(&self, notes: &Entity<Notes>, written: &Written<Comment>, cx: &mut Context<Self>) -> AnyElement {
        let comment = &written.note;
        let tokens = cx.tokens().clone();
        let open = {
            let notes = notes.read(cx);
            notes.replies.get(&comment.id).map(|replies| (replies.items.clone(), tail_state(replies)))
        };
        let id = comment.id.clone();
        let toggle = notes.clone();
        let label = if open.is_some() {
            t!("downloads.gamebanana.hideReplies")
        } else {
            t!("downloads.gamebanana.showReplies", count = comment.replies)
        };
        div()
            .id(ElementId::Name(comment.id.clone().into()))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                note_head(&comment.author, comment.published, &tokens)
                    .when(comment.submitter, |head| {
                        head.child(Badge::new(t!("downloads.gamebanana.submitter")).tone(Tone::Accent))
                    })
                    .when(comment.pinned, |head| head.child(Badge::new(t!("downloads.gamebanana.pinned")))),
            )
            .children(self.render_body(&comment.id, &written.body, cx))
            .when(comment.replies > 0, |line| {
                let id = id.clone();
                line.child(
                    div().ml(px(-10.)).flex().child(
                        Button::new("replies", label)
                            .ghost()
                            .small()
                            .on_click(move |_, _, cx| toggle.update(cx, |notes, cx| notes.toggle_replies(&id, cx))),
                    ),
                )
            })
            .when_some(open, |line, (replies, state)| {
                let more = notes.clone();
                line.child(
                    div()
                        .pl(px(14.))
                        .border_l_2()
                        .border_color(tokens.line_strong)
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .children(replies.iter().map(|reply| self.render_comment(notes, reply, cx)))
                        .child(tail(state, move |cx| {
                            more.update(cx, |notes, cx| notes.read_comments(Some(id.clone()), cx));
                        })),
                )
            })
            .into_any_element()
    }

    fn render_body(&self, id: &str, body: &Arc<RichText>, cx: &mut Context<Self>) -> Option<AnyElement> {
        if body.is_empty() {
            return None;
        }
        let view = cx.weak_entity();
        let body = RichTextView::new(ElementId::Name(format!("{id}-text").into()), body.clone()).on_link(
            move |url: &str, _, cx| {
                let url = SharedString::from(url.to_owned());
                let _ = view.update(cx, |this, cx| this.link(url, cx));
            },
        );
        Some(body.into_any_element())
    }
}

fn note_head(name: &str, published: i64, tokens: &Tokens) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(name.to_owned()))
        .children(
            short_date(published)
                .map(|date| div().text_size(text::SMALL).text_color(tokens.fg3).child(date)),
        )
}

fn quiet(text: String, cx: &App) -> impl IntoElement + use<> {
    div().text_color(cx.tokens().fg3).child(text)
}

enum Tail {
    Loading,
    Failed(Failure),
    More,
    End,
}

fn tail_state<T>(list: &Paged<T>) -> Tail {
    match &list.failure {
        _ if list.loading => Tail::Loading,
        Some(failure) => Tail::Failed(failure.clone()),
        None if list.more && list.page > 0 => Tail::More,
        None => Tail::End,
    }
}

fn tail(state: Tail, read: impl Fn(&mut App) + 'static) -> AnyElement {
    match state {
        Tail::Loading => div().py(px(8.)).flex().justify_center().child(Spinner::new()).into_any_element(),
        Tail::Failed(failure) => {
            InlineError::new(failure.message).on_retry(move |_, cx| read(cx)).into_any_element()
        }
        Tail::More => div()
            .flex()
            .child(
                Button::new("more", t!("downloads.gamebanana.loadMore")).small().on_click(move |_, _, cx| read(cx)),
            )
            .into_any_element(),
        Tail::End => div().into_any_element(),
    }
}
