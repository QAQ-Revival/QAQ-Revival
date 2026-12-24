//! Choosing a character: a search field over a list of all of them.

use std::rc::Rc;

use qaqr_core::{api::imports::OTHER_CHARACTER, view::character_list::picker};
use qaqr_ui::prelude::*;

use super::CharacterItem;
use crate::library::{Library, LibraryExt as _};

type Picked = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// What can be chosen, and what is asked.
#[derive(Clone, Default)]
pub struct CharacterPick {
    /// The question, such as 「移动「日常」到」.
    pub title: SharedString,
    /// Left out of the list: where the thing is now.
    pub except: Option<SharedString>,
    /// The character that is chosen now.
    pub chosen: Option<SharedString>,
    /// Offers a new folder with the name that was typed, and the folder for everything else.
    pub any_name: bool,
}

#[derive(Clone, PartialEq)]
enum Entry {
    Other,
    New(SharedString),
    Character(usize),
}

/// The list with its search field. Put it into a popover, or call [`pick`].
pub struct CharacterPicker {
    library: Entity<Library>,
    list: VirtualState,
    options: CharacterPick,
    query: SharedString,
    entries: Vec<Entry>,
    current: usize,
    on_pick: Picked,
}

impl CharacterPicker {
    pub fn new(
        options: CharacterPick,
        on_pick: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let library = cx.library();
        cx.observe(&library, |this, _, cx| this.find(cx)).detach();
        let mut this = Self {
            library,
            list: VirtualState::new(cx),
            options,
            query: SharedString::default(),
            entries: Vec::new(),
            current: 0,
            on_pick: Rc::new(on_pick),
        };
        this.find(cx);
        this
    }

    fn find(&mut self, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let characters = library.characters();
        let typed = self.query.trim();
        let found = picker(characters, library.index(), library.preferences(), typed);
        let found = found.into_iter().filter(|index| Some(characters[*index].name.as_str()) != self.options.except.as_deref());
        let mut entries: Vec<_> = found.map(Entry::Character).collect();
        if self.options.any_name {
            if typed.is_empty() {
                entries.insert(0, Entry::Other);
            } else if library.character(typed).is_none() {
                entries.push(Entry::New(typed.to_owned().into()));
            }
        }
        // The keyboard starts at a character, not at the folder for everything else.
        self.current = usize::from(entries.first() == Some(&Entry::Other) && entries.len() > 1);
        self.entries = entries;
        cx.notify();
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let name = match self.entries.get(index) {
            Some(Entry::Other) => OTHER_CHARACTER.into(),
            Some(Entry::New(name)) => name.clone(),
            Some(Entry::Character(index)) => {
                self.library.read(cx).characters().get(*index).map(|character| character.name.clone()).unwrap_or_default().into()
            }
            None => return,
        };
        let on_pick = self.on_pick.clone();
        // The handler may take this view away.
        window.defer(cx, move |window, cx| on_pick(&name, window, cx));
    }

    fn entry(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let library = self.library.read(cx);
        let active = index == self.current;
        let choose = cx.listener(move |this, _: &ClickEvent, window, cx| this.choose(index, window, cx));
        let special = |name: Lucide, label: String| {
            div()
                .id("entry")
                .size_full()
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(11.))
                .cursor_pointer()
                .map(|row| if active { row.bg(tokens.hover) } else { row.hover(|style| style.bg(tokens.hover)) })
                .child(
                    div()
                        .size(px(38.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(px(10.))
                        .bg(tokens.control)
                        .child(icon(name, px(16.), tokens.fg2)),
                )
                .child(div().flex_1().min_w_0().truncate().child(label))
        };
        match &self.entries[index] {
            Entry::Other => {
                special(Lucide::Folder, t!("characters.import.unmatchedGroup")).on_click(choose).into_any_element()
            }
            Entry::New(name) => {
                special(Lucide::Plus, t!("characters.import.useNewGroup", charQuery = name)).on_click(choose).into_any_element()
            }
            Entry::Character(position) => {
                let Some(character) = library.characters().get(*position) else { return div().into_any_element() };
                let chosen = self.options.chosen.as_deref() == Some(character.name.as_str());
                CharacterItem::new("entry", character.name.clone(), character.cover.as_ref())
                    .symbol(library.symbol(&character.name))
                    .pinned(library.preferences().is_pinned(&character.name))
                    .hinted(active)
                    .active(chosen)
                    .on_click(choose)
                    .into_any_element()
            }
        }
    }
}

impl Render for CharacterPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let nothing = self.entries.is_empty();
        div()
            .size_full()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let last = this.entries.len().saturating_sub(1);
                this.current = match event.keystroke.key.as_str() {
                    "down" => (this.current + 1).min(last),
                    "up" => this.current.saturating_sub(1),
                    _ => return,
                };
                this.list.reveal(this.current);
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                div().px(px(12.)).pt(px(10.)).pb(px(6.)).child(
                    SearchField::new("pick-search", self.query.clone())
                        .autofocus()
                        .placeholder(t!(if self.options.any_name {
                            "characters.import.groupSearchPlaceholder"
                        } else {
                            "characters.search.placeholder"
                        }))
                        .on_change(cx.listener(|this, query: &SharedString, _, cx| {
                            this.query = query.clone();
                            this.list.scroll_to_top();
                            this.find(cx);
                        }))
                        .on_submit(cx.listener(|this, _: &SharedString, window, cx| this.choose(this.current, window, cx))),
                ),
            )
            .child(div().flex_1().min_h_0().child(if nothing {
                EmptyState::new(Lucide::SearchX, t!("characters.search.noMatchingCharacter")).into_any_element()
            } else {
                VirtualList::new("pick-list", &self.list, self.entries.len(), cx.processor(Self::entry))
                    .item_height(px(48.))
                    // The rows' own space makes the portraits start below the field.
                    .padding(px(4.))
                    .into_any_element()
            }))
    }
}

/// Asks for a character in a sheet and hands its name over. The sheet closes with the answer.
pub fn pick(
    options: CharacterPick,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) {
    let title = options.title.clone();
    let picker = cx.new(|cx| {
        CharacterPicker::new(
            options,
            move |name, window, cx| {
                close_layer(window, cx);
                then(name, window, cx);
            },
            cx,
        )
    });
    Sheet::new(title.clone())
        .width(px(380.))
        .bare()
        .body_with(move |_, cx| {
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_none()
                        .pl(px(12.))
                        .pr(px(2.))
                        .pt(px(12.))
                        .pb(px(4.))
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(text::LARGE)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title.clone()),
                        )
                        .child(
                            IconButton::new("close", Lucide::X, t!("common.actions.close"))
                                .on_click(|_, window, cx| close_layer(window, cx)),
                        ),
                )
                .child(div().flex_1().min_h_0().child(picker.clone()))
                .text_color(cx.tokens().fg)
        })
        .open(window, cx);
}
