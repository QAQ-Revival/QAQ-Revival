//! Small pictures of parts and things for lists. The tools draw them one after another behind
//! everything the user looks at, and one that left the screen is not drawn any more.

use std::{collections::HashMap, rc::Rc};

use qaqr_core::{
    api::{
        arknights::ModName,
        arknights_preview::{PreviewSource, arknights_preview_still, arknights_subject_cover},
        characters::ImageSource,
    },
    games::arknights::view::{
        items::{Item, item_key},
        parts::{Kind, Part},
        stories::Cover,
    },
    task,
};
use qaqr_ui::prelude::*;

use crate::library::ArknightsLibrary;

/// Requests that run at the same time. The tools answer them one by one.
const RUNNING: usize = 4;
/// Pictures remembered, so that a row that comes back shows its own at once.
const REMEMBERED: usize = 3000;

/// What a small picture shows.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    /// A part as a Mod or the game has it.
    Part { source: PreviewSource, part: String, enhanced: bool },
    /// The cover of a Mod for a thing it changes, or for the story that shows it.
    Mod { owner: ModName, key: String, story: Option<String> },
}

impl Subject {
    /// The part as it looks now: in the Mod that holds it, else in the game.
    pub fn of_part(part: &Part, original: &PreviewSource, enhanced: bool) -> Option<Self> {
        let owner =
            part.effective().or(part.versions.first().filter(|_| part.blocked)).map(|version| version.owner().clone());
        // A sound has no picture, and asking for one would open every bundle of a long list.
        let has_picture = !part.kind.is_sound() && !part.blocked;
        let source = owner.map_or_else(|| original.clone(), mod_source);
        has_picture.then(|| Self::Part { source, part: part.key.clone(), enhanced })
    }

    pub fn of_cover(cover: &Cover, story: Option<&str>) -> Option<Self> {
        match cover {
            Cover::None => None,
            Cover::Mod { owner, key } => {
                Some(Self::Mod { owner: owner.clone(), key: key.clone(), story: story.map(str::to_owned) })
            }
            Cover::Game(part) => {
                let bundle = part.split("::").next().unwrap_or_default().to_owned();
                Some(Self::Part {
                    source: PreviewSource::Bundle { bundle, effective: false },
                    part: part.clone(),
                    enhanced: true,
                })
            }
        }
    }

    /// A thing as the game shows it now.
    pub fn of_item(item: &Item) -> Option<Self> {
        if Kind::Item(item.section).is_sound() {
            return None;
        }
        let gives = item.mods.iter().find(|entry| {
            let mut parts = entry.bundles.iter().filter(|part| part.bundle == item.key).peekable();
            entry.enabled && (parts.peek().is_none() || parts.any(|part| part.enabled))
        });
        let is_loose = item.key.starts_with('?');
        let owner = gives.or(item.mods.first().filter(|_| is_loose));
        let owner = owner.map(|entry| ModName::new(&entry.character_name, &entry.mod_name));
        if is_loose {
            return Some(Self::Mod { owner: owner?, key: item.key.clone(), story: None });
        }
        let bundle = item_key(&item.id).unwrap_or(&item.key).to_owned();
        let source = owner.map_or(PreviewSource::Bundle { bundle, effective: false }, mod_source);
        Some(Self::Part { source, part: item.key.clone(), enhanced: true })
    }

    fn read(&self, cancel: &task::CancelToken) -> qaqr_core::error::Result<Option<ImageSource>> {
        match self {
            Self::Part { source, part, .. } => arknights_preview_still(source, part, cancel),
            Self::Mod { owner, key, story } => {
                arknights_subject_cover(&owner.character_name, &owner.mod_name, key, story.as_deref())
            }
        }
    }
}

pub fn mod_source(owner: ModName) -> PreviewSource {
    PreviewSource::Mod { character_name: owner.character_name, mod_name: owner.mod_name }
}

struct Known {
    image: Option<ImageSource>,
    /// The state of the library it was read in.
    revision: u64,
    used: u64,
}

struct Thumbs {
    known: HashMap<Rc<Subject>, Known>,
    clock: u64,
    /// Holds a token for each request that runs.
    running: (async_channel::Sender<()>, async_channel::Receiver<()>),
}

impl Global for Thumbs {}

impl Thumbs {
    fn of(cx: &mut App) -> &mut Self {
        if !cx.has_global::<Self>() {
            cx.set_global(Self { known: HashMap::new(), clock: 0, running: async_channel::bounded(RUNNING) });
        }
        cx.global_mut::<Self>()
    }

    fn look_up(&mut self, subject: &Rc<Subject>) -> Option<(Option<ImageSource>, u64)> {
        self.clock += 1;
        let known = self.known.get_mut(subject)?;
        known.used = self.clock;
        Some((known.image.clone(), known.revision))
    }

    fn keep(&mut self, subject: Rc<Subject>, image: Option<ImageSource>, revision: u64) {
        self.clock += 1;
        self.known.insert(subject, Known { image, revision, used: self.clock });
        if self.known.len() > REMEMBERED {
            let old = self.clock.saturating_sub(REMEMBERED as u64 * 3 / 4);
            self.known.retain(|_, known| known.used > old);
        }
    }
}

/// One picture that is on the screen. It is asked for while this exists.
struct Shown {
    subject: Rc<Subject>,
    image: Option<ImageSource>,
    revision: u64,
    request: Option<(task::CancelToken, Task<()>)>,
}

impl Shown {
    fn new(subject: Rc<Subject>, revision: u64, cx: &mut Context<Self>) -> Self {
        let known = Thumbs::of(cx).look_up(&subject);
        let mut this = Self { subject, image: None, revision, request: None };
        let is_current = known.as_ref().is_some_and(|known| known.1 == revision);
        this.image = known.and_then(|known| known.0);
        if !is_current {
            this.ask(cx);
        }
        this
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        self.cancel();
        let token = task::CancelToken::new();
        let (subject, revision, stop) = (self.subject.clone(), self.revision, token.clone());
        let slots = Thumbs::of(cx).running.clone();
        let request = cx.spawn(async move |this, cx| {
            if slots.0.send(()).await.is_err() {
                return;
            }
            let found = if stop.is_canceled() {
                Err(anyhow::Error::msg("the row left the screen"))
            } else {
                let (wanted, stop) = (Subject::clone(&subject), stop.clone());
                task::attempt(move || wanted.read(&stop)).await
            };
            let _ = slots.1.try_recv();
            let image = match found {
                Ok(image) => image,
                Err(error) => {
                    log::debug!("small picture: {error:#}");
                    return;
                }
            };
            cx.update(|cx| Thumbs::of(cx).keep(subject, image.clone(), revision));
            let _ = this.update(cx, |this, cx| {
                if this.image != image {
                    this.image = image;
                    cx.notify();
                }
            });
        });
        self.request = Some((token, request));
    }

    /// The work that waits for the answer goes on, so that its place in the queue is given back.
    fn cancel(&mut self) {
        if let Some((token, request)) = self.request.take() {
            token.cancel();
            request.detach();
        }
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// The small picture of a thing, or an icon for one that has none. It fills its parent.
#[derive(IntoElement)]
pub struct Thumb {
    subject: Option<Rc<Subject>>,
    empty: Lucide,
    corner: Pixels,
    icon_size: Pixels,
    focus: (f32, f32),
}

impl Thumb {
    pub fn new(subject: Option<Subject>, empty: Lucide) -> Self {
        Self { subject: subject.map(Rc::new), empty, corner: radius::CONTROL, icon_size: px(18.), focus: (0.5, 0.2) }
    }
    pub fn corner(mut self, corner: Pixels) -> Self {
        self.corner = corner;
        self
    }
    pub fn icon_size(mut self, size: Pixels) -> Self {
        self.icon_size = size;
        self
    }
    /// Which part stays visible, from 0 to 1 on each axis.
    pub fn focus(mut self, x: f32, y: f32) -> Self {
        self.focus = (x, y);
        self
    }
}

impl RenderOnce for Thumb {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let revision = ArknightsLibrary::global(cx).read(cx).revision();
        let image = self.subject.and_then(|subject| {
            let id = ElementId::from(SharedString::from(format!("thumb {:x}", hash_of(&subject))));
            let wanted = subject.clone();
            let shown = window.use_keyed_state(id, cx, |_, cx| Shown::new(wanted, revision, cx));
            if shown.read(cx).revision != revision {
                shown.as_mut(cx).revision = revision;
                shown.update(cx, |shown, cx| shown.ask(cx));
            }
            shown.read(cx).image.clone()
        });
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(self.corner)
            .bg(tokens.placeholder())
            .when(image.is_none(), |thumb| {
                thumb.flex().items_center().justify_center().child(icon(
                    self.empty,
                    self.icon_size,
                    tokens.fg3.opacity(0.7),
                ))
            })
            .when_some(image, |thumb, image| {
                thumb.child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(Picture::source(&image).rounded(self.corner).focus(self.focus.0, self.focus.1).bare()),
                )
            })
    }
}

fn hash_of(subject: &Subject) -> u64 {
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};
    let mut hasher = DefaultHasher::new();
    subject.hash(&mut hasher);
    hasher.finish()
}

/// What stands for a part without a picture.
pub fn part_icon(kind: Kind) -> Lucide {
    match kind {
        Kind::Illustration | Kind::Cg | Kind::Background => Lucide::Image,
        Kind::Dynamic => Lucide::Sparkles,
        Kind::Battle | Kind::Base => Lucide::PersonStanding,
        Kind::Story => Lucide::MessageSquareText,
        kind if kind.is_sound() => Lucide::Music2,
        _ => Lucide::Layers,
    }
}
