//! The name of a page opens the others of its kind: another operator, another chapter.

use std::rc::Rc;

use qaqr_core::{
    games::arknights::view::{items::Status, stories},
    view::character_list::{CharacterListOptions, CharacterSort, arrange},
};
use qaqr_ui::prelude::*;
use qaqr_ui_library::characters::Cover;

use super::{Links, Target, tiles::mod_counts};
use crate::{
    library::ArknightsLibrary,
    thumb::{Subject, Thumb},
};

const ROW: Pixels = px(46.);

/// The title in the header of a page. A story has the ones before and after it at its side.
pub(super) fn title(title: SharedString, target: &Target, links: &Links, _: &mut Window, cx: &mut App) -> AnyElement {
    let is_story = matches!(target, Target::Story(_));
    let (here, links) = (target.clone(), links.clone());
    let picker = links.clone();
    let name = Button::new("title", title).ghost().large().trailing(Lucide::ChevronDown).popover(move |window, cx| {
        let (here, links) = (here.clone(), picker.clone());
        let view = window.use_keyed_state("picker", cx, |_, cx| Picker::new(here, links, cx));
        div().w(px(320.)).h(px(440.)).child(view)
    });
    let around = is_story.then(|| {
        let Target::Story(id) = target else { return Vec::new() };
        let library = ArknightsLibrary::global(cx);
        let stories = &library.read(cx).directory().stories;
        let at = stories.iter().position(|story| story.id == id.as_ref());
        let step = |name: &'static str, icon: Lucide, to: Option<usize>| {
            let story = to.and_then(|to| stories.get(to));
            let label = story.map(|story| story.title.clone()).unwrap_or_default();
            let (open, id) = (links.open.clone(), story.map(|story| SharedString::from(story.id.clone())));
            IconButton::new(name, icon, label).small().disabled(id.is_none()).on_click(move |_, window, cx| {
                if let Some(id) = &id {
                    open(Target::Story(id.clone()), None, window, cx);
                }
            })
        };
        vec![
            step("story before", Lucide::ChevronLeft, at.and_then(|at| at.checked_sub(1))),
            step("story after", Lucide::ChevronRight, at.map(|at| at + 1)),
        ]
    });
    div().min_w_0().flex().items_center().child(name).children(around.into_iter().flatten()).into_any_element()
}

enum Entry {
    /// A position in the characters.
    Operator(usize),
    /// A position in the stories.
    Story(usize),
}

struct Picker {
    here: Target,
    links: Links,
    library: Entity<ArknightsLibrary>,
    query: SharedString,
    entries: Rc<Vec<Entry>>,
    current: usize,
    list: VirtualState,
}

impl Picker {
    fn new(here: Target, links: Links, cx: &mut Context<Self>) -> Self {
        let library = ArknightsLibrary::global(cx);
        let mut this = Self {
            here,
            links,
            library,
            query: SharedString::default(),
            entries: Rc::default(),
            current: 0,
            list: VirtualState::new(cx),
        };
        this.find(cx);
        let open = this.entries.iter().position(|entry| this.target(entry, cx).as_ref() == Some(&this.here));
        if let Some(open) = open {
            this.current = open;
            this.list.reveal(open);
        }
        this
    }

    fn find(&mut self, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let entries = if let Target::Story(_) = self.here {
            let (rows, _) = stories::listing(&library.directory().stories, &self.query, None, Status::Everything);
            rows.into_iter().map(Entry::Story).collect()
        } else {
            let shared = library.shared().read(cx);
            let options = CharacterListOptions {
                preferences: shared.preferences(),
                sort: CharacterSort::Common,
                show_empty: true,
                loaders: shared.loaders(),
                query: &self.query,
                filled_first: true,
            };
            let rows = arrange(shared.characters(), shared.index(), &options, stories::is_operator);
            rows.into_iter().map(|row| Entry::Operator(row.index)).collect()
        };
        self.entries = Rc::new(entries);
        self.current = 0;
        cx.notify();
    }

    fn target(&self, entry: &Entry, cx: &App) -> Option<Target> {
        let library = self.library.read(cx);
        Some(match entry {
            Entry::Operator(at) => {
                Target::Operator(library.shared().read(cx).characters().get(*at)?.name.clone().into())
            }
            Entry::Story(at) => Target::Story(library.directory().stories.get(*at)?.id.clone().into()),
        })
    }

    fn pick(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.entries.get(at).and_then(|entry| self.target(entry, cx)) else { return };
        let open = self.links.open.clone();
        window.defer(cx, move |window, cx| {
            close_popup(window, cx);
            open(target, None, window, cx);
        });
    }

    fn row(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let Some(entry) = self.entries.get(at) else { return div().into_any_element() };
        let is_here = self.target(entry, cx).as_ref() == Some(&self.here);
        let library = self.library.read(cx);
        let directory = library.directory().clone();
        let (picture, name, counts) = match entry {
            Entry::Operator(at) => {
                let shared = library.shared().read(cx);
                let Some(character) = shared.characters().get(*at) else { return div().into_any_element() };
                let title = library
                    .operator(&character.name)
                    .map_or_else(|| character.name.clone(), |operator| operator.title.clone());
                let picture = div().size(px(34.)).child(Cover::of(character).rounded(radius::CONTROL));
                (picture, title, (character.counts.enabled_count, character.counts.mod_count))
            }
            Entry::Story(at) => {
                let Some(story) = directory.stories.get(*at) else { return div().into_any_element() };
                let subject = Subject::of_cover(&story.cover, Some(&story.id));
                let picture = div().w(px(56.)).h(px(34.)).child(Thumb::new(subject, Lucide::Image));
                (picture, story.title.clone(), (story.enabled, story.mods.len()))
            }
        };
        div()
            .id("choice")
            .size_full()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(radius::CONTROL)
            .cursor_pointer()
            .when(self.current == at, |row| row.bg(tokens.control))
            .hover(|style| style.bg(tokens.control_hover))
            .child(picture.flex_none())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(is_here, |name| name.font_weight(FontWeight::SEMIBOLD).text_color(tokens.accent_text))
                    .child(name),
            )
            .children(mod_counts(counts, &tokens))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(at, window, cx)))
            .into_any_element()
    }
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hint = if matches!(self.here, Target::Story(_)) {
            "arknights.categories.search"
        } else {
            "characters.search.placeholder"
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div().p(px(10.)).pb(px(4.)).child(
                    SearchField::new("pick", self.query.clone())
                        .placeholder(t!(hint))
                        .on_change(cx.listener(|this, query: &SharedString, _, cx| {
                            this.query = query.clone();
                            this.list.scroll_to_top();
                            this.find(cx);
                        }))
                        .on_submit(
                            cx.listener(|this, _: &SharedString, window, cx| this.pick(this.current, window, cx)),
                        ),
                ),
            )
            .child(
                div().flex_1().min_h_0().child(
                    VirtualList::new("choices", &self.list, self.entries.len(), cx.processor(Self::row))
                        .item_height(ROW)
                        .current(Some(self.current))
                        .on_select(cx.listener(|this, at: &usize, _, cx| {
                            this.current = *at;
                            cx.notify();
                        }))
                        .on_open(cx.listener(|this, at: &usize, window, cx| this.pick(*at, window, cx))),
                ),
            )
    }
}
