//! Work several callers ask for at the same time and that is done once.

use std::{
    collections::HashMap,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
};

use crate::{error::anyhow, prelude::*};

/// What came of a piece of work, for everyone who waits. An error is told by its message.
type Outcome<T> = std::result::Result<T, String>;

struct Flight<T> {
    outcome: Mutex<Option<Outcome<T>>>,
    landed: Condvar,
}

/// The work in progress, by name.
pub struct Flights<T>(Mutex<HashMap<String, Arc<Flight<T>>>>);

impl<T> Default for Flights<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

/// Ends a flight, also when its work panics.
struct Landing<'a, T: Clone> {
    flights: &'a Flights<T>,
    flight: Arc<Flight<T>>,
    key: String,
    outcome: Option<Outcome<T>>,
}

impl<T: Clone> Drop for Landing<'_, T> {
    fn drop(&mut self) {
        self.flights.open().remove(&self.key);
        let outcome = self.outcome.take().unwrap_or_else(|| Err(t!("common.errors.unknown")));
        *self.flight.outcome.lock().unwrap_or_else(PoisonError::into_inner) = Some(outcome);
        self.flight.landed.notify_all();
    }
}

impl<T: Clone> Flights<T> {
    fn open(&self) -> MutexGuard<'_, HashMap<String, Arc<Flight<T>>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Does the work, or waits for whoever is doing it.
    pub fn once(&self, key: &str, work: impl FnOnce() -> Result<T>) -> Result<T> {
        let mut open = self.open();
        if let Some(flight) = open.get(key).cloned() {
            drop(open);
            let outcome = flight.outcome.lock().unwrap_or_else(PoisonError::into_inner);
            let outcome = flight
                .landed
                .wait_while(outcome, |outcome| outcome.is_none())
                .unwrap_or_else(PoisonError::into_inner);
            return match outcome.as_ref() {
                Some(Ok(value)) => Ok(value.clone()),
                Some(Err(message)) => Err(anyhow!("{message}")),
                None => Err(anyhow!(t!("common.errors.unknown"))),
            };
        }
        let flight = Arc::new(Flight { outcome: Mutex::new(None), landed: Condvar::new() });
        open.insert(key.to_owned(), flight.clone());
        drop(open);
        let mut landing = Landing { flights: self, flight, key: key.to_owned(), outcome: None };
        let result = work();
        landing.outcome = Some(match &result {
            Ok(value) => Ok(value.clone()),
            Err(error) => Err(format!("{error:#}")),
        });
        result
    }

    /// Names of the work in progress.
    pub fn keys(&self) -> Vec<String> {
        self.open().keys().cloned().collect()
    }
}
