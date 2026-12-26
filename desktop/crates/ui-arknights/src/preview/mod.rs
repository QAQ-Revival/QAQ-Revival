//! Looks into a Mod or the game: outfits, pictures, models with their animations, story portraits
//! with their faces, sounds. One [`Previewer`] serves the cards of a part, the page of the game's
//! resources and the full window.

mod clock;
mod draw;
mod full;
mod load;
mod model;
mod portrait;
mod sounds;

use std::{collections::HashMap, sync::Arc};

use qaqr_core::{
    api::arknights_preview::{ItemKind, PreviewItem, PreviewListing, PreviewSource, StoryCatalogue},
    games::arknights::view::{
        parts::Kind,
        tree::{self, Node, Shown},
    },
};
use qaqr_ui::{prelude::*, viewer::ViewerState};

pub(crate) use clock::SharedClock;
pub use full::open_file;
pub use sounds::stop_sounds;

use load::Stage;
pub(crate) use model::{Model, Prepared};

/// Models and pictures one previewer keeps ready, the last ones it showed.
const KEPT: usize = 4;

/// No card shows less than this, however flat its content is.
const LEAST_HEIGHT: Pixels = px(200.);

/// How high content of this shape is in a card of this width. A tall one ends with the page and has room at its sides.
pub(crate) fn fitted_height(content: Size<Pixels>, width: Pixels, limit: Pixels) -> Pixels {
    (width * (content.height / content.width.max(px(1.)))).round().min(limit).max(LEAST_HEIGHT)
}

/// Where a previewer is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// In a card: its choices float over the picture, and the room below it is reserved.
    #[default]
    Card,
    /// On a page of its own.
    Page,
}

/// What of a source is shown, and how.
#[derive(Clone, Default)]
pub struct PreviewOptions {
    /// Only what belongs to this part, or to the bundle it names.
    pub part: Option<String>,
    /// What the part is, which tells how much room its controls take before it was read.
    pub kind: Option<Kind>,
    /// Each bundle's own textures and texts too.
    pub raw: bool,
    /// The game's names, for summons and enemies.
    pub catalogue: Option<Arc<StoryCatalogue>>,
    /// Only what this picks.
    pub includes: Option<fn(&PreviewItem) -> bool>,
    pub place: Place,
    /// For the full window.
    pub title: SharedString,
    /// What the only sound of a source is called. The files know no better than their own mark.
    pub sound: Option<SharedString>,
    /// Previews with the same clock play together.
    pub(crate) clock: SharedClock,
}

/// A stage with its own zoom, so that going back to it finds it as it was left.
struct Kept {
    item: usize,
    stage: Stage,
    viewer: ViewerState,
}

pub struct Previewer {
    source: PreviewSource,
    options: PreviewOptions,
    listing: Option<Arc<PreviewListing>>,
    error: Option<SharedString>,
    tree: Node,
    path: Vec<String>,
    selected: Shown,
    kept: Vec<Kept>,
    /// The size of what was ready last, for while the next thing is being read.
    measured: Option<Size<Pixels>>,
    /// Items that are being unpacked, and those that could not be.
    loading: HashMap<usize, Task<()>>,
    failed: HashMap<usize, SharedString>,
    opening: Option<Task<()>>,
    /// Items made ready ahead of the user.
    ahead: Option<Task<()>>,
    sounds: sounds::Sounds,
    /// Shown over the whole window. The place it came from stays empty meanwhile.
    is_full: bool,
}

impl Previewer {
    pub fn new(source: PreviewSource, options: PreviewOptions, cx: &mut Context<Self>) -> Self {
        options.clock.join(cx.weak_entity());
        let mut this = Self::empty(source, options);
        this.open(cx);
        this
    }

    /// Shows a listing the page has read already.
    pub fn with_listing(
        source: PreviewSource,
        listing: Arc<PreviewListing>,
        options: PreviewOptions,
        cx: &mut Context<Self>,
    ) -> Self {
        options.clock.join(cx.weak_entity());
        let mut this = Self::empty(source, options);
        this.receive(Ok(listing), cx);
        this
    }

    fn empty(source: PreviewSource, options: PreviewOptions) -> Self {
        Self {
            source,
            options,
            listing: None,
            error: None,
            tree: tree::build(&[], false, |_| true),
            path: Vec::new(),
            selected: Shown::Nothing,
            kept: Vec::new(),
            measured: None,
            loading: HashMap::new(),
            failed: HashMap::new(),
            opening: None,
            ahead: None,
            sounds: sounds::Sounds::default(),
            is_full: false,
        }
    }

    pub fn source(&self) -> &PreviewSource {
        &self.source
    }

    fn items(&self) -> &[PreviewItem] {
        self.listing.as_ref().map_or(&[], |listing| &listing.items)
    }

    fn shown(&self) -> Shown {
        self.selected.clone()
    }

    /// Whether there is nothing to show, once that is known.
    pub fn is_empty(&self) -> bool {
        self.listing.is_some() && self.tree.is_empty()
    }

    fn set_listing(&mut self, listing: Arc<PreviewListing>) {
        let includes = |item: &PreviewItem| {
            self.options.part.as_ref().is_none_or(|part| listing.in_part(item, part))
                && self.options.includes.is_none_or(|includes| includes(item))
        };
        let raw = self.options.raw && self.options.part.is_none();
        let mut tree = tree::build(&listing.items, raw, includes);
        if let Some(replacements) = &listing.replacements {
            let names = self.options.catalogue.as_ref().map(|catalogue| &catalogue.names);
            tree::put_replaced_first(&mut tree, &listing.items, replacements, names);
        }
        if self.path.is_empty()
            && let Some(first) = listing.card_items.as_ref().and_then(|ids| ids.first())
            && self.options.place == Place::Card
        {
            self.path = tree::path_to(&tree, first);
        }
        self.selected = tree::open(&tree, &listing.items, &self.path).1;
        self.tree = tree;
        self.listing = Some(listing);
    }

    /// Opens a tab.
    fn choose(&mut self, depth: usize, option: usize, cx: &mut Context<Self>) {
        let mut path: Vec<String> = Vec::new();
        {
            let (rows, _) = tree::resolve(&self.tree, &self.path);
            path.extend(rows.iter().take(depth).map(|row| row.node().id.clone()));
            path.extend(rows.get(depth).and_then(|row| row.options.get(option)).map(|node| node.id.clone()));
        }
        self.selected = tree::open(&self.tree, self.items(), &path).1;
        self.path = path;
        self.sounds.stop();
        self.show(cx);
        cx.notify();
    }

    fn kept(&mut self, item: usize) -> Option<&mut Kept> {
        self.kept.iter_mut().find(|kept| kept.item == item)
    }

    /// Everything stops: the page is gone or the window is hidden.
    pub fn suspend(&mut self, cx: &mut Context<Self>) {
        self.sounds.stop();
        cx.notify();
    }

    /// Whether the controls below the picture are for something that moves, has faces or is heard.
    fn below(&self) -> Below {
        if let (Place::Card, Some(kind)) = (self.options.place, self.options.kind) {
            return Below::of(kind);
        }
        match self.shown() {
            Shown::Item(item) => match self.items()[item].kind {
                ItemKind::Spine => Below::Playback,
                ItemKind::Portrait => Below::Faces,
                _ => Below::Nothing,
            },
            _ => Below::Nothing,
        }
    }

    /// The size of the picture, figure or model on show, in units of its own.
    pub fn content_size(&self) -> Option<Size<Pixels>> {
        let kept = match self.shown() {
            Shown::Item(item) => self.kept.iter().find(|kept| kept.item == item),
            _ => None,
        };
        kept.and_then(|kept| kept.stage.size()).or(self.measured)
    }

    /// The longer side in pixels of the file, or for a moving illustration that of one. Nothing for figures, which
    /// are drawn from small pieces.
    pub fn resolution(&self) -> Option<u32> {
        let Shown::Item(item) = self.shown() else { return None };
        match &self.kept.iter().find(|kept| kept.item == item)?.stage {
            Stage::Text { .. } => None,
            Stage::Model(model) => model.is_illustration().then_some(2048),
            stage => stage.size().map(|size| f32::from(size.width.max(size.height)) as u32),
        }
    }

    /// How high this is in a card of this width. `other` is the shape to expect before anything was read.
    pub fn card_height(&self, width: Pixels, limit: Pixels, other: Size<Pixels>) -> Pixels {
        let content = match self.options.kind {
            Some(kind) if kind.is_sound() => self.sounds.height(),
            _ => fitted_height(self.content_size().unwrap_or(other), width, limit),
        };
        content + self.below().height()
    }
}

/// The room of the controls below the picture.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Below {
    Nothing,
    /// Animations, and a bar for the time.
    Playback,
    /// The faces of a portrait.
    Faces,
}

/// How high a card is whose preview was not made yet.
pub(crate) fn expected_height(kind: Kind, picture: Pixels) -> Pixels {
    picture + Below::of(kind).height()
}

impl Below {
    fn of(kind: Kind) -> Self {
        match kind {
            Kind::Battle | Kind::Base | Kind::Dynamic => Self::Playback,
            Kind::Story => Self::Faces,
            _ => Self::Nothing,
        }
    }

    fn height(self) -> Pixels {
        match self {
            Self::Nothing => px(0.),
            Self::Playback => px(76.),
            Self::Faces => px(42.),
        }
    }
}

/// What a previewer is about to do for the page around it.
pub enum PreviewEvent {
    /// The user wants to see this Mod on its page.
    OpenMod(qaqr_core::api::arknights::ModName),
}

impl EventEmitter<PreviewEvent> for Previewer {}
