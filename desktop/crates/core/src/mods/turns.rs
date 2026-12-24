//! Letting callers in one at a time, in the order they asked. A mutex alone keeps no order.

use std::{
    collections::BTreeSet,
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
};

#[derive(Default)]
struct State {
    next: u64,
    serving: u64,
    /// Places given up before their turn came.
    left: BTreeSet<u64>,
}

pub struct Turns {
    state: Mutex<State>,
    moved: Condvar,
}

impl Turns {
    pub const fn new() -> Self {
        let state = State { next: 0, serving: 0, left: BTreeSet::new() };
        Self { state: Mutex::new(state), moved: Condvar::new() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes a place at the end of the queue without waiting.
    pub fn queue(&self) -> Place<'_> {
        let mut state = self.state();
        state.next += 1;
        Place { turns: self, number: state.next - 1 }
    }

    /// Queues and waits. The turn lasts until the place is dropped.
    pub fn enter(&self) -> Place<'_> {
        let place = self.queue();
        place.wait();
        place
    }
}

#[must_use = "the turn is over when the place is dropped"]
pub struct Place<'a> {
    turns: &'a Turns,
    number: u64,
}

impl Place<'_> {
    /// Waits until everyone who came earlier is done.
    pub fn wait(&self) {
        let state = self.turns.state();
        let _state = self
            .turns
            .moved
            .wait_while(state, |state| state.serving != self.number)
            .unwrap_or_else(PoisonError::into_inner);
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let mut state = self.turns.state();
        state.left.insert(self.number);
        loop {
            let serving = state.serving;
            if !state.left.remove(&serving) {
                break;
            }
            state.serving += 1;
        }
        self.turns.moved.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_follow_the_order_of_asking_and_skip_who_left() {
        let turns = Turns::new();
        let order = Mutex::new(Vec::new());
        let running = turns.enter();
        let places: Vec<_> = (0..6).map(|_| turns.queue()).collect();
        std::thread::scope(|scope| {
            for (index, place) in places.into_iter().enumerate().rev() {
                let order = &order;
                scope.spawn(move || {
                    if index != 3 {
                        place.wait();
                        order.lock().unwrap().push(index);
                    }
                });
            }
            drop(running);
        });
        assert_eq!(order.into_inner().unwrap(), [0, 1, 2, 4, 5]);
    }
}
