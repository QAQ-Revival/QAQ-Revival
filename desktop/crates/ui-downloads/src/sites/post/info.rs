//! The right column of a post: who made it and when, the downloads, then the text.

use qaqr_core::view::downloads::{compact_number, date_time, short_date};
use qaqr_ui::{label::Tone, prelude::*};

use super::{PostEvent, PostSheet, plain::RichTextView};
use crate::sites::art::{art, portrait};

/// What stands below the downloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Section {
    Text,
    Updates,
    Comments,
}

impl PostSheet {
    pub(super) fn render_info(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let content = div()
            .px(px(18.))
            .pt(px(14.))
            .pb(px(20.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(self.render_facts(cx))
            .children(self.render_notices(cx))
            .children(self.render_downloads(cx))
            .children(self.render_sections(cx))
            .child(match self.section {
                Section::Text => self.render_text(cx),
                Section::Updates | Section::Comments => self.render_notes(cx),
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_head(cx))
            .child(div().flex_1().min_h_0().child(ScrollArea::new("info").track(&self.scroll).child(content)))
    }

    /// The way to the neighbours, the original and out.
    fn render_head(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let post = self.post().clone();
        let (index, count) = (self.index, self.posts.len());
        let url = SharedString::from(post.url.clone());
        div()
            .h(px(52.))
            .flex_none()
            .pl(px(18.))
            .pr(px(10.))
            .flex()
            .items_center()
            .gap(px(2.))
            .border_b_1()
            .border_color(tokens.line)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(text::SMALL)
                    .text_color(tokens.fg3)
                    .child(if self.source.is_archive() && !post.service.is_empty() {
                        format!("{} · {}", crate::sites::source_label(self.source), post.service)
                    } else {
                        crate::sites::source_label(self.source)
                    }),
            )
            .when(count > 1, |head| {
                head.child(
                    IconButton::new("previous", Lucide::ChevronUp, t!("desktop.downloads.previousPost"))
                        .disabled(index == 0)
                        .on_click(cx.listener(move |this, _, _, cx| this.step_to(index.saturating_sub(1), cx))),
                )
                .child(
                    IconButton::new("next", Lucide::ChevronDown, t!("desktop.downloads.nextPost"))
                        .disabled(index + 1 >= count)
                        .on_click(cx.listener(move |this, _, _, cx| this.step_to(index + 1, cx))),
                )
            })
            .child(
                IconButton::new("open", Lucide::ExternalLink, t!("downloads.post.openOriginal"))
                    .disabled(url.is_empty())
                    .on_click(cx.listener(move |this, _, _, cx| this.link(url.clone(), cx))),
            )
            .child(
                IconButton::new("close", Lucide::X, t!("downloads.post.closeDetails"))
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
            )
    }

    fn render_facts(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let post = self.post().clone();
        let author = if post.creator.name.is_empty() {
            t!("downloads.post.unknownAuthor")
        } else {
            post.creator.name.clone()
        };
        let dates = dates_text(post.published, post.edited, short_date);
        let exact = dates_text(post.published, post.edited, date_time);
        let archive = self.source.is_archive();
        let creator = post.creator.clone();
        let (heart, liked) = (self.heart.clone(), post.creator.clone());
        let read = post.change.is_some().then(|| post.clone());
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .text_size(px(18.))
                    .line_height(px(25.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(post.title.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(portrait(self.source, self.game_id(), &post.creator.avatar, px(36.), cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("author")
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(author)
                                    .when(archive, |name| {
                                        name.cursor_pointer()
                                            .hover(|style| style.text_color(tokens.accent_text))
                                            .tooltip(qaqr_ui::label::tooltip(t!("downloads.archive.viewAuthorContent")))
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                cx.emit(PostEvent::Author(creator.clone()));
                                            }))
                                    }),
                            )
                            .child(
                                div()
                                    .id("dates")
                                    .truncate()
                                    .text_size(text::SMALL)
                                    .text_color(tokens.fg3)
                                    .child(dates)
                                    .tooltip(qaqr_ui::label::tooltip(exact)),
                            ),
                    )
                    .when_some(read, |line, post| {
                        line.child(
                            IconButton::new("read", Lucide::Check, t!("downloads.archive.markRead"))
                                .filled()
                                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PostEvent::Read(post.clone())))),
                        )
                    })
                    .when_some(heart, |line, (heart, hint)| {
                        line.child(
                            IconButton::new("heart", Lucide::Heart, hint)
                                .filled()
                                .active(heart.on)
                                .loading(heart.busy)
                                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PostEvent::Favorite(liked.clone())))),
                        )
                    }),
            )
            .when_some(post.banana.as_ref(), |facts, banana| {
                let number = |icon: Lucide, count: u64| Badge::new(compact_number(count)).icon(icon);
                facts.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .when(!banana.category_name.is_empty(), |line| {
                            line.child(Badge::new(banana.category_name.clone()))
                        })
                        .when(!banana.version.is_empty(), |line| line.child(Badge::new(banana.version.clone())))
                        .when(banana.likes > 0, |line| line.child(number(Lucide::ThumbsUp, banana.likes)))
                        .when(banana.views > 0, |line| line.child(number(Lucide::Eye, banana.views)))
                        .when(banana.adult, |line| {
                            line.child(Badge::new(t!("downloads.gamebanana.adultBadge")).tone(Tone::Warning))
                        }),
                )
            })
    }

    fn render_notices(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let post = self.post();
        let mut notices = Vec::new();
        if let Some(failure) = &self.failure
            && let Some(url) = failure.verify.clone()
        {
            let button = Button::new("verify", t!("downloads.site.loginOrVerify"))
                .small()
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PostEvent::Verify(url.clone()))));
            notices.push(Notice::new(Tone::Warning, failure.message.clone()).action(button).into_any_element());
        } else if let Some(failure) = &self.failure {
            let view = cx.weak_entity();
            let notice = InlineError::new(failure.message.clone()).on_retry(move |_, cx| {
                let _ = view.update(cx, |this, cx| this.load(cx));
            });
            notices.push(notice.into_any_element());
        }
        if post.preview_only {
            notices.push(Notice::new(Tone::Info, t!("downloads.post.previewOnlyHint")).into_any_element());
        }
        notices
    }

    /// Text, update notes and comments, for posts that have them.
    fn render_sections(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.notes.as_ref()?;
        let banana = self.post().banana.clone().unwrap_or_default();
        let count = |count: u64| SharedString::from(if count > 0 { compact_number(count) } else { String::new() });
        let sections = Segmented::new("section", self.section)
                .option(Section::Text, t!("desktop.downloads.description"))
                .option(Section::Updates, t!("downloads.gamebanana.updates"))
                .count(count(banana.updates_count))
                .option(Section::Comments, t!("downloads.gamebanana.comments"))
                .count(count(banana.post_count))
                .small()
                .on_change(cx.listener(|this, section: &Section, _, cx| {
                    this.section = *section;
                    this.read_notes(cx);
                    cx.notify();
                }));
        Some(div().flex().child(sections).into_any_element())
    }

    fn render_text(&self, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let Some(detail) = &self.detail else {
            if self.failure.is_some() {
                return div().into_any_element();
            }
            // Lines where the text will be.
            return div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .children([1., 0.92, 0.97, 0.6].map(|share| div().h(px(12.)).w(relative(share)).child(Skeleton::new())))
                .into_any_element();
        };
        let (source, game) = (self.source, self.game_id().to_owned());
        let view = cx.weak_entity();
        let body = if detail.text.is_empty() {
            div().text_color(tokens.fg3).child(t!("downloads.post.emptyBody")).into_any_element()
        } else {
            RichTextView::new("text", detail.text.clone())
                .picture(move |url: &str| art(source, &game, url))
                .on_link(move |url: &str, _, cx| {
                    let url = SharedString::from(url.to_owned());
                    let _ = view.update(cx, |this, cx| this.link(url, cx));
                })
                .into_any_element()
        };
        let post = &detail.post;
        let mut links: Vec<(SharedString, SharedString)> = Vec::new();
        links.extend(post.private_links.iter().map(|link| match &link.token {
            Some(token) => (link.host.clone().into(), token.clone().into()),
            None => (
                format!("{} · {}", link.host, t!("downloads.post.openOriginal")).into(),
                post.url.clone().into(),
            ),
        }));
        links.extend(detail.links.iter().map(|link| {
            let label = if link.label.is_empty() { &link.url } else { &link.label };
            (label.clone().into(), link.url.clone().into())
        }));
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(body)
            .when(!links.is_empty(), |content| {
                content.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .pb(px(4.))
                                .text_size(text::SMALL)
                                .text_color(tokens.fg3)
                                .child(t!("downloads.post.bodyLinks")),
                        )
                        .children(links.into_iter().enumerate().map(|(index, (label, target))| {
                            self.render_link(("link", index).into(), label, target, cx)
                        })),
                )
            })
            .into_any_element()
    }

    /// A line that opens an address.
    pub(super) fn render_link(
        &self,
        id: ElementId,
        label: SharedString,
        target: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        // A token says nothing to the user.
        let hint = if target.starts_with("http") { target.clone() } else { label.clone() };
        div()
            .id(id)
            .h(px(28.))
            .px(px(8.))
            .mx(px(-8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_color(tokens.accent_text)
            .hover(|style| style.bg(tokens.hover))
            .child(icon(Lucide::Link, px(14.), tokens.fg3))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .tooltip(qaqr_ui::label::tooltip(hint))
            .on_click(cx.listener(move |this, _, _, cx| this.link(target.clone(), cx)))
    }
}

/// When the post appeared and was changed last. Unknown times are left out.
fn dates_text(published: i64, edited: i64, format: impl Fn(i64) -> Option<String>) -> String {
    let published = format(published).map(|date| t!("downloads.archive.publishedDate", date = date));
    let edited = format(edited).map(|date| t!("downloads.archive.editedDate", date = date));
    published.into_iter().chain(edited).collect::<Vec<_>>().join(" · ")
}
