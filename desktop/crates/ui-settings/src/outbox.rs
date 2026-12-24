//! Changes on their way to a running game: the newest value of each setting, one message at a time.

use std::{collections::BTreeMap, time::Duration};

use qaqr_core::{error::Result, task};
use qaqr_ui::prelude::*;

/// The shortest time between two messages. A game takes a value over within a fifth of a second.
const EVERY: Duration = Duration::from_millis(90);

/// What still has to be sent. A slider puts every step in here; what is overtaken before its turn is never sent.
pub struct Outbox<K, V> {
    waiting: BTreeMap<K, V>,
    sending: bool,
}

impl<K, V> Default for Outbox<K, V> {
    fn default() -> Self {
        Self { waiting: BTreeMap::new(), sending: false }
    }
}

impl<K: Ord, V> Outbox<K, V> {
    /// A change has not reached the game yet.
    pub fn is_sending(&self) -> bool {
        self.sending || !self.waiting.is_empty()
    }
}

/// Carries values over, on a worker.
pub type Delivery<K, V, A> = Box<dyn FnOnce(Vec<(K, V)>) -> Result<A> + Send>;

/// A page that sends values while they are being chosen.
pub trait Sends<K, V>: Sized + 'static {
    type Answer: Send + 'static;
    fn outbox(&mut self) -> &mut Outbox<K, V>;
    fn deliver(&self) -> Delivery<K, V, Self::Answer>;
    /// The game, or the file it reads, has them.
    fn delivered(&mut self, answer: Result<Self::Answer>, cx: &mut Context<Self>);
}

/// Puts changes into the outbox and sends them when it is their turn.
pub fn send<P, K, V>(page: &mut P, changes: impl IntoIterator<Item = (K, V)>, cx: &mut Context<P>)
where
    P: Sends<K, V>,
    K: Ord + Send + 'static,
    V: Send + 'static,
{
    page.outbox().waiting.extend(changes);
    if std::mem::replace(&mut page.outbox().sending, true) {
        return;
    }
    cx.spawn(async move |this, cx| {
        loop {
            let next = this.update(cx, |page, _| {
                let values = std::mem::take(&mut page.outbox().waiting);
                if values.is_empty() {
                    page.outbox().sending = false;
                    return None;
                }
                Some((values.into_iter().collect::<Vec<_>>(), page.deliver()))
            });
            let Ok(Some((values, deliver))) = next else { break };
            let pause = cx.background_executor().timer(EVERY);
            let answer = task::attempt(move || deliver(values)).await;
            if this.update(cx, |page, cx| page.delivered(answer, cx)).is_err() {
                break;
            }
            pause.await;
        }
        let _ = this.update(cx, |_, cx| cx.notify());
    })
    .detach();
}
