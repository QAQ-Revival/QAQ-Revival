//! Things with a picture: cards in a grid, rows in a list.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, BoxShadow, ClickEvent, ElementId, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window,
    base::TestSupportExt, black, div,
    prelude::FluentBuilder, px, relative, white,
};

use crate::{
    focus::part,
    icon::{Lucide, icon},
    label::tooltip,
    motion::{self, animate},
    picture::Picture,
    theme::{ThemeExt, Tokens, radius, text},
};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type ChooseHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// Whether the pointer is over a card, and that as a gliding value.
fn hovering(id: &ElementId, window: &mut Window, cx: &mut App) -> (Entity<bool>, f32) {
    let hovered = window.use_keyed_state(part(id, "hovered"), cx, |_, _| false);
    let on = *hovered.read(cx) && !cx.has_active_drag();
    let shown = animate(part(id, "lift"), if on { 1. } else { 0. }, motion::QUICK, window, cx);
    (hovered, shown)
}

/// The round mark that chooses a card while several are being chosen.
fn choice(id: ElementId, chosen: bool, on_image: bool, on_choose: Option<ChooseHandler>, tokens: &Tokens) -> impl IntoElement {
    div()
        .id(id)
        .size(px(22.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .map(|mark| match (chosen, on_image) {
            (true, _) => mark.bg(tokens.accent).child(icon(Lucide::Check, px(14.), tokens.accent_fg)),
            (false, true) => mark.bg(black().opacity(0.36)).border_1().border_color(white().opacity(0.8)),
            (false, false) => mark.border_1().border_color(tokens.fg3),
        })
        .when_some(on_choose, |mark, handler| {
            mark.on_click(move |_, window, cx| {
                cx.stop_propagation();
                handler(&!chosen, window, cx)
            })
        })
}

/// A picture that fills the card, with the name on its lower edge. It fills the element it is
/// put into; give that a size.
///
/// ```ignore
/// CoverCard::new(("mod", index), name)
///     .picture(Picture::file(path).focus(0.5, 0.15))
///     .badge(Badge::new("EFMR").on_image())
///     .selected(selected)
///     .trailing(Switch::new(("on", index), on).on_change(..))
///     .action(IconButton::new("pin", Lucide::Pin, "置顶").small().on_image())
///     .on_click(cx.listener(..))
/// ```
#[derive(IntoElement)]
pub struct CoverCard {
    id: ElementId,
    name: SharedString,
    note: Option<SharedString>,
    lines: usize,
    picture: Option<Picture>,
    empty: Lucide,
    badges: Vec<AnyElement>,
    trailing: Option<AnyElement>,
    actions: Vec<AnyElement>,
    selected: bool,
    in_use: bool,
    disabled: bool,
    choosing: Option<bool>,
    on_choose: Option<ChooseHandler>,
    on_click: Option<ClickHandler>,
}

impl CoverCard {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            note: None,
            lines: 1,
            picture: None,
            empty: Lucide::Image,
            badges: Vec::new(),
            trailing: None,
            actions: Vec::new(),
            selected: false,
            in_use: false,
            disabled: false,
            choosing: None,
            on_choose: None,
            on_click: None,
        }
    }

    pub fn picture(mut self, picture: Picture) -> Self {
        self.picture = Some(picture);
        self
    }
    /// What is drawn when there is no picture.
    pub fn empty(mut self, icon: Lucide) -> Self {
        self.empty = icon;
        self
    }
    /// How many lines a long name may take.
    pub fn lines(mut self, lines: usize) -> Self {
        self.lines = lines;
        self
    }
    /// A small line below the name.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }
    /// Adds a mark to the upper left corner; use `Badge::on_image`.
    pub fn badge(mut self, badge: impl IntoElement) -> Self {
        self.badges.push(badge.into_any_element());
        self
    }
    /// A control beside the name, such as a switch.
    pub fn trailing(mut self, control: impl IntoElement) -> Self {
        self.trailing = Some(control.into_any_element());
        self
    }
    /// Adds a button that appears while the pointer is over the card. Use small ones with
    /// `on_image`.
    pub fn action(mut self, button: impl IntoElement) -> Self {
        self.actions.push(button.into_any_element());
        self
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// Marks what is in use, for cards without a switch.
    pub fn in_use(mut self, in_use: bool) -> Self {
        self.in_use = in_use;
        self
    }
    /// Looks turned off. It can still be clicked.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// `Some` while several cards are being chosen; tells whether this one is.
    pub fn choosing(mut self, chosen: Option<bool>) -> Self {
        self.choosing = chosen;
        self
    }
    pub fn on_choose(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_choose = Some(Rc::new(handler));
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for CoverCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let (hovered, lift) = hovering(&self.id, window, cx);
        let chosen = self.choosing == Some(true);
        // Without a picture the card is a plain surface: nothing to darken, text in its usual colours.
        let bare = self.picture.is_none();
        let ink = if bare { tokens.fg } else { white() };
        let ring = match (self.selected || chosen, bare) {
            (true, _) => tokens.accent,
            (false, true) => tokens.line_strong,
            (false, false) => white().opacity(0.07 + 0.1 * lift),
        };
        let mut shadow = tokens.shadow_card();
        if lift > 0. {
            shadow.push(BoxShadow::new(px(0.), px(12.), black().opacity(0.22 * lift)).blur_radius(px(28.)));
        }
        let scrim = px(if self.note.is_some() || self.lines > 1 { 128. } else { 104. });
        let name_hint = part(&self.id, "name");
        let has_actions = !self.actions.is_empty();
        let cover = match self.picture {
            Some(picture) => div()
                .size_full()
                .when(self.disabled, |cover| cover.opacity(0.42))
                .child(picture.rounded(radius::CARD)),
            None => div()
                .size_full()
                .rounded(radius::CARD)
                .bg(tokens.placeholder())
                .flex()
                .items_center()
                .justify_center()
                .pb(px(24.))
                .child(icon(self.empty, px(28.), tokens.fg3.opacity(0.7))),
        };
        let marks = div()
            .absolute()
            .top(px(10.))
            .left(px(10.))
            .right(px(10.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .when_some(self.choosing, |marks, chosen| {
                marks.child(choice(part(&self.id, "choice"), chosen, !bare, self.on_choose, &tokens))
            })
            .children(self.badges);
        let label = div()
            .flex_1()
            .min_w_0()
            .text_color(ink)
            .child(
                div()
                    .id(name_hint)
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::MEDIUM)
                    .map(|name| match self.lines {
                        0 | 1 => name.truncate(),
                        // Without an ellipsis the last line runs on and is cut anywhere.
                        lines => name.line_clamp(lines).text_ellipsis(),
                    })
                    .tooltip(tooltip(self.name.clone()))
                    .child(self.name.clone()),
            )
            .when_some(self.note, |label, note| {
                label.child(
                    div()
                        .truncate()
                        .text_size(text::TINY)
                        .line_height(px(16.))
                        .text_color(if bare { tokens.fg3 } else { white().opacity(0.72) })
                        .child(note),
                )
            });
        // The outer element keeps its place, so a card that rises does not leave the pointer.
        div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Button)
            .aria_label(self.name.clone())
            .aria_selected(self.selected)
            .size_full()
            .relative()
            .cursor_pointer()
            .on_hover(move |over, _, cx| {
                hovered.update(cx, |hovered, cx| {
                    *hovered = *over;
                    cx.notify();
                })
            })
            .when_some(self.on_click, |card, handler| {
                card.on_click(move |event, window, cx| handler(event, window, cx))
            })
            .child(
                div()
                    .absolute()
                    .top(px(-2.) * lift)
                    .left_0()
                    .size_full()
                    .rounded(radius::CARD)
                    .overflow_hidden()
                    .shadow(shadow)
                    .bg(tokens.surface2)
                    .child(cover)
                    .when(!bare, |card| {
                        card.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .h(scrim)
                                // A landscape card is not much higher than that.
                                .max_h(relative(0.62))
                                .rounded_b(radius::CARD)
                                .bg(tokens.image_scrim()),
                        )
                    })
                    .child(marks)
                    .when(self.in_use && self.choosing.is_none(), |card| {
                        card.child(
                            div()
                                .absolute()
                                .top(px(10.))
                                .right(px(10.))
                                .size(px(22.))
                                .opacity(if has_actions { 1. - lift } else { 1. })
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .bg(tokens.accent)
                                .child(icon(Lucide::Check, px(14.), tokens.accent_fg)),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .left(px(12.))
                            .right(px(12.))
                            .bottom(px(11.))
                            .flex()
                            .items_end()
                            .gap(px(8.))
                            .child(label)
                            .children(self.trailing),
                    )
                    .child(div().absolute().inset_0().rounded(radius::CARD).border_2().border_color(ring))
                    .when(lift > 0. && self.choosing.is_none() && has_actions, |card| {
                        card.child(
                            div()
                                .absolute()
                                .top(px(8.))
                                .right(px(8.))
                                .opacity(lift)
                                .flex()
                                .gap(px(4.))
                                .children(self.actions),
                        )
                    }),
            )
    }
}

/// A character: the portrait, the name and how many of their Mods are on.
#[derive(IntoElement)]
pub struct CharacterCard {
    card: CoverCard,
    counts: Option<(usize, usize)>,
}

impl CharacterCard {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self { card: CoverCard::new(id, name).empty(Lucide::UserRound), counts: None }
    }
    pub fn portrait(mut self, picture: Picture) -> Self {
        self.card = self.card.picture(picture);
        self
    }
    /// How many Mods are on and how many there are. Nothing is shown without any.
    pub fn counts(mut self, on: usize, all: usize) -> Self {
        self.counts = Some((on, all));
        self
    }
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.card = self.card.note(note);
        self
    }
    pub fn badge(mut self, badge: impl IntoElement) -> Self {
        self.card = self.card.badge(badge);
        self
    }
    pub fn action(mut self, button: impl IntoElement) -> Self {
        self.card = self.card.action(button);
        self
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.card = self.card.selected(selected);
        self
    }
    pub fn choosing(mut self, chosen: Option<bool>) -> Self {
        self.card = self.card.choosing(chosen);
        self
    }
    pub fn on_choose(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.card = self.card.on_choose(handler);
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.card = self.card.on_click(handler);
        self
    }
}

impl RenderOnce for CharacterCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (accent, fg2) = (cx.tokens().accent, cx.tokens().fg2);
        let ink = if self.card.picture.is_none() { fg2 } else { white().opacity(0.86) };
        self.card.when_some(self.counts.filter(|counts| counts.1 > 0), |card, (on, all)| {
            card.trailing(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(5.))
                    .text_size(text::SMALL)
                    .line_height(px(20.))
                    .text_color(ink)
                    .when(on > 0, |counts| counts.child(div().size(px(6.)).rounded_full().bg(accent)))
                    .child(SharedString::from(format!("{on}/{all}"))),
            )
        })
    }
}

/// A row of a list that shows the thing itself. It fills its cell.
#[derive(IntoElement)]
pub struct ThumbRow {
    id: ElementId,
    name: SharedString,
    note: Option<SharedString>,
    picture: Option<Picture>,
    icon: Option<Lucide>,
    thumb: Pixels,
    ratio: f32,
    badges: Vec<AnyElement>,
    trailing: Option<AnyElement>,
    actions: Vec<AnyElement>,
    selected: bool,
    disabled: bool,
    choosing: Option<bool>,
    on_choose: Option<ChooseHandler>,
    on_click: Option<ClickHandler>,
}

impl ThumbRow {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            note: None,
            picture: None,
            icon: None,
            thumb: px(38.),
            ratio: 1.,
            badges: Vec::new(),
            trailing: None,
            actions: Vec::new(),
            selected: false,
            disabled: false,
            choosing: None,
            on_choose: None,
            on_click: None,
        }
    }
    pub fn picture(mut self, picture: Picture) -> Self {
        self.picture = Some(picture);
        self
    }
    /// Shown instead of a picture.
    pub fn icon(mut self, icon: Lucide) -> Self {
        self.icon = Some(icon);
        self
    }
    /// The height of the picture, and its width as a multiple of that.
    pub fn thumb(mut self, height: Pixels, ratio: f32) -> Self {
        (self.thumb, self.ratio) = (height, ratio);
        self
    }
    /// A second line.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }
    /// Adds a mark after the name.
    pub fn badge(mut self, badge: impl IntoElement) -> Self {
        self.badges.push(badge.into_any_element());
        self
    }
    /// What stands at the end: a count, a switch.
    pub fn trailing(mut self, control: impl IntoElement) -> Self {
        self.trailing = Some(control.into_any_element());
        self
    }
    /// Adds a button that appears before the end while the pointer is over the row.
    pub fn action(mut self, button: impl IntoElement) -> Self {
        self.actions.push(button.into_any_element());
        self
    }
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// Looks turned off. It can still be clicked.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// `Some` while several rows are being chosen; tells whether this one is.
    pub fn choosing(mut self, chosen: Option<bool>) -> Self {
        self.choosing = chosen;
        self
    }
    pub fn on_choose(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_choose = Some(Rc::new(handler));
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ThumbRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let hovered = window.use_keyed_state(part(&self.id, "hovered"), cx, |_, _| false);
        let over = *hovered.read(cx) && !cx.has_active_drag();
        let marked = self.selected || self.choosing == Some(true);
        let corner = px((f32::from(self.thumb) * 0.26).clamp(5., 10.));
        let thumb = div()
            .h(self.thumb)
            .w(self.thumb * self.ratio)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .when(self.disabled, |thumb| thumb.opacity(0.45));
        let thumb = match (self.picture, self.icon) {
            (Some(picture), _) => Some(thumb.child(picture.rounded(corner))),
            (None, Some(name)) => {
                Some(thumb.rounded(corner).bg(tokens.control).child(icon(name, px(16.), tokens.fg2)))
            }
            (None, None) => None,
        };
        let name = div()
            .id(part(&self.id, "name"))
            .min_w_0()
            .truncate()
            .line_height(px(20.))
            .font_weight(if self.selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
            .text_color(match (self.selected, self.disabled) {
                (true, _) => tokens.accent_text,
                (false, true) => tokens.fg3,
                (false, false) => tokens.fg,
            })
            .tooltip(tooltip(self.name.clone()))
            .child(self.name.clone());
        div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Button)
            .aria_label(self.name.clone())
            .aria_selected(self.selected)
            .size_full()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(11.))
            .cursor_pointer()
            .on_hover(move |over, _, cx| {
                hovered.update(cx, |hovered, cx| {
                    *hovered = *over;
                    cx.notify();
                })
            })
            .map(|row| if marked { row.bg(tokens.accent_soft) } else { row.hover(|style| style.bg(tokens.hover)) })
            .when_some(self.on_click, |row, handler| {
                row.on_click(move |event, window, cx| handler(event, window, cx))
            })
            .when_some(self.choosing, |row, chosen| {
                row.child(choice(part(&self.id, "choice"), chosen, false, self.on_choose, &tokens))
            })
            .children(thumb)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().flex().items_center().gap(px(6.)).child(name).children(self.badges))
                    .when_some(self.note, |label, note| {
                        label.child(
                            div()
                                .truncate()
                                .text_size(text::SMALL)
                                .line_height(px(17.))
                                .text_color(tokens.fg3)
                                .child(note),
                        )
                    }),
            )
            .when(over && self.choosing.is_none() && !self.actions.is_empty(), |row| {
                row.child(div().flex().flex_none().gap(px(2.)).children(self.actions))
            })
            .when_some(self.trailing, |row, trailing| {
                row.child(div().flex_none().text_size(text::SMALL).text_color(tokens.fg3).child(trailing))
            })
    }
}
