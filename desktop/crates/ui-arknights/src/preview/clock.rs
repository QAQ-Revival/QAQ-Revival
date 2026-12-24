//! The time of moving figures. Those of one part share a clock: what the user does with one happens to all of them,
//! and they always show the same moment since the animation began.

use std::{
    cell::{Ref, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use qaqr_ui::prelude::*;

use super::Previewer;

/// A window that was hidden or busy does not make the figures jump ahead by more than this.
const LONGEST_STEP: f64 = 0.1;
/// A figure that was not drawn for this long is out of sight and has no say.
const FORGOTTEN: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(crate) struct Clock {
    pub playing: Playing,
    /// Seconds since the animation began.
    time: f64,
    asked: Option<Instant>,
    /// The animation the user chose, and how often one was chosen.
    pub animation: Option<String>,
    pub chosen: usize,
    /// How long the animation of each figure is, and when it was drawn last.
    lengths: HashMap<EntityId, (f64, Instant)>,
    figures: Vec<WeakEntity<Previewer>>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Playing {
    #[default]
    Yes,
    No,
}

impl Clock {
    /// The moment a figure shows. A shorter animation waits at its end, and all begin again together.
    pub fn moment(&mut self, figure: EntityId, length: f64, now: Instant) -> f64 {
        self.lengths.insert(figure, (length, now));
        let passed = self.asked.replace(now).map_or(0., |before| (now - before).as_secs_f64());
        if self.playing == Playing::Yes {
            self.time += passed.min(LONGEST_STEP);
            self.lengths.retain(|_, (_, drawn)| now - *drawn < FORGOTTEN);
            let longest = self.lengths.values().map(|(length, _)| *length).fold(0., f64::max);
            if longest > 0. && self.time >= longest {
                self.time %= longest;
            }
        }
        self.time.min(length)
    }

    fn begin(&mut self, time: f64) {
        self.time = time;
        self.asked = None;
    }
}

#[derive(Clone, Default)]
pub(crate) struct SharedClock(Rc<RefCell<Clock>>);

impl SharedClock {
    pub fn join(&self, figure: WeakEntity<Previewer>) {
        let mut clock = self.0.borrow_mut();
        clock.figures.retain(|figure| figure.upgrade().is_some());
        clock.figures.push(figure);
    }

    pub fn read(&self) -> Ref<'_, Clock> {
        self.0.borrow()
    }

    pub fn moment(&self, figure: EntityId, length: f64) -> f64 {
        self.0.borrow_mut().moment(figure, length, Instant::now())
    }

    pub fn toggle(&self, cx: &mut Context<Previewer>) {
        self.change(cx, |clock| {
            clock.playing = if clock.playing == Playing::Yes { Playing::No } else { Playing::Yes };
            clock.asked = None;
        });
    }

    pub fn seek(&self, time: f64, cx: &mut Context<Previewer>) {
        self.change(cx, |clock| clock.begin(time));
    }

    /// Figures without this animation go on with their own.
    pub fn choose(&self, animation: String, cx: &mut Context<Previewer>) {
        self.change(cx, |clock| {
            clock.animation = Some(animation);
            clock.chosen += 1;
            clock.lengths.clear();
            clock.begin(0.);
        });
    }

    fn change(&self, cx: &mut Context<Previewer>, change: impl FnOnce(&mut Clock)) {
        change(&mut self.0.borrow_mut());
        let figures = self.0.borrow().figures.clone();
        let own = cx.entity_id();
        cx.notify();
        for figure in figures.iter().filter(|figure| figure.entity_id() != own) {
            let _ = figure.update(cx, |_, cx| cx.notify());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use qaqr_ui::prelude::EntityId;

    use super::Clock;

    #[test]
    fn figures_begin_again_together_and_the_shorter_one_waits() {
        let (short, long) = (EntityId::from(1), EntityId::from(2));
        let start = Instant::now();
        let mut clock = Clock::default();
        let mut at = |seconds: f64| {
            let now = start + Duration::from_secs_f64(seconds);
            let shown = (clock.moment(short, 0.3, now), clock.moment(long, 0.5, now));
            ((shown.0 * 100.).round() as i32, (shown.1 * 100.).round() as i32)
        };
        assert_eq!(at(0.), (0, 0));
        assert_eq!(at(0.1), (10, 10));
        assert_eq!((at(0.2), at(0.3), at(0.4)), ((20, 20), (30, 30), (30, 40)));
        assert_eq!(at(0.52), (0, 0), "a late frame counts as a tenth of a second at most");
    }
}
