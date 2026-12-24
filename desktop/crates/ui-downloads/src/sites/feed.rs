//! A list that is read page by page while it is scrolled.

use std::{collections::HashSet, sync::Arc};

use qaqr_core::{
    api::sites::{CreatorItem, Post},
    error::Result,
};
use qaqr_ui::{collection::VirtualState, prelude::*};

use super::failure::Failure;

/// What makes an entry the same one when a site lists it twice.
pub trait Keyed {
    fn key(&self) -> String;
}

impl Keyed for Arc<Post> {
    fn key(&self) -> String {
        Post::key(self)
    }
}

impl Keyed for CreatorItem {
    fn key(&self) -> String {
        format!("{}:{}", self.creator.service, self.creator.id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Load {
    /// The first page, if nothing was asked for yet.
    First,
    /// The page after the last one.
    More,
    /// What failed.
    Retry,
    /// From the start. The entries stay until the new ones are there.
    Again,
    /// From the start with an empty list, because it lists something else now.
    Anew,
    /// The same for a list that answers at once: the entries stay until the new ones are there.
    Refine,
}

/// One page. `next` is what the page after it is asked for with.
pub struct Chunk<T, C> {
    pub items: Vec<T>,
    pub next: Option<C>,
    pub total: Option<usize>,
}

#[derive(Debug)]
enum Stage {
    New,
    Loading,
    Ready,
    Failed(Failure),
}

pub struct Feed<T, C> {
    pub items: Vec<T>,
    pub scroll: VirtualState,
    pub total: Option<usize>,
    /// The entry the user was at: the one he opened last, or where the arrow keys went.
    pub current: Option<usize>,
    stage: Stage,
    next: Option<C>,
    /// The entries are replaced by what is being read.
    replaces: bool,
    /// The new entries are shown from their start.
    rewinds: bool,
    /// The end came into view while nothing could be asked for. The grid says so only once.
    waits: bool,
    seen: HashSet<String>,
    running: Option<Task<()>>,
}

impl<T: Keyed, C: Clone + Default> Feed<T, C> {
    pub fn new(cx: &mut App) -> Self {
        Self {
            items: Vec::new(),
            scroll: VirtualState::new(cx),
            total: None,
            current: None,
            stage: Stage::New,
            next: None,
            replaces: true,
            rewinds: false,
            waits: false,
            seen: HashSet::new(),
            running: None,
        }
    }

    /// Prepares a request and says what to ask for. Nothing when there is nothing to do.
    pub fn begin(&mut self, load: Load) -> Option<C> {
        match (load, &self.stage) {
            (Load::First, Stage::New) | (Load::Again | Load::Anew | Load::Refine, _) => self.replaces = true,
            (Load::More, Stage::Ready) => {
                self.next.as_ref()?;
                self.replaces = false;
            }
            (Load::Retry, Stage::Failed(_)) => {}
            (Load::More, Stage::Loading) => {
                self.waits = true;
                return None;
            }
            _ => return None,
        }
        if load != Load::Retry {
            self.rewinds = load == Load::Refine;
        }
        if load == Load::Anew {
            self.current = None;
            self.items.clear();
            self.seen.clear();
            self.total = None;
            self.scroll.scroll_to_top();
        }
        self.stage = Stage::Loading;
        if self.replaces { Some(C::default()) } else { self.next.clone() }
    }

    /// Keeps the request alive. One that was running before is dropped with its answer.
    pub fn run(&mut self, task: Task<()>) {
        self.running = Some(task);
    }

    /// Takes over the answer. The failure comes back when the list cannot show it, because it
    /// still shows entries of before.
    pub fn receive(&mut self, answer: Result<Chunk<T, C>>) -> Option<Failure> {
        match answer {
            Ok(chunk) => {
                let before = self.items.len();
                let current = self.current.take().and_then(|index| self.items.get(index)).map(Keyed::key);
                if self.replaces {
                    self.items.clear();
                    self.seen.clear();
                }
                if std::mem::take(&mut self.rewinds) {
                    self.scroll.scroll_to_top();
                }
                self.next = chunk.next;
                self.total = chunk.total;
                self.stage = Stage::Ready;
                for item in chunk.items {
                    if self.seen.insert(item.key()) {
                        self.items.push(item);
                    }
                }
                self.current = current.and_then(|key| self.position(&key));
                // With as many entries as before the grid does not speak up again.
                self.waits |= self.replaces && self.items.len() == before;
                None
            }
            Err(error) => {
                let failure = Failure::from(error);
                if self.replaces && !self.items.is_empty() {
                    self.stage = Stage::Ready;
                    return Some(failure);
                }
                self.stage = Stage::Failed(failure);
                None
            }
        }
    }


    /// Whether the next page is to be read at once. Asks to be told only once.
    pub fn wants_more(&mut self) -> bool {
        std::mem::take(&mut self.waits) && self.next.is_some()
    }

    pub fn position(&self, key: &str) -> Option<usize> {
        self.items.iter().position(|item| item.key() == key)
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.stage, Stage::Loading)
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && matches!(self.stage, Stage::Ready)
    }

    pub fn failure(&self) -> Option<&Failure> {
        match &self.stage {
            Stage::Failed(failure) => Some(failure),
            _ => None,
        }
    }
}

impl<T: Keyed> Feed<T, usize> {
    /// Drops entries that left the list for good. The next page moves up with the rest.
    pub fn retain(&mut self, keep: impl Fn(&T) -> bool) {
        let current = self.current.take().and_then(|index| self.items.get(index)).map(Keyed::key);
        let before = self.items.len();
        self.items.retain(|item| keep(item));
        let removed = before - self.items.len();
        self.total = self.total.map(|total| total.saturating_sub(removed));
        self.next = self.next.map(|offset| offset.saturating_sub(removed));
        self.current = current.and_then(|key| self.position(&key));
    }
}
