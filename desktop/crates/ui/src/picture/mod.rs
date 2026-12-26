//! Pictures from disk or from a loader, decoded off the window's thread at the size they are
//! shown and kept for the next visit.

mod cache;
mod codec;
mod decode;

use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Result;
use gpui_kit::{
    App, Bounds, Corners, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, TransformationMatrix, Window, canvas, div, fill,
    point, prelude::FluentBuilder, px, size, white,
};
use qaqr_core::{characters::images::ImageSource, t};

pub(crate) use cache::prepare;
pub use cache::{PictureState, forget_failures};
pub use decode::{open, render_image};

use crate::{
    icon::{Lucide, icon},
    motion::ease_out,
    surface::Surface,
    theme::{ThemeExt, text},
    viewer::ViewTransform,
};
use cache::{EDGES, Key, Origin, Pictures, Shown};

const FADE: Duration = Duration::from_millis(160);
/// From one picture to another in the same place.
const EXCHANGE: Duration = Duration::from_millis(240);
/// Pictures farther than this outside of what can be seen are not asked for.
const NEAR: Pixels = px(400.);

/// How a picture is decoded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Look {
    blurred: bool,
    /// Quarter turns clockwise.
    turns: u8,
    moving: bool,
}

/// A picture that fills the element it is put into.
///
/// ```ignore
/// div().size(px(96.)).child(Picture::file(path).rounded(radius::CARD))
/// ```
#[derive(Clone, IntoElement)]
pub struct Picture {
    origin: Option<Origin>,
    source: u64,
    look: Look,
    /// Shown whole instead of filling its place.
    whole: bool,
    stretched: bool,
    corners: Corners<Pixels>,
    focus: (f32, f32),
    grayscale: bool,
    bare: bool,
    view: ViewTransform,
    exchange: Option<ElementId>,
}

fn hash(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

impl Picture {
    fn new(origin: Option<Origin>, source: u64) -> Self {
        Self {
            origin,
            source,
            look: Look::default(),
            whole: false,
            stretched: false,
            corners: Corners::default(),
            focus: (0.5, 0.5),
            grayscale: false,
            bare: false,
            view: ViewTransform::default(),
            exchange: None,
        }
    }

    /// A file. A changed file is read again.
    pub fn file(path: impl Into<PathBuf>) -> Self {
        let path: PathBuf = path.into();
        let source = hash((&path, cache::stamp(&path)));
        Self::new(Some(Origin::File(path.into())), source)
    }

    /// A file that may be missing.
    pub fn maybe(path: Option<impl Into<PathBuf>>) -> Self {
        match path {
            Some(path) => Self::file(path),
            None => Self::new(None, 0),
        }
    }

    /// Bytes from anywhere. `load` runs on a worker, once per `key`.
    pub fn loaded(key: impl Hash, load: impl Fn() -> Result<Vec<u8>> + Send + Sync + 'static) -> Self {
        Self::new(Some(Origin::Loader(Arc::new(load))), hash(key))
    }

    /// Bytes from elsewhere that are kept in a file. `load` runs on a worker, and only while the
    /// file does not exist.
    pub fn cached(file: impl Into<PathBuf>, load: impl Fn() -> Result<Vec<u8>> + Send + Sync + 'static) -> Self {
        let file: PathBuf = file.into();
        let source = hash(("cached", &file));
        if cache::stamp(&file).is_some() {
            return Self::new(Some(Origin::File(file.into())), source);
        }
        let fetch = move || {
            if let Ok(bytes) = fs::read(&file) {
                return Ok(bytes);
            }
            let bytes = load()?;
            // A picture that cannot be kept can still be shown.
            if let Err(error) = keep(&file, &bytes) {
                log::warn!("{} was not kept: {error}", file.display());
            }
            Ok(bytes)
        };
        Self::new(Some(Origin::Loader(Arc::new(fetch))), source)
    }

    /// A cover or preview as core names it. A remote one is downloaded once.
    pub fn source(source: &ImageSource) -> Self {
        // Core already supplied the file version. Keep it in the key without another stat,
        // and keep local cards out of the queue that may be waiting on the network.
        if let ImageSource::File { path, .. } = source {
            return Self::new(Some(Origin::File(Arc::from(path.as_path()))), hash(source));
        }
        let kept = source.clone();
        Self::loaded(source, move || kept.load())
    }

    /// Shows the whole picture instead of filling the element.
    pub fn contain(mut self) -> Self {
        self.whole = true;
        self
    }
    /// Fills the element with the whole picture, whatever that does to its proportions.
    pub fn stretch(mut self) -> Self {
        self.stretched = true;
        self
    }
    pub fn rounded(mut self, radius: Pixels) -> Self {
        self.corners = Corners::all(radius);
        self
    }
    pub fn corners(mut self, corners: Corners<Pixels>) -> Self {
        self.corners = corners;
        self
    }
    /// Which part stays visible when the picture is cropped, from 0 to 1 on each axis.
    pub fn focus(mut self, x: f32, y: f32) -> Self {
        self.focus = (x.clamp(0., 1.), y.clamp(0., 1.));
        self
    }
    pub fn grayscale(mut self, grayscale: bool) -> Self {
        self.grayscale = grayscale;
        self
    }
    /// No placeholder: nothing is drawn until the picture is there.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }
    /// Plays a GIF, WebP or PNG that moves. Without it the first frame is shown.
    pub fn animated(mut self, animated: bool) -> Self {
        self.look.moving = animated;
        self
    }
    /// Shows only its colours. See [`Veil`] for one that is uncovered with a click.
    pub fn blurred(mut self, blurred: bool) -> Self {
        self.look.blurred = blurred;
        self
    }
    /// Quarter turns clockwise.
    pub fn turned(mut self, turns: u8) -> Self {
        self.look.turns = turns % 4;
        self
    }
    /// Fades from one picture to the next when the source changes. `id` names the place.
    pub fn exchange(mut self, id: impl Into<ElementId>) -> Self {
        self.exchange = Some(id.into());
        self
    }
    /// Draws it zoomed and moved.
    pub fn viewed(mut self, view: ViewTransform) -> Self {
        self.view = view;
        self
    }

    /// Whether it is there. Asking does not load it; a view that draws it is drawn again when
    /// the answer changes.
    pub fn state(&self, cx: &App) -> PictureState {
        match self.origin {
            Some(_) => cache::state(self.source, self.look, cx),
            None => PictureState::Failed,
        }
    }

    /// True once some size of it is decoded, so whatever stood in for it can go.
    pub fn is_ready(&self, cx: &App) -> bool {
        self.state(cx) == PictureState::Ready
    }

    /// Width and height of the original, once it is there.
    pub fn size(&self, cx: &App) -> Option<(f32, f32)> {
        let (width, height) = cache::find(self.source, self.look, cx)?.natural;
        Some((width as f32, height as f32))
    }
}

/// Writes a file so that nobody sees it half written.
fn keep(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut part = file.as_os_str().to_owned();
    part.push(format!(".{:x}.part", hash(std::thread::current().id())));
    fs::write(&part, bytes)?;
    fs::rename(&part, file).inspect_err(|_| drop(fs::remove_file(&part)))
}

/// Makes pictures ready that will probably be shown next, after all that are asked for now.
/// `extent` is the longer side they will have.
pub fn prefetch(pictures: impl IntoIterator<Item = Picture>, extent: Pixels, window: &Window, cx: &mut App) {
    let edge = edge(f32::from(extent) * window.scale_factor());
    let cache = cx.global_mut::<Pictures>();
    for picture in pictures {
        if let Some(origin) = &picture.origin {
            cache.request(Key { source: picture.source, look: picture.look, edge }, origin, None);
        }
    }
}

fn edge(needed: f32) -> u32 {
    EDGES.into_iter().find(|edge| *edge as f32 >= needed * 0.92).unwrap_or(EDGES[EDGES.len() - 1])
}

/// Two pictures in one place, the newer one coming.
struct Exchange {
    shown: Picture,
    next: Option<(u64, Option<Instant>)>,
}

impl RenderOnce for Picture {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(id) = self.exchange.take() else { return self.element().into_any_element() };
        let state = window.use_keyed_state(id, cx, |_, _| Exchange { shown: self.clone(), next: None });
        let arrived = self.state(cx) != PictureState::Loading;
        let (old, progress) = state.update(cx, |state, _| {
            let settled = state.shown.source == self.source;
            let since = match state.next {
                Some((source, since)) if source == self.source => since,
                _ => None,
            };
            let since = since.or_else(|| arrived.then(Instant::now));
            let progress = since.map_or(0., |since| since.elapsed().as_secs_f32() / EXCHANGE.as_secs_f32());
            if settled || progress >= 1. {
                *state = Exchange { shown: self.clone(), next: None };
                return (None, 1.);
            }
            state.next = Some((self.source, since));
            (Some(state.shown.clone()), ease_out(progress))
        });
        let Some(old) = old else { return self.element().into_any_element() };
        if arrived {
            window.request_animation_frame();
        }
        // The old one leaves in the second half, so that the ground does not shine through.
        div()
            .relative()
            .size_full()
            .child(div().absolute().inset_0().opacity((2. - progress * 2.).min(1.)).child(old.element()))
            .child(div().absolute().inset_0().opacity(progress).child(self.bare().element()))
            .into_any_element()
    }
}

impl Picture {
    fn element(self) -> impl IntoElement {
        canvas(|_, _, _| (), move |bounds, (), window, cx| self.paint(bounds, window, cx)).size_full()
    }

    pub(crate) fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let bounds = self.view.apply(bounds);
        let visible = window.content_mask().bounds;
        if !visible.dilate(NEAR).intersects(&bounds) {
            return;
        }
        let on_screen = visible.intersects(&bounds);
        let shown = self.origin.as_ref().and_then(|origin| self.request(origin, bounds, window, cx, on_screen));
        // Nearby cards may decode ahead but need neither an atlas upload nor an animation frame.
        if !on_screen {
            return;
        }
        let progress = shown.as_ref().map_or(0., |(_, shown)| shown.since.elapsed().as_secs_f32() / FADE.as_secs_f32());
        if progress < 1. && !self.bare {
            let placeholder = cx.tokens().placeholder();
            window.paint_quad(fill(bounds, placeholder).corner_radii(self.corners));
        }
        let Some((key, Shown { image, ends, since, .. })) = shown else {
            if !self.bare && self.origin.is_some() && self.state(cx) == PictureState::Failed {
                self.paint_missing(bounds, window, cx);
            }
            return;
        };
        let mut frame = 0;
        if !ends.is_empty() && visible.intersects(&bounds) {
            let (index, left) = decode::frame_at(&ends, since.elapsed());
            frame = index;
            cache::wake(key, window.current_view(), left, cx);
        }
        let pixels = image.size(frame);
        let image_size = size(px(pixels.width.0 as f32), px(pixels.height.0 as f32));
        let ratio = |fit: fn(f32, f32) -> f32| {
            fit(bounds.size.width / image_size.width, bounds.size.height / image_size.height)
        };
        let scale = if self.whole { ratio(f32::min) } else { ratio(f32::max) };
        let drawn = size(image_size.width * scale, image_size.height * scale);
        let origin = bounds.origin
            + point(
                (bounds.size.width - drawn.width) * self.focus.0,
                (bounds.size.height - drawn.height) * self.focus.1,
            );
        let drawn = if self.stretched { bounds } else { Bounds::new(origin, drawn) };
        let shape = if self.whole { drawn } else { bounds };
        let _ = window.paint_image(shape, drawn, self.corners, image, frame, self.grayscale);
        if progress < 1. && !self.bare {
            // The surface color fades out over the picture, which looks like the picture fading in.
            let mut veil: Hsla = cx.tokens().surface2;
            veil.a = 1. - progress.clamp(0., 1.);
            window.paint_quad(fill(shape, veil).corner_radii(self.corners));
            window.request_animation_frame();
        }
    }

    /// A small mark where a picture could not be loaded.
    fn paint_missing(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let shorter = bounds.size.width.min(bounds.size.height);
        if shorter < px(32.) {
            return;
        }
        let side = (shorter * 0.3).clamp(px(16.), px(28.));
        let place = Bounds::centered_at(bounds.center(), size(side, side));
        let color = cx.tokens().fg3.opacity(0.7);
        let _ = window.paint_svg(place, Lucide::ImageOff.path(), None, TransformationMatrix::default(), color, cx);
    }

    fn request(
        &self,
        origin: &Origin,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
        on_screen: bool,
    ) -> Option<(Key, Shown)> {
        let (width, height) = (bounds.size.width, bounds.size.height);
        // The shorter edge of a picture that is shown whole never exceeds that of its place.
        let needed = if self.whole { width.min(height) } else { width.max(height) };
        let edge = if self.look.blurred { EDGES[0] } else { edge(f32::from(needed) * window.scale_factor()) };
        let key = Key { source: self.source, look: self.look, edge };
        cx.global_mut::<Pictures>().request(key, origin, on_screen.then(|| window.current_view()))
    }
}

/// A picture that shows only its colours until it is clicked.
#[derive(IntoElement)]
pub struct Veil {
    id: ElementId,
    picture: Picture,
    hidden: bool,
    label: Option<SharedString>,
}

impl Veil {
    /// With `hidden` false it is an ordinary picture.
    pub fn new(id: impl Into<ElementId>, picture: Picture, hidden: bool) -> Self {
        Self { id: id.into(), picture, hidden, label: None }
    }
    /// Why it is hidden.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl RenderOnce for Veil {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let named = |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        // Another picture in this place is hidden again.
        let uncovered = window.use_keyed_state(named("uncovered"), cx, |_, _| None::<u64>);
        let source = self.picture.source;
        let covered = self.hidden && *uncovered.read(cx) != Some(source);
        let picture = self.picture.blurred(covered);
        div().id(self.id.clone()).relative().size_full().child(picture).when(covered, |veil| {
            veil.cursor_pointer()
                .child(
                    div().absolute().inset_0().flex().items_center().justify_center().child(
                        div()
                            .h(px(30.))
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .rounded_full()
                            .plate(&tokens)
                            .text_size(text::SMALL)
                            .text_color(white())
                            .child(icon(Lucide::EyeOff, px(14.), white()))
                            .child(self.label.unwrap_or_else(|| t!("desktop.picture.show").into())),
                    ),
                )
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    uncovered.update(cx, |uncovered, cx| {
                        *uncovered = Some(source);
                        cx.notify();
                    });
                })
        })
    }
}
