//! Pictures from disk or from a loader, decoded off the window's thread at the size they are
//! shown and kept for the next visit.

use std::{
    collections::HashMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, anyhow};
use gpui_kit::{
    App, Bounds, Corners, EntityId, Global, Hsla, IntoElement, ObjectFit, Pixels, RenderImage, RenderOnce, Styled,
    Window, canvas, fill, point, px, size,
};
use image::{DynamicImage, Frame, GenericImageView, RgbaImage, imageops::FilterType};
use parking_lot::{Condvar, Mutex};
use qaqr_core::characters::images::ImageSource;

use crate::theme::ThemeExt;

/// Decoded pictures kept in memory.
const CACHE_BYTES: usize = 320 * 1024 * 1024;
const FADE: Duration = Duration::from_millis(160);
/// Pictures are decoded at one of these widths, so resizing a window does not decode again and again.
const EDGES: [u32; 13] = [48, 64, 96, 128, 192, 256, 384, 512, 768, 1024, 1536, 2560, 4096];

/// Loaders mostly wait for a site, so more of them run at once than there are decoders.
const LOADERS: usize = 8;

type Loader = Arc<dyn Fn() -> Result<Vec<u8>> + Send + Sync>;

#[derive(Clone)]
enum Origin {
    File(Arc<Path>),
    Loader(Loader),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    source: u64,
    edge: u32,
}

enum State {
    Loading,
    Ready { image: Arc<RenderImage>, bytes: usize, since: Instant },
    Failed,
}

struct Entry {
    state: State,
    used: u64,
    waiting: Vec<EntityId>,
}

struct Pictures {
    entries: HashMap<Key, Entry>,
    clock: u64,
    bytes: usize,
    files: Arc<Queue>,
    /// Apart from the files, so that a slow site does not hold up pictures from the disk.
    loaders: Arc<Queue>,
}

impl Global for Pictures {}

struct Job {
    key: Key,
    origin: Origin,
}

#[derive(Default)]
struct Queue {
    jobs: Mutex<Vec<Job>>,
    signal: Condvar,
}

pub(crate) fn init(cx: &mut App) {
    let (files, loaders) = (Arc::new(Queue::default()), Arc::new(Queue::default()));
    let (sender, receiver) = channel();
    let decoders = thread::available_parallelism().map_or(4, |count| count.get() / 2).clamp(2, 6);
    start("picture", decoders, &files, &sender);
    start("picture-loader", LOADERS, &loaders, &sender);
    cx.set_global(Pictures { entries: HashMap::new(), clock: 0, bytes: 0, files, loaders });
    cx.spawn(async move |cx| {
        while let Ok((key, image)) = receiver.recv().await {
            cx.update(|cx| finish(key, image, cx));
        }
    })
    .detach();
}

/// Starts the threads that work through a queue.
fn start(name: &str, count: usize, queue: &Arc<Queue>, sender: &async_channel::Sender<Decoded>) {
    for index in 0..count {
        let (queue, sender) = (queue.clone(), sender.clone());
        let _ = thread::Builder::new().name(format!("{name}-{index}")).spawn(move || {
            loop {
                let job = {
                    let mut jobs = queue.jobs.lock();
                    loop {
                        // The newest request belongs to what is on the screen now.
                        if let Some(job) = jobs.pop() {
                            break job;
                        }
                        queue.signal.wait(&mut jobs);
                    }
                };
                let result = catch_unwind(AssertUnwindSafe(|| decode(&job))).unwrap_or_else(|_| Err(anyhow!("panic")));
                if let Err(error) = &result {
                    log::debug!("picture: {error:#}");
                }
                if sender.send_blocking((job.key, result.ok())).is_err() {
                    return;
                }
            }
        });
    }
}

/// Loads pictures that failed once more when they are drawn again. Call it when the user asks
/// for a page anew.
pub fn forget_failures(cx: &mut App) {
    cx.global_mut::<Pictures>().entries.retain(|_, entry| !matches!(entry.state, State::Failed));
}

type Decoded = (Key, Option<(Arc<RenderImage>, usize)>);

fn channel() -> (async_channel::Sender<Decoded>, async_channel::Receiver<Decoded>) {
    async_channel::unbounded()
}

fn finish(key: Key, image: Option<(Arc<RenderImage>, usize)>, cx: &mut App) {
    let waiting = {
        let pictures = cx.global_mut::<Pictures>();
        let Some(entry) = pictures.entries.get_mut(&key) else { return };
        entry.state = match image {
            Some((image, bytes)) => {
                pictures.bytes += bytes;
                State::Ready { image, bytes, since: Instant::now() }
            }
            None => State::Failed,
        };
        let waiting = std::mem::take(&mut entry.waiting);
        pictures.trim();
        waiting
    };
    for view in waiting {
        cx.notify(view);
    }
}

impl Pictures {
    fn trim(&mut self) {
        if self.bytes <= CACHE_BYTES {
            return;
        }
        let mut ready: Vec<(u64, Key)> = self
            .entries
            .iter()
            .filter(|(_, entry)| matches!(entry.state, State::Ready { .. }))
            .map(|(key, entry)| (entry.used, *key))
            .collect();
        ready.sort_unstable_by_key(|item| item.0);
        for (_, key) in ready {
            if self.bytes <= CACHE_BYTES * 3 / 4 {
                break;
            }
            if let Some(Entry { state: State::Ready { bytes, .. }, .. }) = self.entries.remove(&key) {
                self.bytes -= bytes;
            }
        }
    }
}

fn read(origin: &Origin) -> Result<Vec<u8>> {
    match origin {
        Origin::File(path) => fs::read(path).with_context(|| path.display().to_string()),
        Origin::Loader(loader) => loader(),
    }
}

fn decode(job: &Job) -> Result<(Arc<RenderImage>, usize)> {
    let image = image::load_from_memory(&read(&job.origin)?)?;
    let image = shrink(image, job.key.edge);
    let bytes = image.len();
    Ok((render_image(image), bytes))
}

/// Reduces a picture so that its shorter edge still covers `edge` pixels.
fn shrink(image: DynamicImage, edge: u32) -> RgbaImage {
    let (width, height) = image.dimensions();
    let scale = f64::from(edge) / f64::from(width.min(height).max(1));
    if scale >= 1. {
        return image.into_rgba8();
    }
    let target = |length: u32| ((f64::from(length) * scale).round() as u32).max(1);
    let (target_width, target_height) = (target(width), target(height));
    // A box filter does the bulk of a large reduction, a better one the last step.
    let image = if scale < 0.4 { image.thumbnail_exact(target_width * 2, target_height * 2) } else { image };
    image.resize_exact(target_width, target_height, FilterType::CatmullRom).into_rgba8()
}

/// Hands pixels to GPUI, which wants them as BGRA.
pub fn render_image(mut image: RgbaImage) -> Arc<RenderImage> {
    for pixel in image.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new([Frame::new(image)]))
}

/// A picture that fills the element it is put into.
///
/// ```ignore
/// div().size(px(96.)).child(Picture::file(path).rounded(radius::CARD))
/// ```
#[derive(IntoElement)]
pub struct Picture {
    origin: Option<Origin>,
    source: u64,
    fit: ObjectFit,
    corners: Corners<Pixels>,
    focus: (f32, f32),
    grayscale: bool,
    edge_only: bool,
}

impl Picture {
    fn new(origin: Option<Origin>, source: u64) -> Self {
        Self {
            origin,
            source,
            fit: ObjectFit::Cover,
            corners: Corners::default(),
            focus: (0.5, 0.5),
            grayscale: false,
            edge_only: false,
        }
    }

    /// A file. A changed file is read again.
    pub fn file(path: impl Into<PathBuf>) -> Self {
        let path: PathBuf = path.into();
        let mut hasher = DefaultHasher::new();
        path.hash(&mut hasher);
        if let Ok(metadata) = fs::metadata(&path) {
            metadata.len().hash(&mut hasher);
            if let Some(modified) = metadata.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()) {
                modified.as_nanos().hash(&mut hasher);
            }
        }
        Self::new(Some(Origin::File(path.into())), hasher.finish())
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
        let mut hasher = DefaultHasher::new();
        key.hash(&mut hasher);
        Self::new(Some(Origin::Loader(Arc::new(load))), hasher.finish())
    }

    /// A cover or preview as core names it. A remote one is downloaded once.
    pub fn source(source: &ImageSource) -> Self {
        let kept = source.clone();
        Self::loaded(source, move || kept.load())
    }

    /// Shows the whole picture instead of filling the element.
    pub fn contain(mut self) -> Self {
        self.fit = ObjectFit::Contain;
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
    /// True once some size of it is decoded, so whatever stood in for it can go.
    pub fn is_ready(&self, cx: &App) -> bool {
        let entries = &cx.global::<Pictures>().entries;
        EDGES.iter().any(|edge| {
            let entry = entries.get(&Key { source: self.source, edge: *edge });
            entry.is_some_and(|entry| matches!(entry.state, State::Ready { .. }))
        })
    }
    /// No placeholder: nothing is drawn until the picture is there.
    pub fn bare(mut self) -> Self {
        self.edge_only = true;
        self
    }
}

impl RenderOnce for Picture {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| self.paint(bounds, window, cx),
        )
        .size_full()
    }
}

impl Picture {
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let shown = self.origin.as_ref().and_then(|origin| self.request(origin, bounds, window, cx));
        let progress = shown.as_ref().map_or(0., |(_, since)| since.elapsed().as_secs_f32() / FADE.as_secs_f32());
        if progress < 1. && !self.edge_only {
            let placeholder = cx.tokens().placeholder();
            window.paint_quad(fill(bounds, placeholder).corner_radii(self.corners));
        }
        let Some((image, _)) = shown else { return };
        let pixels = image.size(0);
        let image_size = size(px(pixels.width.0 as f32), px(pixels.height.0 as f32));
        let ratio = |fit: fn(f32, f32) -> f32| fit(bounds.size.width / image_size.width, bounds.size.height / image_size.height);
        let scale = match self.fit {
            ObjectFit::Contain => ratio(f32::min),
            _ => ratio(f32::max),
        };
        let drawn = size(image_size.width * scale, image_size.height * scale);
        let origin = bounds.origin
            + point(
                (bounds.size.width - drawn.width) * self.focus.0,
                (bounds.size.height - drawn.height) * self.focus.1,
            );
        let drawn = Bounds::new(origin, drawn);
        let visible = if matches!(self.fit, ObjectFit::Contain) { drawn } else { bounds };
        let _ = window.paint_image(visible, drawn, self.corners, image, 0, self.grayscale);
        if progress < 1. {
            // The surface color fades out over the picture, which looks like the picture fading in.
            let mut veil: Hsla = cx.tokens().surface2;
            veil.a = 1. - progress.clamp(0., 1.);
            window.paint_quad(fill(visible, veil).corner_radii(self.corners));
            window.request_animation_frame();
        }
    }

    fn request(
        &self,
        origin: &Origin,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(Arc<RenderImage>, Instant)> {
        let scale = window.scale_factor();
        let needed = f32::from(bounds.size.width.max(bounds.size.height)) * scale;
        let edge = EDGES.into_iter().find(|edge| *edge as f32 >= needed * 0.92).unwrap_or(EDGES[EDGES.len() - 1]);
        let key = Key { source: self.source, edge };
        let view = window.current_view();
        let pictures = cx.global_mut::<Pictures>();
        pictures.clock += 1;
        let clock = pictures.clock;
        if let Some(entry) = pictures.entries.get_mut(&key) {
            entry.used = clock;
            match &entry.state {
                State::Ready { image, since, .. } => return Some((image.clone(), *since)),
                State::Failed => return None,
                State::Loading => {
                    if !entry.waiting.contains(&view) {
                        entry.waiting.push(view);
                    }
                }
            }
        } else {
            pictures.entries.insert(key, Entry { state: State::Loading, used: clock, waiting: vec![view] });
            let queue = match origin {
                Origin::File(_) => &pictures.files,
                Origin::Loader(_) => &pictures.loaders,
            };
            queue.jobs.lock().push(Job { key, origin: origin.clone() });
            queue.signal.notify_one();
        }
        // Another size serves until this one is decoded.
        EDGES.into_iter().rev().find_map(|edge| match &pictures.entries.get(&Key { source: self.source, edge })?.state {
            State::Ready { image, since, .. } => Some((image.clone(), *since)),
            _ => None,
        })
    }
}
