//! One part: every version of it with a real preview, the one in use first, and one click to use
//! another. The user comes to see what the choices look like and to pick one.

mod card;
mod quality;
mod relations;

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use qaqr_core::{
    api::arknights_preview::{
        ComparedVersion, PreviewGroup, PreviewListing, PreviewSource, Similarity, StoryCatalogue,
        arknights_group_previews,
    },
    games::arknights::view::parts::{Kind, Part, Version},
    task,
};
use qaqr_ui::prelude::*;

pub use quality::{Hd, QualitySwitch};
pub use relations::Related;

use crate::{
    actions::Operations,
    library::{ArknightsEvent, ArknightsLibrary},
    page::Links,
    preview::{PreviewOptions, Previewer, SharedClock, expected_height, fitted_height},
    thumb::mod_source,
};

/// A chibi or anything small is seen well in a card of this width.
const CARD_WIDTH: Pixels = px(400.);
/// Cards grow no further beside others.
const WIDEST_CARD: Pixels = px(1100.);
/// Most of what a part shows is as high as wide.
const USUAL: Size<Pixels> = size(px(1.), px(1.));
/// Previews that stay ready beside those on the screen.
const RETAINED: usize = 8;
/// More versions than this are not compared with each other.
const COMPARED: usize = 64;

/// Where a part belongs.
#[derive(Clone, Default)]
pub struct PartScope {
    /// The operator the part is of, for the choice of high resolution and for the comparison.
    pub character: Option<SharedString>,
    /// The story whose page shows the part.
    pub story: Option<SharedString>,
    /// What the game holds of the operator, when the page has read it.
    pub listing: Option<Arc<PreviewListing>>,
    pub catalogue: Option<Arc<StoryCatalogue>>,
}

impl PartScope {
    /// Where the game's own version of a part is read.
    pub fn original(&self, part: &Part) -> PreviewSource {
        match &self.character {
            Some(name) if self.story.is_none() => {
                PreviewSource::Game { character_name: name.to_string(), effective: false }
            }
            _ => PreviewSource::Bundle { bundle: part.bundle.clone(), effective: false },
        }
    }

    /// The same as the game shows it now, with the Mods in use merged.
    pub fn effective(&self, part: &Part) -> PreviewSource {
        match self.original(part) {
            PreviewSource::Game { character_name, .. } => PreviewSource::Game { character_name, effective: true },
            PreviewSource::Bundle { bundle, .. } => PreviewSource::Bundle { bundle, effective: true },
            source => source,
        }
    }
}

/// A card of the page.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Card {
    /// Several versions in use together, as the game shows them.
    Merged,
    /// The game's own.
    Original,
    /// By the version's id.
    Version(String),
}

struct Shown {
    previewer: Entity<Previewer>,
    drawn: u64,
}

pub struct PartView {
    part: Arc<Part>,
    scope: PartScope,
    links: Links,
    narrow: bool,
    /// The order of the versions, taken when the page opened, so that a card does not jump away
    /// under the pointer when it is chosen.
    order: Vec<Option<String>>,
    cards: Vec<Card>,
    groups: Vec<Group>,
    expanded: HashSet<String>,
    grouping: Option<Task<()>>,
    /// Previews are made while the grid draws its cards.
    previews: Rc<RefCell<HashMap<Card, Shown>>>,
    frame: u64,
    grid: VirtualState,
    /// Moving figures of a part show the same moment, so that they can be compared.
    clock: SharedClock,
}

/// Versions that look like another one and are folded into its card.
struct Group {
    base: String,
    others: Vec<String>,
    remark: &'static str,
}

impl PartView {
    /// `narrow` leaves out what does not fit a window of 420 pixels.
    pub fn new(part: Arc<Part>, scope: PartScope, links: Links, narrow: bool, cx: &mut Context<Self>) -> Self {
        let operations = Operations::global(cx);
        cx.observe(&operations, |_, _, cx| cx.notify()).detach();
        let library = ArknightsLibrary::global(cx);
        cx.subscribe(&library, |_, _, event: &ArknightsEvent, cx| {
            if *event == ArknightsEvent::Quality {
                cx.notify();
            }
        })
        .detach();
        let mut this = Self {
            order: part.cards(),
            part,
            scope,
            links,
            narrow,
            cards: Vec::new(),
            groups: Vec::new(),
            expanded: HashSet::new(),
            grouping: None,
            previews: Rc::default(),
            frame: 0,
            grid: VirtualState::new(cx),
            clock: SharedClock::default(),
        };
        this.arrange();
        this.compare_versions(cx);
        this
    }

    pub fn part(&self) -> &Arc<Part> {
        &self.part
    }

    /// Takes the present state of the part, or another part.
    pub fn show(&mut self, part: Arc<Part>, scope: PartScope, cx: &mut Context<Self>) {
        let ids = |part: &Part| part.versions.iter().map(|version| version.id.clone()).collect::<HashSet<_>>();
        let is_other = self.part.key != part.key;
        let changed = is_other || ids(&self.part) != ids(&part);
        if !changed && *self.part == *part {
            self.scope = scope;
            return;
        }
        if is_other {
            self.previews.borrow_mut().clear();
            self.clock = SharedClock::default();
            self.expanded.clear();
            self.grid.scroll_to_top();
        }
        self.part = part;
        self.scope = scope;
        if changed {
            self.order = self.part.cards();
            self.groups.clear();
            self.compare_versions(cx);
        }
        self.arrange();
        cx.notify();
    }

    /// Sound and movement end: the page is gone or the window is hidden.
    pub fn suspend(&mut self, cx: &mut Context<Self>) {
        for shown in self.previews.borrow().values() {
            shown.previewer.update(cx, |previewer, cx| previewer.suspend(cx));
        }
    }

    /// Which cards there are now.
    fn arrange(&mut self) {
        let hidden: HashSet<&String> = self
            .groups
            .iter()
            .filter(|group| !self.expanded.contains(&group.base))
            .flat_map(|group| self.folded(group))
            .collect();
        let mut cards = Vec::new();
        if self.part.in_use() > 1 && !self.part.blocked {
            cards.push(Card::Merged);
        }
        for id in &self.order {
            match id {
                None => cards.push(Card::Original),
                Some(id) if hidden.contains(id) || self.part.version(id).is_none() => {}
                Some(id) => {
                    cards.push(Card::Version(id.clone()));
                    // What was folded into a card follows it.
                    let unfolded = self.groups.iter().find(|group| group.base == *id && self.expanded.contains(id));
                    cards.extend(unfolded.into_iter().flat_map(|group| self.folded(group)).cloned().map(Card::Version));
                }
            }
        }
        let mut seen = HashSet::new();
        cards.retain(|card| seen.insert(card.clone()));
        self.cards = cards;
        self.previews.borrow_mut().retain(|card, _| seen.contains(card));
    }

    /// The versions a group folds away. One in use keeps its card.
    fn folded<'a>(&'a self, group: &'a Group) -> impl Iterator<Item = &'a String> {
        group.others.iter().filter(|id| self.part.version(id).is_some_and(|version| !version.enabled))
    }

    /// Finds versions that look alike. The comparison is optional: without it every card stays.
    fn compare_versions(&mut self, cx: &mut Context<Self>) {
        let versions = &self.part.versions;
        self.grouping = None;
        if !(2..=COMPARED).contains(&versions.len())
            || !self.part.kind.is_compared()
            || versions.iter().any(Version::is_blocked)
        {
            return;
        }
        let ids: Vec<_> = versions.iter().map(|version| version.id.clone()).collect();
        let compared: Vec<_> = versions
            .iter()
            .map(|version| ComparedVersion {
                character_name: version.owner().character_name.clone(),
                mod_name: version.owner().mod_name.clone(),
                title: version.title().to_owned(),
            })
            .collect();
        let key = self.part.key.clone();
        self.grouping = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let found = task::attempt(move || arknights_group_previews(&key, &compared)).await;
            let Ok(found) = found else { return };
            let _ = this.update(cx, |this, cx| {
                this.groups = found.iter().filter_map(|group| describe(group, &ids)).collect();
                this.arrange();
                cx.notify();
            });
        }));
    }

    fn previewer(&mut self, card: &Card, cx: &mut Context<Self>) -> Entity<Previewer> {
        self.frame += 1;
        if let Some(shown) = self.previews.borrow_mut().get_mut(card) {
            shown.drawn = self.frame;
            return shown.previewer.clone();
        }
        let (source, title, listing) = match card {
            Card::Merged => (self.scope.effective(&self.part), t!("arknights.views.game"), None),
            Card::Original => {
                (self.scope.original(&self.part), t!("arknights.parts.gameVersion"), self.scope.listing.clone())
            }
            Card::Version(id) => {
                let version = self.part.version(id);
                let owner = version.map(|version| version.owner().clone()).unwrap_or_default();
                (mod_source(owner), version.map(|version| version.title().to_owned()).unwrap_or_default(), None)
            }
        };
        let options = PreviewOptions {
            part: (!self.part.blocked).then(|| self.part.key.clone()),
            kind: Some(self.part.kind),
            catalogue: self.scope.catalogue.clone(),
            title: format!("{} · {title}", self.part.full_title()).into(),
            sound: matches!(self.part.kind, Kind::Item(_)).then(|| self.part.title.clone().into()),
            clock: self.clock.clone(),
            ..Default::default()
        };
        let previewer = cx.new(|cx| {
            let mut previewer = match listing {
                Some(listing) => Previewer::with_listing(source, listing, options, cx),
                None => Previewer::new(source, options, cx),
            };
            previewer.follow_library(cx);
            previewer
        });
        let mut previews = self.previews.borrow_mut();
        previews.insert(card.clone(), Shown { previewer: previewer.clone(), drawn: self.frame });
        if previews.len() > RETAINED + 6 {
            let mut drawn: Vec<_> = previews.values().map(|shown| shown.drawn).collect();
            drawn.sort_unstable();
            let old = drawn[drawn.len() - RETAINED];
            previews.retain(|_, shown| shown.drawn >= old);
        }
        previewer
    }

    /// The part with the outfit it is of.
    pub fn title(&self) -> SharedString {
        self.part.full_title().into()
    }

    fn toggle_group(&mut self, base: &str, cx: &mut Context<Self>) {
        if !self.expanded.remove(base) {
            self.expanded.insert(base.to_owned());
        }
        self.arrange();
        cx.notify();
    }

    /// Whether the part has pictures that can be compared and made sharper.
    fn has_pictures(&self) -> bool {
        !self.part.blocked && !self.part.kind.is_sound()
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let folded: usize = self
            .groups
            .iter()
            .filter(|group| !self.expanded.contains(&group.base))
            .map(|group| self.folded(group).count())
            .sum();
        let total = self.part.versions.len();
        let count = if folded > 0 {
            t!("arknights.parts.groupCount", count = total - folded, total = total)
        } else {
            t!("arknights.parts.mods", count = total)
        };
        let title = self.part.full_title();
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(10.))
            // The narrow window has the title beside its way back.
            .when(!self.narrow, |bar| {
                bar.child(
                    div()
                        .id("part title")
                        .min_w_0()
                        .truncate()
                        .font_family(theme::FONT_DISPLAY)
                        .text_size(text::TITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.clone())
                        .tooltip(qaqr_ui::label::tooltip(title)),
                )
            })
            .when(total > 0 || self.narrow, |bar| {
                bar.child(div().flex_none().text_size(text::SMALL).text_color(tokens.fg3).child(count))
            })
            .child(div().flex_1())
            .when(self.has_pictures(), |bar| {
                bar.child(QualitySwitch::part(self.part.key.clone(), self.scope.character.clone()))
            })
    }

    /// The grid of cards beneath a bar.
    fn grid(&mut self, insets: Insets, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let padding = if self.narrow { px(10.) } else { px(16.) };
        let kind = self.part.kind;
        let (previews, cards) = (self.previews.clone(), Rc::new(self.cards.clone()));
        let extra: Vec<Pixels> = self.cards.iter().map(|card| self.extra_height(card)).collect();
        let names = cards.clone();
        VirtualGrid::new("versions", &self.grid, self.cards.len(), cx.processor(Self::card))
            .min_width(if self.narrow { px(280.) } else { self.least_width(cx) })
            .max_columns(self.cards.len().max(1))
            .when(self.cards.len() > 1, |grid| grid.max_width(WIDEST_CARD))
            .heights(move |index, room, cx| {
                let shown = previews.borrow();
                let width = room.width - card::SIDES;
                let around = card::FRAME + extra.get(index).copied().unwrap_or_default();
                // The whole card, with the controls below the preview, is visible at once.
                let limit = room.height - around - expected_height(kind, px(0.));
                // Until a card has its own content it has the shape of the others.
                let others = || shown.values().find_map(|shown| shown.previewer.read(cx).content_size());
                let own = cards.get(index).and_then(|card| shown.get(card));
                let inner = match own.map(|shown| shown.previewer.read(cx)) {
                    Some(previewer) => previewer.card_height(width, limit, others().unwrap_or(USUAL)),
                    None => expected_height(kind, fitted_height(others().unwrap_or(USUAL), width, limit)),
                };
                inner + around
            })
            .key(move |index, _, _| names[index].clone())
            .gap(px(14.))
            .padding(padding)
            .top(insets.top)
            .when_some(self.hint(), |grid, hint| grid.header(hint_line(hint, cx)))
            .when(!self.part.blocked, |grid| {
                grid.footer(Related::new(
                    self.part.key.clone(),
                    self.scope.story.clone(),
                    self.scope.character.clone(),
                    self.links.clone(),
                ))
            })
    }

    /// The more pixels the pictures have, the more room a card gets.
    fn least_width(&self, cx: &App) -> Pixels {
        let kind = self.part.kind;
        if kind.is_sound() || matches!(kind, Kind::Battle | Kind::Base) {
            return CARD_WIDTH;
        }
        let previews = self.previews.borrow();
        let sides = previews.values().filter_map(|shown| shown.previewer.read(cx).resolution());
        // Until one was read, what is usual for its kind.
        let usual = if kind.is_of_outfit() { 2048 } else { 1024 };
        match sides.max().unwrap_or(usual) {
            1536.. => px(640.),
            900.. => px(560.),
            _ => CARD_WIDTH,
        }
    }

    fn hint(&self) -> Option<String> {
        self.part.versions.is_empty().then(|| t!("arknights.parts.noneHint"))
    }
}

fn describe(group: &PreviewGroup, ids: &[String]) -> Option<Group> {
    let has = |wanted: Similarity| group.others.iter().any(|other| other.similarity == wanted);
    let others: Vec<_> = group.others.iter().filter_map(|other| ids.get(other.index).cloned()).collect();
    (!others.is_empty()).then_some(Group {
        base: ids.get(group.base)?.clone(),
        others,
        remark: if has(Similarity::Coverage) {
            "arknights.parts.groupCoverage"
        } else if has(Similarity::Near) {
            "arknights.parts.groupNear"
        } else {
            "arknights.parts.groupSame"
        },
    })
}

fn hint_line(text: String, cx: &App) -> Div {
    div().pb(px(12.)).text_color(cx.tokens().fg3).child(text)
}

impl Render for PartView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header = self.header(cx);
        let body = cx.processor(|this: &mut Self, insets: Insets, window: &mut Window, cx: &mut Context<Self>| {
            this.grid(insets, window, cx).into_any_element()
        });
        let page = ScrollPage::new("part");
        let page = if self.narrow { page } else { page.corner(radius::ISLAND - px(1.)) };
        div().size_full().child(page.bar(header).body(body))
    }
}
