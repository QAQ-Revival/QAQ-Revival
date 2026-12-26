//! Work off the window's thread.

use std::{
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

/// Runs blocking work on a worker thread. Await the result from a view; the work goes on
/// when the future is dropped only if it was [`detach`]ed.
pub fn run<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> impl Future<Output = T> {
    blocking::unblock(work)
}

/// [`run`] for work that may fail. A panic becomes an error too, so a page can show it and offer
/// to try again.
pub async fn attempt<T: Send + 'static>(work: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> anyhow::Result<T> {
    run(move || {
        catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|panic| {
            let text = panic.downcast_ref::<String>().cloned();
            let text = text.or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()));
            Err(anyhow::Error::msg(text.unwrap_or_else(|| crate::t!("common.errors.unknown"))))
        })
    })
    .await
}

/// Starts work nobody waits for.
pub fn detach(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(error) = thread::Builder::new().name(name.into()).spawn(work) {
        log::error!("could not start {name}: {error}");
    }
}

/// Runs the closures at the same time and returns their results in order.
/// A lone job runs on the calling thread and propagates any panic to the caller.
pub fn parallel<T: Send, F: FnOnce() -> T + Send>(work: Vec<F>, limit: usize) -> Vec<T> {
    let count = work.len();
    if count < 2 {
        return work.into_iter().map(|job| job()).collect();
    }
    let queue = Mutex::new(work.into_iter().enumerate());
    let results = Mutex::new((0..count).map(|_| None).collect::<Vec<Option<T>>>());
    thread::scope(|scope| {
        for _ in 0..limit.clamp(1, count) {
            scope.spawn(|| {
                loop {
                    let next = queue.lock().unwrap_or_else(PoisonError::into_inner).next();
                    let Some((index, job)) = next else { break };
                    let result = job();
                    results.lock().unwrap_or_else(PoisonError::into_inner)[index] = Some(result);
                }
            });
        }
    });
    results.into_inner().unwrap_or_else(PoisonError::into_inner).into_iter().flatten().collect()
}

/// A request to stop, shared between whoever asks and whoever works.
#[derive(Clone, Default)]
pub struct CancelToken(Arc<CancelState>);

#[derive(Default)]
struct CancelState {
    canceled: AtomicBool,
    hooks: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
    signal: Condvar,
    gate: Mutex<()>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        if self.0.canceled.swap(true, Ordering::SeqCst) {
            return;
        }
        let _gate = self.0.gate.lock().unwrap_or_else(PoisonError::into_inner);
        self.0.signal.notify_all();
        drop(_gate);
        let hooks = std::mem::take(&mut *self.0.hooks.lock().unwrap_or_else(PoisonError::into_inner));
        for hook in hooks {
            hook();
        }
    }

    pub fn is_canceled(&self) -> bool {
        self.0.canceled.load(Ordering::SeqCst)
    }

    /// Fails with the cancellation error once a stop was requested. Call it between steps.
    pub fn check(&self) -> anyhow::Result<()> {
        if self.is_canceled() { Err(super::error::canceled()) } else { Ok(()) }
    }

    /// Runs `hook` when canceled, at once if that already happened. Used to stop a child process.
    pub fn on_cancel(&self, hook: impl FnOnce() + Send + 'static) {
        if self.is_canceled() {
            return hook();
        }
        self.0.hooks.lock().unwrap_or_else(PoisonError::into_inner).push(Box::new(hook));
        if self.is_canceled() {
            let hooks = std::mem::take(&mut *self.0.hooks.lock().unwrap_or_else(PoisonError::into_inner));
            for hook in hooks {
                hook();
            }
        }
    }

    /// Sleeps, but wakes up when canceled. True when the whole time passed.
    pub fn sleep(&self, duration: Duration) -> bool {
        let gate = self.0.gate.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = self.0.signal.wait_timeout_while(gate, duration, |()| !self.is_canceled());
        !self.is_canceled()
    }
}

/// Work that may only run once at a time: a second attempt is refused instead of waiting. Unlike a lock it may be
/// held while the user is asked.
#[derive(Default)]
pub struct Solo(AtomicBool);

/// The work goes on until this is dropped.
#[must_use = "the work counts as finished when this is dropped"]
pub struct SoloGuard<'a>(&'a AtomicBool);

impl Solo {
    pub const fn new() -> Self {
        Self(AtomicBool::new(false))
    }

    /// Nothing while the work runs already.
    pub fn begin(&self) -> Option<SoloGuard<'_>> {
        (!self.0.swap(true, Ordering::SeqCst)).then_some(SoloGuard(&self.0))
    }

    pub fn is_busy(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

impl Drop for SoloGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// A repeating or delayed call that stops when dropped.
#[must_use = "the timer stops when dropped"]
pub struct Timer(CancelToken);

impl Drop for Timer {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

impl Timer {
    pub fn every(name: &str, period: Duration, mut tick: impl FnMut() + Send + 'static) -> Self {
        let token = CancelToken::new();
        let stop = token.clone();
        detach(name, move || {
            while stop.sleep(period) {
                tick();
            }
        });
        Self(token)
    }

    pub fn after(name: &str, delay: Duration, work: impl FnOnce() + Send + 'static) -> Self {
        let token = CancelToken::new();
        let stop = token.clone();
        detach(name, move || {
            if stop.sleep(delay) {
                work();
            }
        });
        Self(token)
    }

    /// Lets the timer live as long as the process.
    pub fn forget(self) {
        std::mem::forget(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_keeps_the_order() {
        let work: Vec<_> = (0..20).map(|value| move || value * 2).collect();
        assert_eq!(parallel(work, 4), (0..20).map(|value| value * 2).collect::<Vec<_>>());
    }

    #[test]
    fn cancel_wakes_a_sleeper_and_runs_late_hooks() {
        let token = CancelToken::new();
        let other = token.clone();
        detach("cancel-test", move || other.cancel());
        assert!(!token.sleep(Duration::from_secs(20)));
        let (sender, receiver) = std::sync::mpsc::channel();
        token.on_cancel(move || sender.send(()).unwrap());
        receiver.recv_timeout(Duration::from_secs(1)).unwrap();
    }
}
