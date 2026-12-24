//! Typed events, the counterpart of `webContents.send(channel, payload)`.
//!
//! ```ignore
//! pub static MODS_CHANGED: Topic<ModsChanged> = Topic::new();
//! MODS_CHANGED.emit(ModsChanged { game_id, character_name });
//! ```

use std::sync::{Arc, Mutex, PoisonError, Weak};

type Listener<T> = Arc<dyn Fn(&T) + Send + Sync>;

/// A named event. Declare it as a `static`.
pub struct Topic<T: 'static> {
    listeners: Mutex<Vec<Weak<ListenerSlot<T>>>>,
}

struct ListenerSlot<T: 'static>(Listener<T>);

/// Keeps a listener registered until dropped.
#[must_use = "the listener is removed when the subscription is dropped"]
pub struct Subscription(#[allow(dead_code)] Arc<dyn std::any::Any + Send + Sync>);

impl<T: 'static> Topic<T> {
    pub const fn new() -> Self {
        Self { listeners: Mutex::new(Vec::new()) }
    }

    /// Calls every listener on the current thread. Listeners must not block.
    pub fn emit(&self, event: T) {
        let listeners: Vec<_> = {
            let mut slots = self.listeners.lock().unwrap_or_else(PoisonError::into_inner);
            slots.retain(|slot| slot.strong_count() > 0);
            slots.iter().filter_map(Weak::upgrade).collect()
        };
        for listener in listeners {
            (listener.0)(&event);
        }
    }

    pub fn listen(&self, listener: impl Fn(&T) + Send + Sync + 'static) -> Subscription {
        let slot = Arc::new(ListenerSlot(Arc::new(listener) as Listener<T>));
        self.listeners.lock().unwrap_or_else(PoisonError::into_inner).push(Arc::downgrade(&slot));
        Subscription(slot)
    }
}

impl<T: Clone + Send + 'static> Topic<T> {
    /// Events as a stream, for a view that awaits them. It ends when the receiver is dropped.
    pub fn stream(&'static self) -> EventStream<T> {
        let (sender, receiver) = async_channel::unbounded();
        let subscription = self.listen(move |event: &T| {
            let _ = sender.try_send(event.clone());
        });
        EventStream { receiver, _subscription: subscription }
    }
}

impl<T: 'static> Default for Topic<T> {
    fn default() -> Self {
        Self::new()
    }
}

pub struct EventStream<T> {
    receiver: async_channel::Receiver<T>,
    _subscription: Subscription,
}

impl<T> EventStream<T> {
    pub async fn next(&mut self) -> Option<T> {
        self.receiver.recv().await.ok()
    }

    /// Waits for an event, then drops the older ones that piled up behind it.
    pub async fn latest(&mut self) -> Option<T> {
        let mut event = self.receiver.recv().await.ok()?;
        while let Ok(newer) = self.receiver.try_recv() {
            event = newer;
        }
        Some(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_dropped_subscription_hears_nothing() {
        static TOPIC: Topic<usize> = Topic::new();
        let sum = Arc::new(AtomicUsize::new(0));
        let subscription = TOPIC.listen({
            let sum = sum.clone();
            move |value| {
                sum.fetch_add(*value, Ordering::SeqCst);
            }
        });
        TOPIC.emit(2);
        drop(subscription);
        TOPIC.emit(5);
        assert_eq!(sum.load(Ordering::SeqCst), 2);
    }
}
