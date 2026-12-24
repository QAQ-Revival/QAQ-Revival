//! Two versions of a part over the whole window: side by side, laid over each other, divided by
//! a line that is dragged, or only where they differ. High resolution is compared the same way,
//! before and after. An import that resembles a version asks here whether to keep it.

mod load;
mod view;

use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

use qaqr_core::{
    api::arknights_preview::{
        ComparedItem, ComparedVersion, Comparison, ComparisonRequest, PartDifference, ReviewHost,
        arknights_open_comparison, set_review_host,
    },
    error::{Error, Result},
    games::arknights::view::parts::Part,
    task,
};
use qaqr_ui::{gpu::versus::VersusMode, prelude::*, viewer::FullWindow};

use crate::part::PartScope;
use load::Side;

const ZOOM: (f32, f32) = (0.25, 32.);

/// What the files of both versions say.
enum Details {
    Reading,
    Ready(PartDifference),
    Failed(SharedString),
}

pub(crate) struct Compare {
    comparison: Option<Comparison>,
    title: SharedString,
    /// The versions on the two sides.
    versions: [usize; 2],
    lists: Option<[Vec<ComparedItem>; 2]>,
    items: [usize; 2],
    sides: Option<[Side; 2]>,
    error: Option<SharedString>,
    mode: VersusMode,
    amount: f32,
    gain: f32,
    other_paper: bool,
    zoom: f32,
    /// How far the pictures are moved, in pixels of the window.
    offset: Point<Pixels>,
    /// Where the pointer was, and whether it holds the dividing line.
    drag: Option<(Point<Pixels>, bool)>,
    /// The animation both sides play, and how far it is, from 0 to 1.
    animation: SharedString,
    phase: f64,
    playing: bool,
    drawn: Option<Instant>,
    details: Option<Details>,
    reading: Option<Task<()>>,
    asking: Option<Task<()>>,
    /// Waits for the answer of an import.
    answer: Option<async_channel::Sender<bool>>,
    area: Bounds<Pixels>,
}

/// Compares two versions of a part, given by their places behind each other with the game's own
/// after them. With `quality` the second one is compared with itself in both resolutions.
pub(crate) fn open(
    part: &Part,
    scope: &PartScope,
    sides: [usize; 2],
    quality: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let versions = part.versions.iter().map(|version| ComparedVersion {
        character_name: version.owner().character_name.clone(),
        mod_name: version.owner().mod_name.clone(),
        title: version.title().to_owned(),
    });
    let request = ComparisonRequest {
        key: part.key.clone(),
        character_name: scope.character.as_ref().filter(|_| scope.story.is_none()).map(ToString::to_string),
        versions: versions.collect(),
        initial: Some(sides),
        quality,
        title: part.full_title(),
    };
    let title = SharedString::from(part.full_title());
    let view = cx.new(|cx| {
        let mut compare = Compare::empty(title, quality, None);
        compare.opening(request, cx);
        compare
    });
    show(view, window, cx);
}

fn show(view: Entity<Compare>, window: &mut Window, cx: &mut App) {
    let closed = view.clone();
    let on_close = move |_: &mut Window, cx: &mut App| {
        closed.update(cx, |compare, _| {
            // Closing an import's comparison leaves the version out.
            if let Some(answer) = compare.answer.take() {
                let _ = answer.try_send(false);
            }
        })
    };
    FullWindow::open(view, None, on_close, window, cx);
}

impl Compare {
    fn empty(title: SharedString, quality: bool, answer: Option<async_channel::Sender<bool>>) -> Self {
        Self {
            comparison: None,
            title,
            versions: [0, 1],
            lists: None,
            items: [0, 0],
            sides: None,
            error: None,
            mode: VersusMode::Divided,
            amount: 0.5,
            gain: if quality { 4. } else { 1. },
            other_paper: false,
            zoom: 1.,
            offset: Point::default(),
            drag: None,
            animation: SharedString::default(),
            phase: 0.,
            playing: false,
            drawn: None,
            details: None,
            reading: None,
            asking: None,
            answer,
            area: Bounds::default(),
        }
    }

    fn opening(&mut self, request: ComparisonRequest, cx: &mut Context<Self>) {
        self.reading = Some(cx.spawn(async move |this, cx| {
            let opened = task::attempt(move || arknights_open_comparison(request)).await;
            let _ = this.update(cx, |this, cx| match opened {
                Ok(comparison) => this.start(comparison, cx),
                Err(error) => this.fail(&error, cx),
            });
        }));
    }

    fn start(&mut self, comparison: Comparison, cx: &mut Context<Self>) {
        self.versions = comparison.info().initial;
        if !comparison.info().title.is_empty() {
            self.title = comparison.info().title.clone().into();
        }
        self.comparison = Some(comparison);
        self.list(cx);
    }

    fn fail(&mut self, error: &Error, cx: &mut Context<Self>) {
        self.reading = None;
        self.error = Some(error.to_string().into());
        cx.notify();
    }

    /// Whether both sides are versions of the library, whose files can be compared.
    fn has_files(&self) -> bool {
        let Some(comparison) = &self.comparison else { return false };
        let original = comparison.info().titles.len() - 1;
        !comparison.info().quality && self.versions[0] != self.versions[1] && !self.versions.contains(&original)
    }

    /// Takes what both versions have to show.
    fn list(&mut self, cx: &mut Context<Self>) {
        let Some(comparison) = self.comparison.clone() else { return };
        (self.lists, self.sides, self.error, self.details, self.asking) = (None, None, None, None, None);
        self.playing = false;
        let versions = self.versions;
        self.reading = Some(cx.spawn(async move |this, cx| {
            let lists = task::attempt(move || -> Result<_> {
                Ok([comparison.items(versions[0])?, comparison.items(versions[1])?])
            })
            .await;
            let _ = this.update(cx, |this, cx| match lists {
                Ok(lists) if lists.iter().any(Vec::is_empty) => {
                    this.fail(&Error::msg(t!("arknights.visual.noImage")), cx);
                }
                Ok(lists) => {
                    this.items = ComparedItem::first_pair(&lists[0], &lists[1]);
                    this.lists = Some(lists);
                    this.load(cx);
                }
                Err(error) => this.fail(&error, cx),
            });
        }));
        cx.notify();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(comparison) = self.comparison.clone() else { return };
        (self.sides, self.error) = (None, None);
        self.playing = false;
        let (versions, items) = (self.versions, self.items);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let made = task::attempt(move || {
                let read = |side: usize| load::read(comparison.load(versions[side], items[side])?);
                Ok([read(0)?, read(1)?])
            })
            .await;
            let _ = this.update(cx, |this, cx| match made {
                Ok([left, right]) => this.receive([Side::new(left), Side::new(right)], cx),
                Err(error) => this.fail(&error, cx),
            });
        }));
        cx.notify();
    }

    fn receive(&mut self, sides: [Side; 2], cx: &mut Context<Self>) {
        if sides[0].model.is_some() != sides[1].model.is_some() {
            return self.fail(&Error::msg(t!("arknights.visual.mismatch")), cx);
        }
        self.reading = None;
        let common = load::common_animations(&sides);
        let initial = sides[0].model.as_ref().and_then(|model| model.player.animation());
        let initial = initial.map(|initial| SharedString::from(initial.name.clone()));
        let initial = initial.filter(|initial| common.contains(initial));
        self.animation = initial.or(common.into_iter().next()).unwrap_or_default();
        self.sides = Some(sides);
        self.phase = 0.;
        self.reset(cx);
        self.animate(cx);
    }

    /// Shows the chosen animation on both sides, framed alike.
    fn animate(&mut self, cx: &mut Context<Self>) {
        if let Some(sides) = &mut self.sides {
            for side in sides.iter_mut() {
                side.play(&self.animation);
            }
            load::frame_alike(sides);
        }
        self.pose(cx);
    }

    fn pose(&mut self, cx: &mut Context<Self>) {
        for side in self.sides.iter_mut().flatten() {
            side.seek(self.phase);
        }
        cx.notify();
    }

    /// The longer one of both animations, in seconds.
    fn duration(&self) -> f64 {
        self.sides.iter().flatten().map(Side::duration).fold(0., f64::max)
    }

    /// Lets the time pass since the last frame.
    fn tick(&mut self, window: &mut Window) {
        let duration = self.duration();
        if !self.playing || duration <= 0. {
            self.drawn = None;
            return;
        }
        let now = Instant::now();
        let passed = self.drawn.replace(now).map_or(Duration::ZERO, |before| now - before);
        self.phase = (self.phase + passed.as_secs_f64().min(0.1) / duration) % 1.;
        for side in self.sides.iter_mut().flatten() {
            side.seek(self.phase);
        }
        window.request_animation_frame();
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        (self.zoom, self.offset) = (1., Point::default());
        cx.notify();
    }

    /// The middle of the area that the side under the pointer has.
    fn center(&self, pointer: Point<Pixels>) -> Point<Pixels> {
        let mut center = self.area.center();
        if self.mode == VersusMode::SideBySide {
            let quarter = self.area.size.width / 4.;
            center.x += if pointer.x < center.x { -quarter } else { quarter };
        }
        center
    }

    fn zoom_at(&mut self, factor: f32, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let zoom = (self.zoom * factor).clamp(ZOOM.0, ZOOM.1);
        let from = pointer - self.center(pointer);
        self.offset = from - (from - self.offset) * (zoom / self.zoom);
        self.zoom = zoom;
        cx.notify();
    }

    /// Chooses what a side shows. The other side follows when it has the same.
    fn pick(&mut self, side: usize, item: usize, cx: &mut Context<Self>) {
        let Some(lists) = &self.lists else { return };
        self.items[side] = item;
        if let Some(same) = lists[side].get(item).and_then(|chosen| chosen.counterpart(&lists[1 - side])) {
            self.items[1 - side] = same;
        }
        self.load(cx);
    }

    fn set_version(&mut self, side: usize, version: usize, cx: &mut Context<Self>) {
        self.versions[side] = version;
        self.list(cx);
    }

    fn swap(&mut self, cx: &mut Context<Self>) {
        self.versions.reverse();
        self.list(cx);
    }

    /// Reads how the files of both versions differ, or puts that away.
    fn inspect(&mut self, cx: &mut Context<Self>) {
        if self.details.take().is_some() {
            self.asking = None;
            return cx.notify();
        }
        let Some(comparison) = self.comparison.clone() else { return };
        let [left, right] = self.versions;
        self.details = Some(Details::Reading);
        self.asking = Some(cx.spawn(async move |this, cx| {
            let found = task::attempt(move || comparison.details(left, right)).await;
            let _ = this.update(cx, |this, cx| {
                this.details = Some(match found {
                    Ok(found) => Details::Ready(found),
                    Err(error) => Details::Failed(error.to_string().into()),
                });
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn decide(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(answer) = self.answer.take() {
            let _ = answer.try_send(keep);
        }
        window.defer(cx, |window, cx| FullWindow::close(window, cx));
    }
}

type Asked = (Comparison, async_channel::Sender<bool>);

struct Host(async_channel::Sender<Asked>);

impl ReviewHost for Host {
    fn review(&self, comparison: Comparison) -> bool {
        let (reply, answer) = async_channel::bounded(1);
        self.0.send_blocking((comparison, reply)).is_ok() && answer.recv_blocking().unwrap_or(false)
    }
}

/// Lets imports ask in this window whether to keep a version that resembles another one.
/// Questions come one after the other. Call it once, for the main window.
pub fn host_reviews(window: &mut Window, cx: &mut App) {
    static HOSTED: OnceLock<()> = OnceLock::new();
    if HOSTED.set(()).is_err() {
        return;
    }
    let (send, questions) = async_channel::unbounded::<Asked>();
    set_review_host(Host(send));
    window
        .spawn(cx, async move |cx| {
            while let Ok((comparison, reply)) = questions.recv().await {
                let (done, closed) = async_channel::bounded::<bool>(1);
                let opened = cx.update(|window, cx| {
                    window.activate_window();
                    let view = cx.new(|cx| {
                        let mut compare = Compare::empty(SharedString::default(), false, Some(done));
                        compare.start(comparison, cx);
                        compare
                    });
                    show(view, window, cx);
                });
                let keep = opened.is_ok() && closed.recv().await.unwrap_or(false);
                let _ = reply.try_send(keep);
            }
        })
        .detach();
}
