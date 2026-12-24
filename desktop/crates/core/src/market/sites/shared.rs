//! Results that several callers can wait for and that are kept for a while.

use std::{
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::{Duration, Instant},
};

use super::verification::SiteError;
use crate::prelude::*;

type Cell<T> = Arc<OnceLock<Result<T, SiteError>>>;

struct Entry<T> {
    key: String,
    expires: Instant,
    cell: Cell<T>,
}

/// The last results by key. Whoever asks for a key while its result is being made waits for that
/// one. An error is told to everyone who waited and then forgotten.
pub struct Shared<T> {
    entries: Mutex<Vec<Entry<T>>>,
    limit: usize,
}

impl<T: Clone> Shared<T> {
    pub const fn new(limit: usize) -> Self {
        Self { entries: Mutex::new(Vec::new()), limit }
    }

    /// The kept result, or the one of `make`. With `keep` zero only callers at the same time share it.
    pub fn get(&self, key: &str, keep: Duration, make: impl FnOnce() -> Result<T>) -> Result<T> {
        let cell = {
            let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
            let now = Instant::now();
            entries.retain(|entry| entry.expires > now || entry.cell.get().is_none());
            match entries.iter().find(|entry| entry.key == key) {
                Some(entry) => entry.cell.clone(),
                None => {
                    let cell = Cell::default();
                    entries.push(Entry { key: key.to_owned(), expires: now + keep, cell: cell.clone() });
                    if entries.len() > self.limit {
                        entries.remove(0);
                    }
                    cell
                }
            }
        };
        let result = cell.get_or_init(|| make().map_err(|error| SiteError::from(&error))).clone();
        if result.is_err() || keep.is_zero() {
            let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
            entries.retain(|entry| !Arc::ptr_eq(&entry.cell, &cell));
        }
        result.map_err(Into::into)
    }

    /// True while a result for the key is being made.
    pub fn is_running(&self, key: &str) -> bool {
        let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.iter().any(|entry| entry.key == key && entry.cell.get().is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn callers_share_one_result_and_an_error_is_not_kept() {
        let shared = Shared::new(4);
        let made = AtomicUsize::new(0);
        let start = std::sync::Barrier::new(4);
        let slow = || {
            std::thread::sleep(Duration::from_millis(300));
            made.fetch_add(1, Ordering::SeqCst);
            Ok(7)
        };
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    start.wait();
                    assert_eq!(shared.get("a", Duration::ZERO, slow).unwrap(), 7);
                });
            }
        });
        assert_eq!(made.load(Ordering::SeqCst), 1);
        shared.get("a", Duration::from_secs(60), slow).unwrap();
        shared.get("a", Duration::from_secs(60), slow).unwrap();
        assert_eq!(made.load(Ordering::SeqCst), 2);
        assert!(shared.get("b", Duration::from_secs(60), || bail!("no")).is_err());
        assert!(shared.get("b", Duration::from_secs(60), || Ok(1)).is_ok());
    }
}
