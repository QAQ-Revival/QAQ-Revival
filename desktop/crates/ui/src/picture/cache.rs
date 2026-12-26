//! Decoded pictures, and the threads that make them.

use std::{
    collections::HashMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::{Arc, OnceLock},
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, anyhow};
use gpui_kit::{App, EntityId, Global, RenderImage};
use parking_lot::{Condvar, Mutex};

use super::{
    Look,
    decode::{Decoded, decode},
};

/// Decoded pictures kept in memory.
const CACHE_BYTES: usize = 320 * 1024 * 1024;
/// Pictures are decoded at one of these widths, so resizing a window does not decode again and again.
pub(super) const EDGES: [u32; 13] = [48, 64, 96, 128, 192, 256, 384, 512, 768, 1024, 1536, 2560, 4096];
/// Loaders mostly wait for a site, so more of them run at once than there are decoders.
const LOADERS: usize = 8;
/// How long it is believed that a file did not change. Every picture on the screen asks for its
/// file in every frame.
const FRESH: Duration = Duration::from_secs(2);

type Loader = Arc<dyn Fn() -> Result<Vec<u8>> + Send + Sync>;

#[derive(Clone)]
pub(super) enum Origin {
    File(Arc<Path>),
    Loader(Loader),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Key {
    pub source: u64,
    pub look: Look,
    pub edge: u32,
}

/// A picture that can be drawn.
#[derive(Clone)]
pub(super) struct Shown {
    pub image: Arc<RenderImage>,
    pub natural: (u32, u32),
    pub ends: Arc<[Duration]>,
    pub since: Instant,
}

enum State {
    Loading,
    Ready { shown: Shown, bytes: usize },
    Failed,
}

struct Entry {
    state: State,
    used: u64,
    waiting: Vec<EntityId>,
    /// When the next frame of an animation is drawn.
    due: Option<Instant>,
}

impl Entry {
    fn wait(&mut self, view: Option<EntityId>) {
        if let Some(view) = view.filter(|view| !self.waiting.contains(view)) {
            self.waiting.push(view);
        }
    }
}

pub(super) struct Pictures {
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

/// What is known about a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureState {
    /// Not asked for yet, or on its way.
    Loading,
    Ready,
    Failed,
}

/// The queues and their worker threads need no GPUI state.
pub(crate) fn prepare() -> impl FnOnce(&mut App) + Send {
    let (files, loaders) = (Arc::new(Queue::default()), Arc::new(Queue::default()));
    let (sender, receiver) = async_channel::unbounded();
    let decoders = thread::available_parallelism().map_or(4, |count| count.get() / 2).clamp(2, 8);
    start("picture", decoders, &files, &sender);
    start("picture-loader", LOADERS, &loaders, &sender);
    move |cx| {
        cx.set_global(Pictures { entries: HashMap::new(), clock: 0, bytes: 0, files, loaders });
        cx.spawn(async move |cx| {
            while let Ok((key, decoded)) = receiver.recv().await {
                cx.update(|cx| finish(key, decoded, cx));
            }
        })
        .detach();
    }
}

type Finished = (Key, Option<Decoded>);

/// Starts the threads that work through a queue.
fn start(name: &str, count: usize, queue: &Arc<Queue>, sender: &async_channel::Sender<Finished>) {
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
                let work = || decode(&read(&job.origin)?, job.key.edge, job.key.look);
                let result = catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(anyhow!("panic")));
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

fn read(origin: &Origin) -> Result<Vec<u8>> {
    match origin {
        Origin::File(path) => fs::read(path).with_context(|| path.display().to_string()),
        Origin::Loader(loader) => loader(),
    }
}

/// Loads pictures that failed once more when they are drawn again. Call it when the user asks
/// for a page anew.
pub fn forget_failures(cx: &mut App) {
    cx.global_mut::<Pictures>().entries.retain(|_, entry| !matches!(entry.state, State::Failed));
}

fn finish(key: Key, decoded: Option<Decoded>, cx: &mut App) {
    let waiting = {
        let pictures = cx.global_mut::<Pictures>();
        let Some(entry) = pictures.entries.get_mut(&key) else { return };
        entry.state = match decoded {
            Some(Decoded { image, bytes, natural, ends }) => {
                pictures.bytes += bytes;
                State::Ready { shown: Shown { image, natural, ends, since: Instant::now() }, bytes }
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

/// Draws the views again that show this animation when its next frame is due.
pub(super) fn wake(key: Key, view: EntityId, after: Duration, cx: &mut App) {
    let Some(entry) = cx.global_mut::<Pictures>().entries.get_mut(&key) else { return };
    entry.wait(Some(view));
    if entry.due.is_some() {
        return;
    }
    entry.due = Some(Instant::now() + after);
    let timer = cx.background_executor().timer(after);
    cx.spawn(async move |cx| {
        timer.await;
        cx.update(|cx| {
            let Some(entry) = cx.global_mut::<Pictures>().entries.get_mut(&key) else { return };
            entry.due = None;
            for view in std::mem::take(&mut entry.waiting) {
                cx.notify(view);
            }
        });
    })
    .detach();
}

/// A picture that is ready, at any size.
pub(super) fn find(source: u64, look: Look, cx: &App) -> Option<Shown> {
    let pictures = cx.try_global::<Pictures>()?;
    EDGES.into_iter().rev().find_map(|edge| pictures.ready(&Key { source, look, edge }).cloned())
}

pub(super) fn state(source: u64, look: Look, cx: &App) -> PictureState {
    if find(source, look, cx).is_some() {
        return PictureState::Ready;
    }
    let entries = &cx.global::<Pictures>().entries;
    let failed = |edge| {
        entries.get(&Key { source, look, edge }).is_some_and(|entry| matches!(entry.state, State::Failed))
    };
    if EDGES.into_iter().any(failed) { PictureState::Failed } else { PictureState::Loading }
}

impl Pictures {
    fn ready(&self, key: &Key) -> Option<&Shown> {
        match &self.entries.get(key)?.state {
            State::Ready { shown, .. } => Some(shown),
            _ => None,
        }
    }

    /// A detail view and its card can share one decoded picture and one GPU tile.
    /// Prefer an existing size, or wait for a larger one already being decoded.
    fn suitable(&self, requested: Key) -> Key {
        if self.entries.contains_key(&requested) {
            return requested;
        }
        let mut pending = None;
        for edge in EDGES {
            let key = Key { edge, ..requested };
            let Some(entry) = self.entries.get(&key) else { continue };
            match &entry.state {
                State::Ready { shown, .. } => {
                    // A still decoded at its native size cannot improve at a higher edge.
                    let full = shown.ends.is_empty() && shown.natural.0.min(shown.natural.1) <= edge;
                    if edge > requested.edge || full {
                        return key;
                    }
                }
                State::Loading if edge > requested.edge && pending.is_none() => pending = Some(key),
                _ => {}
            }
        }
        pending.unwrap_or(requested)
    }

    /// The picture at this size, or at another one until it is decoded. `view` is drawn again
    /// when it is there; without one it is only made ready, after everything else.
    pub fn request(&mut self, key: Key, origin: &Origin, view: Option<EntityId>) -> Option<(Key, Shown)> {
        self.clock += 1;
        let key = self.suitable(key);
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.used = self.clock;
            match &entry.state {
                State::Ready { shown, .. } => return Some((key, shown.clone())),
                State::Failed => {}
                State::Loading => {
                    // It was only being made ready, and now it is wanted.
                    if view.is_some() && entry.waiting.is_empty() {
                        for queue in [&self.files, &self.loaders] {
                            let mut jobs = queue.jobs.lock();
                            if let Some(place) = jobs.iter().position(|job| job.key == key) {
                                let job = jobs.remove(place);
                                jobs.push(job);
                            }
                        }
                    }
                    entry.wait(view);
                }
            }
        } else {
            let entry =
                Entry { state: State::Loading, used: self.clock, waiting: view.into_iter().collect(), due: None };
            self.entries.insert(key, entry);
            let queue = if matches!(origin, Origin::File(_)) { &self.files } else { &self.loaders };
            let mut jobs = queue.jobs.lock();
            let place = if view.is_some() { jobs.len() } else { 0 };
            jobs.insert(place, Job { key, origin: origin.clone() });
            queue.signal.notify_one();
        }
        EDGES.into_iter().rev().find_map(|edge| {
            let key = Key { edge, ..key };
            Some((key, self.ready(&key)?.clone()))
        })
    }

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

/// A number that changes with a file, or nothing while it is missing.
pub(super) fn stamp(path: &Path) -> Option<u64> {
    type Stamps = HashMap<Box<Path>, (Option<u64>, Instant)>;
    static STAMPS: OnceLock<Mutex<Stamps>> = OnceLock::new();
    let mut stamps = STAMPS.get_or_init(Mutex::default).lock();
    if let Some((stamp, checked)) = stamps.get(path)
        && checked.elapsed() < FRESH
    {
        return *stamp;
    }
    let stamp = fs::metadata(path).ok().map(|metadata| {
        let mut hasher = DefaultHasher::new();
        metadata.len().hash(&mut hasher);
        if let Some(modified) = metadata.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()) {
            modified.as_nanos().hash(&mut hasher);
        }
        hasher.finish()
    });
    if stamps.len() > 20_000 {
        stamps.retain(|_, (_, checked)| checked.elapsed() < FRESH);
    }
    stamps.insert(path.into(), (stamp, Instant::now()));
    stamp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_shares_the_larger_decode_but_not_a_different_look_or_version() {
        let mut pictures = Pictures {
            entries: HashMap::new(),
            bytes: 0,
            clock: 0,
            files: Arc::default(),
            loaders: Arc::default(),
        };
        let origin = Origin::Loader(Arc::new(|| unreachable!()));
        let large = Key { source: 1, look: Look::default(), edge: 512 };
        let card = Key { edge: 256, ..large };
        pictures.request(large, &origin, None);
        pictures.request(card, &origin, None);
        assert_eq!(pictures.loaders.jobs.lock().len(), 1);
        assert_eq!(pictures.suitable(card).edge, 512);
        let blurred = Key { look: Look { blurred: true, ..Look::default() }, ..card };
        assert_eq!(pictures.suitable(blurred).edge, 256);
        assert_eq!(pictures.suitable(Key { source: 2, ..card }).edge, 256);
        pictures.entries.get_mut(&large).unwrap().state = State::Failed;
        assert_eq!(pictures.suitable(card).edge, 256);
    }
}
