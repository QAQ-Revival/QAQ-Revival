//! Callers that want the same thing at the same time share one run of the work.

use std::{
    collections::BTreeMap,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
};

pub(super) struct SingleFlight<T>(Mutex<BTreeMap<String, Arc<Slot<T>>>>);

struct Slot<T> {
    state: Mutex<State<T>>,
    changed: Condvar,
}

enum State<T> {
    Running,
    Done(T),
    /// The work panicked.
    Abandoned,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Lets the others go on whatever happens to the work.
struct Finish<'a, T> {
    flights: &'a SingleFlight<T>,
    key: &'a str,
    slot: Arc<Slot<T>>,
}

impl<T> Drop for Finish<'_, T> {
    fn drop(&mut self) {
        locked(&self.flights.0).remove(self.key);
        let mut state = locked(&self.slot.state);
        if matches!(*state, State::Running) {
            *state = State::Abandoned;
        }
        self.slot.changed.notify_all();
    }
}

impl<T: Clone> SingleFlight<T> {
    pub const fn new() -> Self {
        Self(Mutex::new(BTreeMap::new()))
    }

    /// The result of `work`, or that of a run with the same key which is already going on.
    pub fn run(&self, key: &str, work: impl FnOnce() -> T) -> T {
        let running = {
            let mut flights = locked(&self.0);
            match flights.get(key) {
                Some(slot) => Err(slot.clone()),
                None => {
                    let slot = Arc::new(Slot { state: Mutex::new(State::Running), changed: Condvar::new() });
                    flights.insert(key.to_owned(), slot.clone());
                    Ok(slot)
                }
            }
        };
        match running {
            Ok(slot) => {
                let finish = Finish { flights: self, key, slot };
                let value = work();
                *locked(&finish.slot.state) = State::Done(value.clone());
                value
            }
            Err(slot) => {
                let state = locked(&slot.state);
                let state = slot
                    .changed
                    .wait_while(state, |state| matches!(state, State::Running))
                    .unwrap_or_else(PoisonError::into_inner);
                match &*state {
                    State::Done(value) => value.clone(),
                    _ => {
                        drop(state);
                        work()
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        thread,
        time::Duration,
    };

    #[test]
    fn callers_at_the_same_time_share_one_run_and_later_ones_start_another() {
        let flights = SingleFlight::new();
        let (runs, arrived) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let work = || {
            while arrived.load(Ordering::SeqCst) < 8 {
                thread::yield_now();
            }
            // Long enough for the last one to get from the count to the wait.
            thread::sleep(Duration::from_millis(200));
            runs.fetch_add(1, Ordering::SeqCst)
        };
        let call = || {
            arrived.fetch_add(1, Ordering::SeqCst);
            flights.run("a", work)
        };
        let results: Vec<_> = thread::scope(|scope| {
            let callers: Vec<_> = (0..8).map(|_| scope.spawn(call)).collect();
            callers.into_iter().map(|caller| caller.join().unwrap()).collect()
        });
        assert_eq!(results, [0; 8]);
        assert_eq!(flights.run("a", work), 1);
    }
}
