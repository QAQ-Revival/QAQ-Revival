//! How things look in a list: a picture with its name below it, or a line for a sound.

use qaqr_core::games::arknights::view::{items::Item, parts::Kind, stories::StoryGroup};
use qaqr_ui::{label::tooltip, prelude::*};

use crate::thumb::{Subject, Thumb, part_icon};

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The text below a picture: a name, or a name with what there is below it.
pub(super) const CAPTION: Pixels = px(28.);
pub(super) const LONG_CAPTION: Pixels = px(46.);

/// A story, a name card, a theme: its picture, its name, and what there is for it.
#[derive(IntoElement)]
pub(super) struct Tile {
    id: ElementId,
    title: SharedString,
    note: SharedString,
    hint: SharedString,
    subject: Option<Subject>,
    empty: Lucide,
    caption: Pixels,
    /// Mods in use, and all of them.
    counts: (usize, usize),
    current: bool,
    on_click: Option<Click>,
}

impl Tile {
    pub fn story(story: &StoryGroup) -> Self {
        let counts =
            [(story.pictures, "arknights.stories.cgCount"), (story.portraits, "arknights.stories.portraitCount")];
        let note: Vec<_> =
            counts.into_iter().filter(|(count, _)| *count > 0).map(|(count, text)| t!(text, count = count)).collect();
        Self {
            id: SharedString::from(story.id.clone()).into(),
            title: story.title.clone().into(),
            note: note.join(" · ").into(),
            hint: story.title.clone().into(),
            subject: Subject::of_cover(&story.cover, Some(&story.id)),
            empty: Lucide::Image,
            caption: LONG_CAPTION,
            counts: (story.enabled, story.mods.len()),
            current: false,
            on_click: None,
        }
    }

    pub fn item(item: &Item) -> Self {
        let kind = Kind::Item(item.section);
        let hint = if item.members.len() > 1 { item.members.join("、") } else { item.title.clone() };
        Self {
            id: SharedString::from(item.id.clone()).into(),
            title: item.title.clone().into(),
            note: SharedString::default(),
            hint: format!("{hint}\n{}", item.key).into(),
            subject: Subject::of_item(item),
            empty: part_icon(kind),
            caption: CAPTION,
            counts: (item.enabled, item.mods.len()),
            current: false,
            on_click: None,
        }
    }

    pub fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

/// How many Mods are in use and how many there are. Nothing is said about a thing without any.
pub(super) fn mod_counts((on, all): (usize, usize), tokens: &Tokens) -> Option<impl IntoElement + use<>> {
    (all > 0).then(|| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .text_size(text::SMALL)
            .text_color(tokens.fg3)
            .when(on > 0, |line| {
                line.text_color(tokens.accent_text).child(div().size(px(6.)).rounded_full().bg(tokens.accent))
            })
            .child(format!("{on}/{all}"))
    })
}

impl RenderOnce for Tile {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let group = SharedString::from(format!("tile {:?}", self.id));
        div()
            .id(self.id)
            .group(group.clone())
            .size_full()
            .flex()
            .flex_col()
            .cursor_pointer()
            .tooltip(tooltip(self.hint))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .rounded(radius::CARD)
                    .shadow(tokens.shadow_card())
                    .child(Thumb::new(self.subject, self.empty).corner(radius::CARD).icon_size(px(26.)).focus(0.5, 0.3))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(radius::CARD)
                            .border_2()
                            .border_color(if self.current { tokens.accent } else { tokens.line })
                            .group_hover(group, |style| style.border_color(tokens.accent.opacity(0.7))),
                    ),
            )
            .child(
                div()
                    .h(self.caption)
                    .flex_none()
                    .pt(px(7.))
                    .px(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.fg)
                                    .child(self.title),
                            )
                            .children(mod_counts(self.counts, &tokens)),
                    )
                    .when(!self.note.is_empty(), |caption| {
                        caption.child(div().truncate().text_size(text::SMALL).text_color(tokens.fg3).child(self.note))
                    }),
            )
            .when_some(self.on_click, |tile, handler| tile.on_click(handler))
    }
}

/// A sound: its name, with what there is for it at the end.
#[derive(IntoElement)]
pub(super) struct Line {
    tile: Tile,
}

impl Line {
    pub fn new(tile: Tile) -> Self {
        Self { tile }
    }
}

impl RenderOnce for Line {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let tile = self.tile;
        div()
            .id(tile.id)
            .size_full()
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(radius::CONTROL)
            .cursor_pointer()
            .bg(if tile.current { tokens.accent_soft } else { tokens.control })
            .hover(|style| style.bg(tokens.control_hover))
            .tooltip(tooltip(tile.hint))
            .child(icon(tile.empty, px(16.), tokens.fg3))
            .child(div().flex_1().min_w_0().truncate().child(tile.title))
            .children(mod_counts(tile.counts, &tokens))
            .when_some(tile.on_click, |line, handler| line.on_click(handler))
    }
}
