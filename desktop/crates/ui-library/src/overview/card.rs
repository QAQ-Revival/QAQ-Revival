//! One character: its picture with the name and the number of Mods on it.

use std::{path::PathBuf, rc::Rc};

use qaqr_core::characters::images::ImageSource;
use qaqr_ui::{label::tooltip, prelude::*};

use super::{Overview, tools::LibraryTools};
use crate::characters::Cover;

type BuildMenu = Rc<dyn Fn(&mut Window, &mut App) -> Menu>;
type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type Drop = Rc<dyn Fn(&[PathBuf], &mut Window, &mut App)>;

/// How many are in use, with a dot in the accent when any is, and how many there are. For the
/// lower right corner of a picture.
pub fn numbers(on: usize, all: usize, tokens: &Tokens) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_none()
        .items_center()
        .text_size(text::SMALL)
        .text_color(white().opacity(0.66))
        .when(on > 0, |line| {
            line.child(div().size(px(6.)).mr(px(5.)).rounded_full().bg(tokens.accent))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(white()).child(on.to_string()))
                .child("/")
        })
        .child(all.to_string())
}

/// The portrait of a character or a thing like it, with its name. It fills its cell.
#[derive(IntoElement)]
pub struct PortraitCard {
    id: ElementId,
    name: SharedString,
    cover: Option<ImageSource>,
    symbol: Option<Lucide>,
    note: Option<SharedString>,
    corner: Option<AnyElement>,
    badge: Option<AnyElement>,
    marks: Vec<AnyElement>,
    spoken: Option<SharedString>,
    pinned: bool,
    faded: bool,
    current: bool,
    menu: Option<BuildMenu>,
    on_click: Option<Click>,
    on_drop: Option<Drop>,
}

impl PortraitCard {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            cover: None,
            symbol: None,
            note: None,
            corner: None,
            badge: None,
            marks: Vec::new(),
            spoken: None,
            pinned: false,
            faded: false,
            current: false,
            menu: None,
            on_click: None,
            on_drop: None,
        }
    }
    pub fn cover(mut self, cover: Option<&ImageSource>) -> Self {
        self.cover = cover.cloned();
        self
    }
    /// Stands for a folder without a picture, instead of its initials.
    pub fn symbol(mut self, symbol: Option<Lucide>) -> Self {
        self.symbol = symbol;
        self
    }
    /// A quiet line below the name.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }
    /// Always at the upper left. Several stand beside each other.
    pub fn mark(mut self, mark: impl IntoElement) -> Self {
        self.marks.push(mark.into_any_element());
        self
    }
    /// At the lower right, beside the name: [`numbers`].
    pub fn corner(mut self, corner: impl IntoElement) -> Self {
        self.corner = Some(corner.into_any_element());
        self
    }
    /// At the upper left while the pointer is over the card.
    pub fn badge(mut self, badge: impl IntoElement) -> Self {
        self.badge = Some(badge.into_any_element());
        self
    }
    /// What a screen reader says.
    pub fn spoken(mut self, text: impl Into<SharedString>) -> Self {
        self.spoken = Some(text.into());
        self
    }
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }
    /// There is nothing for it yet.
    pub fn faded(mut self, faded: bool) -> Self {
        self.faded = faded;
        self
    }
    /// The keyboard is here.
    pub fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }
    /// Opens on a right click and from the button that appears under the pointer.
    pub fn menu(mut self, build: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        self.menu = Some(Rc::new(build));
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
    /// Files were released on the card.
    pub fn on_drop(mut self, handler: impl Fn(&[PathBuf], &mut Window, &mut App) + 'static) -> Self {
        self.on_drop = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for PortraitCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let group = SharedString::from(format!("portrait {:?}", self.id));
        let name = self.name.clone();
        let edge = div()
            .absolute()
            .inset_0()
            .rounded(radius::CARD)
            .border_2()
            .border_color(if self.current { tokens.accent } else { white().opacity(0.06) })
            .when(!self.current, |edge| {
                edge.group_hover(group.clone(), |style| style.border_color(white().opacity(0.3)))
            });
        let label = div()
            .absolute()
            .left(px(12.))
            .right(px(12.))
            .bottom(px(10.))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_color(white())
            .when(self.pinned, |line| line.child(icon(Lucide::Pin, px(12.), white().opacity(0.7))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .id("name")
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.clone())
                            .tooltip(tooltip(name.clone())),
                    )
                    .children(self.note.map(|note| {
                        div().truncate().text_size(text::TINY).text_color(white().opacity(0.72)).child(note)
                    })),
            )
            .children(self.corner);
        div()
            .id(self.id)
            .group(group.clone())
            .relative()
            .size_full()
            .rounded(radius::CARD)
            .overflow_hidden()
            .cursor_pointer()
            .bg(tokens.surface2)
            .shadow(tokens.shadow_card())
            .when_some(self.spoken, |card, text| card.aria_label(text))
            .child(
                div()
                    .size_full()
                    .when(self.faded, |cover| cover.opacity(0.62).group_hover(group.clone(), |style| style.opacity(1.)))
                    .child(
                        Cover::new(&name, self.cover.as_ref())
                            .symbol(self.symbol)
                            .rounded(radius::CARD)
                            .letter(text::DISPLAY),
                    ),
            )
            .child(
                div().absolute().left_0().right_0().bottom_0().h(px(88.)).rounded_b(radius::CARD).bg(tokens.image_scrim()),
            )
            .child(label)
            .children(self.badge.map(|badge| {
                div()
                    .absolute()
                    .top(px(8.))
                    .left(px(8.))
                    .opacity(0.)
                    .group_hover(group.clone(), |style| style.opacity(1.))
                    .child(badge)
            }))
            .when(!self.marks.is_empty(), |card| {
                let marks = div().absolute().top(px(8.)).left(px(8.)).right(px(8.)).flex().flex_wrap().gap(px(4.));
                card.child(marks.children(self.marks))
            })
            .child(edge)
            .when_some(self.menu, |card, menu| {
                let build = menu.clone();
                card.child(
                    div()
                        .absolute()
                        .top(px(6.))
                        .right(px(6.))
                        .rounded_full()
                        .plate(&tokens)
                        .opacity(0.)
                        .group_hover(group.clone(), |style| style.opacity(1.))
                        .child(
                            IconButton::new("more", Lucide::Ellipsis, t!("characters.grid.moreActions", charName = name))
                                .small()
                                .menu(move |window, cx| build(window, cx)),
                        ),
                )
                .context_menu(move |window, cx| menu(window, cx))
            })
            .when_some(self.on_drop, |card, handler| {
                card.child(
                    // Seen while files are held above the card.
                    div()
                        .absolute()
                        .inset_0()
                        .p(px(12.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_center()
                        .rounded(radius::CARD)
                        .border_2()
                        .border_color(tokens.accent)
                        .bg(black().opacity(0.55))
                        .text_color(white())
                        .font_weight(FontWeight::SEMIBOLD)
                        .opacity(0.)
                        .group_drag_over::<ExternalPaths>(group, |style| style.opacity(1.))
                        .child(t!("characters.cover.dropHint")),
                )
                .on_drop(move |files: &ExternalPaths, window, cx| handler(files.paths(), window, cx))
            })
            .when_some(self.on_click, |card, handler| {
                card.on_click(move |event, window, cx| handler(event, window, cx))
            })
    }
}

impl Overview {
    pub(super) fn card(&mut self, item: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let library = self.library.read(cx);
        let Some((row, character)) = self.rows.get(item).and_then(|row| Some((row, library.characters().get(row.index)?)))
        else {
            return div().into_any_element();
        };
        let name = SharedString::from(character.name.clone());
        let (counts, skins) = (row.counts, character.skin_count);
        let menu = {
            let name = name.clone();
            let tools = self.tools.downgrade();
            move |_: &mut Window, cx: &mut App| {
                tools.update(cx, |tools: &mut LibraryTools, cx| tools.character_menu(&name, cx)).unwrap_or_default()
            }
        };
        let spoken = t!(
            "characters.grid.cardLabel",
            charName = name,
            enabledCount = counts.enabled_count,
            modCount = counts.mod_count,
            skinCount = skins
        );
        PortraitCard::new("character", library.title(character))
            .cover(character.cover.as_ref())
            .symbol(library.symbol(character))
            .pinned(library.preferences().is_pinned(&name))
            .faded(counts.mod_count == 0)
            .current(self.current == Some(item))
            .spoken(spoken)
            .when(counts.mod_count > 0, |card| card.corner(numbers(counts.enabled_count, counts.mod_count, &tokens)))
            .when(skins > 0, |card| card.badge(Badge::new(skins.to_string()).icon(Lucide::Shirt).on_image()))
            .menu(menu)
            .on_drop(cx.listener(move |this, paths: &[PathBuf], window, cx| {
                let (name, paths) = (name.clone(), paths.to_vec());
                this.tools.update(cx, |tools, cx| tools.drop_files(&name, paths, window, cx));
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.open(item, cx)))
            .into_any_element()
    }
}
