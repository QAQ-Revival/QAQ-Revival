//! A character in a list: its picture, its name, how many of its Mods are on.

use qaqr_core::{
    characters::{
        directories::{CharacterSummary, ModCounts},
        images::ImageSource,
    },
    view::character_list::cover_initials,
};
use qaqr_ui::{label::tooltip, picture::PictureState, prelude::*};

/// The picture of a character, or its initials, or what stands for a folder. Fills its parent.
#[derive(IntoElement)]
pub struct Cover {
    image: Option<ImageSource>,
    initials: SharedString,
    symbol: Option<Lucide>,
    corner: Pixels,
    letter: Pixels,
}

impl Cover {
    pub fn new(name: &str, image: Option<&ImageSource>) -> Self {
        Self {
            image: image.cloned(),
            initials: cover_initials(name).into(),
            symbol: None,
            corner: px(0.),
            letter: text::LARGE,
        }
    }
    pub fn of(character: &CharacterSummary) -> Self {
        Self::new(&character.name, character.cover.as_ref())
    }
    /// Drawn instead of the initials: `Library::symbol`.
    pub fn symbol(mut self, symbol: Option<Lucide>) -> Self {
        self.symbol = symbol;
        self
    }
    pub fn rounded(mut self, radius: Pixels) -> Self {
        self.corner = radius;
        self
    }
    /// The size of the initials.
    pub fn letter(mut self, size: Pixels) -> Self {
        self.letter = size;
        self
    }
}

impl RenderOnce for Cover {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens();
        let picture = self.image.map(|image| Picture::source(&image).rounded(self.corner).focus(0.5, 0.12));
        match picture.filter(|picture| picture.state(cx) != PictureState::Failed) {
            Some(picture) => div().size_full().child(picture),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(self.corner)
                .bg(tokens.placeholder())
                .font_family(theme::FONT_DISPLAY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(self.letter)
                .text_color(tokens.fg3)
                .map(|cover| match self.symbol {
                    Some(symbol) => cover.child(icon(symbol, self.letter * 1.2, tokens.fg3)),
                    None => cover.child(self.initials),
                }),
        }
    }
}

/// How many Mods are on, and how many there are.
pub fn counts(counts: ModCounts, tokens: &Tokens) -> impl IntoElement + use<> {
    let enabled = counts.enabled_count;
    div()
        .flex()
        .flex_none()
        .text_size(text::SMALL)
        .text_color(tokens.fg3)
        .when(enabled > 0, |count| {
            count
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(tokens.accent_text).child(enabled.to_string()))
                .child("/")
        })
        .child(counts.mod_count.to_string())
}

type Open = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A row of 52 pixels, or only the picture with the name as its hint.
#[derive(IntoElement)]
pub struct CharacterItem {
    id: ElementId,
    name: SharedString,
    cover: Option<ImageSource>,
    symbol: Option<Lucide>,
    counts: Option<ModCounts>,
    active: bool,
    hinted: bool,
    narrow: bool,
    pinned: bool,
    on_click: Option<Open>,
}

impl CharacterItem {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, cover: Option<&ImageSource>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            cover: cover.cloned(),
            symbol: None,
            counts: None,
            active: false,
            hinted: false,
            narrow: false,
            pinned: false,
            on_click: None,
        }
    }
    pub fn symbol(mut self, symbol: Option<Lucide>) -> Self {
        self.symbol = symbol;
        self
    }
    pub fn counts(mut self, counts: ModCounts) -> Self {
        self.counts = Some(counts);
        self
    }
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
    /// The keyboard is here.
    pub fn hinted(mut self, hinted: bool) -> Self {
        self.hinted = hinted;
        self
    }
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }
    /// Only the picture.
    pub fn narrow(mut self, narrow: bool) -> Self {
        self.narrow = narrow;
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for CharacterItem {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let lit = self.counts.is_none_or(|counts| counts.mod_count > 0);
        div()
            .id(self.id)
            .size_full()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(11.))
            .cursor_pointer()
            .when(self.narrow, |row| row.px(px(0.)).justify_center().tooltip(tooltip(self.name.clone())))
            .map(|row| match (self.active, self.hinted) {
                (true, _) => row.bg(tokens.accent_soft),
                (_, true) => row.bg(tokens.hover),
                _ => row.hover(|style| style.bg(tokens.hover)),
            })
            .child(
                div()
                    .size(px(38.))
                    .flex_none()
                    .when(!lit, |cover| cover.opacity(0.5))
                    .child(Cover::new(&self.name, self.cover.as_ref()).symbol(self.symbol).rounded(px(10.))),
            )
            .when(!self.narrow, |row| {
                row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(self.active, |name| name.font_weight(FontWeight::SEMIBOLD))
                        .text_color(match (self.active, lit) {
                            (true, _) => tokens.accent_text,
                            (_, true) => tokens.fg,
                            _ => tokens.fg2,
                        })
                        .child(self.name),
                )
                .when(self.pinned, |row| row.child(icon(Lucide::Pin, px(12.), tokens.fg3)))
                .children(self.counts.map(|shown| counts(shown, &tokens)))
            })
            .when_some(self.on_click, |row, handler| row.on_click(handler))
    }
}
