//! The parts of an operator or of a story in rows, each with what is in use now. The first row
//! shows all of it as the game has it.

use std::rc::Rc;

use qaqr_core::{
    games::arknights::view::parts::{Part, Parts},
    view::search::normalize,
};
use qaqr_ui::{label::tooltip, prelude::*};

use super::{CompactOptions, Links, Target, picker, tiles::mod_counts};
use crate::{
    actions::Operations,
    library::ArknightsLibrary,
    part::{Hd, PartScope, QualitySwitch},
    thumb::{Subject, Thumb, part_icon},
};

const ROW: Pixels = px(62.);
const HEADING: Pixels = px(38.);
/// More parts than this can be searched.
const SEARCHED: usize = 12;

/// What is open beside the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Open {
    /// Everything as the game has it now.
    Game,
    /// A part by its key.
    Part(String),
}

pub(super) enum PartsEvent {
    Open(Open),
    Back,
}

pub(super) struct PartsList {
    target: Target,
    title: SharedString,
    links: Links,
    compact: Option<CompactOptions>,
    parts: Rc<Parts>,
    scope: PartScope,
    open: Option<Open>,
    /// Only parts with a Mod.
    modded: bool,
    query: SharedString,
    /// Positions of section and part, and the sections with how many of them are shown.
    rows: Vec<(usize, usize)>,
    sections: Vec<(usize, usize)>,
    list: VirtualState,
    /// Still being read.
    loading: bool,
    /// Why the game's own parts are missing.
    note: Option<SharedString>,
}

impl EventEmitter<PartsEvent> for PartsList {}

impl PartsList {
    pub fn new(target: Target, links: Links, compact: Option<CompactOptions>, cx: &mut Context<Self>) -> Self {
        let (operations, library) = (Operations::global(cx), ArknightsLibrary::global(cx));
        cx.observe(&operations, |_, _, cx| cx.notify()).detach();
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        Self {
            target,
            title: SharedString::default(),
            links,
            compact,
            parts: Rc::default(),
            scope: PartScope::default(),
            open: None,
            modded: false,
            query: SharedString::default(),
            rows: Vec::new(),
            sections: Vec::new(),
            list: VirtualState::new(cx),
            loading: true,
            note: None,
        }
    }

    pub fn show(
        &mut self,
        title: SharedString,
        parts: Rc<Parts>,
        scope: PartScope,
        loading: bool,
        note: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        (self.title, self.parts, self.scope, self.loading, self.note) = (title, parts, scope, loading, note);
        self.arrange(cx);
    }

    pub fn set_open(&mut self, open: Option<Open>, reveal: bool, cx: &mut Context<Self>) {
        if self.open != open {
            self.open = open;
            if reveal && let Some(at) = self.current() {
                self.list.reveal(at);
            }
            cx.notify();
        }
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        let query = normalize(&self.query);
        let is_shown = |part: &Part| {
            let names = [&part.title, &part.key].into_iter().map(String::as_str);
            let versions = part.versions.iter().map(|version| version.title());
            (!self.modded || !part.versions.is_empty())
                && (query.is_empty() || names.chain(versions).any(|name| normalize(name).contains(&query)))
        };
        self.rows.clear();
        self.sections.clear();
        for (section, own) in self.parts.sections.iter().enumerate() {
            let before = self.rows.len();
            self.rows
                .extend(own.parts.iter().enumerate().filter(|(_, part)| is_shown(part)).map(|(at, _)| (section, at)));
            if self.rows.len() > before {
                self.sections.push((section, self.rows.len() - before));
            }
        }
        cx.notify();
    }

    fn part(&self, row: usize) -> Option<&std::sync::Arc<Part>> {
        let (section, at) = *self.rows.get(row)?;
        self.parts.sections.get(section)?.parts.get(at)
    }

    fn current(&self) -> Option<usize> {
        let Some(Open::Part(key)) = &self.open else { return None };
        (0..self.rows.len()).find(|row| self.part(*row).is_some_and(|part| part.key == *key))
    }

    fn choose(&mut self, open: Open, cx: &mut Context<Self>) {
        cx.emit(PartsEvent::Open(open));
    }

    fn row(&mut self, row: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(part) = self.part(row).cloned() else { return div().into_any_element() };
        let tokens = cx.tokens().clone();
        let selected = matches!(&self.open, Some(Open::Part(key)) if *key == part.key);
        let subject = Subject::of_part(&part, &self.scope.original(&part), Hd::of(cx).part(&part.key));
        let in_use = part.effective().is_some();
        let key = part.key.clone();
        let hint = [part.owner.as_str(), &part.title, &part.note]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        div()
            .id("part")
            .size_full()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(11.))
            .cursor_pointer()
            .map(|row| if selected { row.bg(tokens.accent_soft) } else { row.hover(|style| style.bg(tokens.hover)) })
            .tooltip(tooltip(hint))
            .child(div().size(px(48.)).flex_none().child(Thumb::new(subject, part_icon(part.kind))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .text_color(if selected { tokens.accent_text } else { tokens.fg })
                            .child(part.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(text::SMALL)
                            .text_color(if in_use { tokens.fg2 } else { tokens.fg3 })
                            .child(part.summary()),
                    ),
            )
            .children(mod_counts((part.in_use(), part.versions.len()), &tokens))
            .on_click(cx.listener(move |this, _, _, cx| this.choose(Open::Part(key.clone()), cx)))
            .into_any_element()
    }

    fn heading(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(section) = self.sections.get(at).and_then(|(section, _)| self.parts.sections.get(*section)).cloned()
        else {
            return div().into_any_element();
        };
        let tokens = cx.tokens().clone();
        let in_use = section.in_use();
        let id = SharedString::from(format!("release {}", section.id));
        let operations = Operations::global(cx);
        let (busy, running) = (operations.read(cx).is_busy(), operations.read(cx).is_running(&id));
        let title = section.title.clone();
        div()
            .size_full()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
            .child(
                div()
                    .id("count")
                    .flex_none()
                    .text_size(text::SMALL)
                    .text_color(tokens.fg3)
                    .child(format!("{in_use}/{}", section.parts.len()))
                    .tooltip(tooltip(t!("arknights.parts.sectionCount", count = section.parts.len(), modded = in_use))),
            )
            .child(div().flex_1())
            .when(in_use > 0, |heading| {
                heading.child(
                    IconButton::new("restore", Lucide::RotateCcw, t!("overlay.library.useGame"))
                        .small()
                        .loading(running)
                        .disabled(busy)
                        .on_click(move |_, window, cx| {
                            let (section, id, operations) = (section.clone(), id.clone(), operations.clone());
                            Question::new(t!("overlay.library.resetQuestion", name = title))
                                .icon(Lucide::RotateCcw, Tone::Accent)
                                .action(t!("overlay.library.useGame"))
                                .then(window, cx, move |window, cx| {
                                    operations.update(cx, |operations, cx| {
                                        operations.release(id, section.parts.iter().map(|part| &**part), window, cx);
                                    });
                                });
                        }),
                )
            })
            .into_any_element()
    }

    /// 「游戏内资源」: everything as the game has it now, in one place.
    fn game_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let selected = self.open == Some(Open::Game);
        let hint = if matches!(self.target, Target::Story(_)) {
            "overlay.library.gameStory"
        } else {
            "overlay.library.gameOperator"
        };
        div()
            .id("game")
            .h(px(50.))
            .mb(px(4.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(11.))
            .cursor_pointer()
            .map(|row| if selected { row.bg(tokens.accent_soft) } else { row.hover(|style| style.bg(tokens.hover)) })
            .child(
                div()
                    .size(px(36.))
                    .mx(px(6.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(tokens.control)
                    .child(icon(Lucide::Gamepad2, px(18.), if selected { tokens.accent_text } else { tokens.fg2 })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(if selected { tokens.accent_text } else { tokens.fg })
                    .child(t!("arknights.views.game")),
            )
            .tooltip(tooltip(t!(hint)))
            .on_click(cx.listener(|this, _, _, cx| this.choose(Open::Game, cx)))
    }

    fn bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let total = self.parts.count();
        let modded = self.parts.iter().filter(|part| !part.versions.is_empty()).count();
        let operator = if let Target::Operator(name) = &self.target { Some(name.clone()) } else { None };
        let back = t!(if self.compact.is_some() { "overlay.library.back" } else { "common.actions.back" });
        let controls = self.compact.as_ref().and_then(|options| options.controls.clone());
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        IconButton::new("back", Lucide::ArrowLeft, back)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(PartsEvent::Back))),
                    )
                    .child(picker::title(self.title.clone(), &self.target, &self.links, window, cx))
                    .child(
                        div()
                            .flex_1()
                            .h(px(34.))
                            .when(controls.is_some(), |space| space.window_control_area(WindowControlArea::Drag)),
                    )
                    .children(controls.map(|controls| controls(window, cx))),
            )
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
                            .text_size(text::SMALL)
                            .text_color(tokens.fg3)
                            .child(format!("{} / {total} {}", self.parts.in_use(), t!("arknights.parts.activeParts"))),
                    )
                    .children(operator.map(QualitySwitch::operator)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Segmented::new("shown", self.modded)
                            .small()
                            .option(false, t!("arknights.parts.filters.all"))
                            .count(total.to_string())
                            .option(true, t!("arknights.parts.filters.modded"))
                            .count(modded.to_string())
                            .on_change(cx.listener(|this, modded: &bool, _, cx| {
                                this.modded = *modded;
                                this.list.scroll_to_top();
                                this.arrange(cx);
                            })),
                    )
                    .when(total > SEARCHED || !self.query.is_empty(), |line| {
                        line.child(
                            div().flex_1().min_w_0().child(
                                SearchField::new("search parts", self.query.clone())
                                    .small()
                                    .placeholder(t!("common.actions.search"))
                                    .on_change(cx.listener(|this, query: &SharedString, _, cx| {
                                        this.query = query.clone();
                                        this.arrange(cx);
                                    })),
                            ),
                        )
                    }),
            )
            .children(self.note.as_ref().map(|note| {
                div()
                    .id("note")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(text::SMALL)
                    .text_color(tokens.warning)
                    .child(icon(Lucide::TriangleAlert, px(14.), tokens.warning))
                    .child(div().min_w_0().child(t!("arknights.parts.noGame")))
                    .tooltip(tooltip(note.clone()))
            }))
    }

    fn body(&mut self, insets: Insets, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.rows.is_empty() {
            let filtered = self.modded || !self.query.is_empty();
            return if self.loading && !filtered {
                div()
                    .pt(insets.top + px(14.))
                    .px(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .children((0..7).map(|_| Skeleton::new().height(px(48.)).corner(radius::CONTROL)))
                    .into_any_element()
            } else {
                let text = match self.target {
                    _ if filtered => t!("characters.search.noMatches"),
                    Target::Story(_) => t!("arknights.parts.storyEmpty"),
                    _ => t!("arknights.parts.empty"),
                };
                div().size_full().pt(insets.top).child(EmptyState::new(Lucide::SearchX, text)).into_any_element()
            };
        }
        let counts = self.sections.iter().map(|section| section.1).collect();
        let keys: Vec<_> = (0..self.rows.len()).filter_map(|row| Some(self.part(row)?.key.clone())).collect();
        VirtualList::new("parts", &self.list, self.rows.len(), cx.processor(Self::row))
            .item_height(ROW)
            .top(insets.top)
            .header(self.game_row(cx))
            .sections(counts, HEADING, cx.processor(Self::heading))
            .section_gap(px(8.))
            .key(move |row, _, _| keys[row].clone())
            .current(self.current())
            .on_select(cx.listener(|this, row: &usize, _, cx| {
                if this.compact.is_none()
                    && let Some(key) = this.part(*row).map(|part| part.key.clone())
                {
                    this.choose(Open::Part(key), cx);
                }
            }))
            .on_open(cx.listener(|this, row: &usize, _, cx| {
                if let Some(key) = this.part(*row).map(|part| part.key.clone()) {
                    this.choose(Open::Part(key), cx);
                }
            }))
            .into_any_element()
    }
}

impl Render for PartsList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bar = self.bar(window, cx);
        let body = cx.processor(|this: &mut Self, insets: Insets, window: &mut Window, cx: &mut Context<Self>| {
            this.body(insets, window, cx)
        });
        div()
            .size_full()
            .child(ScrollPage::new("parts page").padding(px(12.)).corner(radius::ISLAND - px(1.)).bar(bar).body(body))
    }
}
