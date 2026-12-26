//! What of the current game can be updated, and the one operation on its loaders that may run at a time. The bar and
//! the settings pages share it.
//!
//! ```ignore
//! let count = cx.updates().read(cx).items().len();
//! updates::check(cx);
//! let work = updates::perform("eff", move || install::update(&game), cx);
//! ```

use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};

use gpui_kit::{App, AppContext, Context, Entity, Global, SharedString, Task};
use qaqr_core::{
    api::install::{self, COMPONENTS_CHANGED, ClientRegion, GAME_UPDATES_CHANGED, GameUpdates, UpdateItem, UpdateSource},
    error::{Error, Result, canceled},
    t, task,
};

use crate::session::{self, Route, SessionEvent, SessionExt};

const CHECK_EVERY: Duration = Duration::from_secs(10 * 60);
/// The page with the client's version and how it is checked.
const CLIENT_PAGE: &str = "game-paths";

#[derive(Default)]
pub struct Updates {
    game: Option<String>,
    /// The program and the Mods folder. Another one means other files, so the check is repeated.
    folders: [String; 2],
    record: Option<GameUpdates>,
    items: Vec<UpdateItem>,
    counts: BTreeMap<String, usize>,
    error: Option<SharedString>,
    working: Option<SharedString>,
    failures: HashMap<String, SharedString>,
    completed: usize,
    target: Option<SharedString>,
    reading: usize,
}

struct Current(Entity<Updates>);

impl Global for Current {}

pub trait UpdatesExt {
    fn updates(&self) -> Entity<Updates>;
}

impl UpdatesExt for App {
    fn updates(&self) -> Entity<Updates> {
        self.global::<Current>().0.clone()
    }
}

pub(crate) fn init(cx: &mut App) {
    let updates = cx.new(|cx| {
        let session = cx.session();
        cx.subscribe(&session, |updates: &mut Updates, _, event, cx| {
            if *event != SessionEvent::RouteChanged {
                updates.follow_game(cx);
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let mut records = GAME_UPDATES_CHANGED.stream();
            while let Some(record) = records.next().await {
                if this.update(cx, |updates, cx| updates.receive(record, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let mut changes = COMPONENTS_CHANGED.stream();
            while let Some(change) = changes.next().await {
                let read = this.update(cx, |updates, cx| {
                    // An operation reads again when it is done.
                    if updates.working.is_none() && updates.game.as_ref() == Some(&change.game_id) {
                        updates.read_again(cx);
                    }
                });
                if read.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CHECK_EVERY).await;
                if this.update(cx, |updates, cx| updates.check(false, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Updates::default()
    });
    cx.set_global(Current(updates));
}

impl Updates {
    /// The last check of the current game, nothing until it was read.
    pub fn record(&self) -> Option<&GameUpdates> {
        self.record.as_ref()
    }

    /// Everything of the current game with a newer version.
    pub fn items(&self) -> &[UpdateItem] {
        &self.items
    }

    pub fn item(&self, id: &str) -> Option<&UpdateItem> {
        self.items.iter().find(|item| item.id == id)
    }

    /// The updates shown on a settings page.
    pub fn count(&self, page: &str) -> usize {
        self.items.iter().filter(|item| item.page == page).count()
    }

    /// The updates the last check of any game found.
    pub fn count_of(&self, game_id: &str) -> usize {
        if self.game.as_deref() == Some(game_id) {
            return self.items.len();
        }
        self.counts.get(game_id).copied().unwrap_or(0)
    }

    pub fn is_checking(&self) -> bool {
        self.record.as_ref().is_some_and(|record| record.checking)
    }

    /// The operation that is running, by the id given to [`perform`].
    pub fn working(&self) -> Option<&str> {
        self.working.as_deref()
    }

    /// No operation can be started now.
    pub fn is_busy(&self) -> bool {
        self.working.is_some() || self.is_checking()
    }

    /// Some part could not be checked.
    pub fn is_partial(&self) -> bool {
        self.record.as_ref().is_some_and(|record| record.partial || record.importer_failed)
    }

    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// Why updating an item failed.
    pub fn failure(&self, id: &str) -> Option<&SharedString> {
        self.failures.get(id)
    }

    /// How many items the last [`update`] installed.
    pub fn completed(&self) -> usize {
        self.completed
    }

    /// What a link asked to show and no version row has shown yet.
    pub fn target(&self) -> Option<&UpdateItem> {
        self.item(self.target.as_deref()?)
    }

    /// True once for the version row a link asked to show.
    pub fn take_target(&mut self, id: &str) -> bool {
        let found = self.target.as_deref() == Some(id);
        if found {
            self.target = None;
        }
        found
    }

    fn follow_game(&mut self, cx: &mut Context<Self>) {
        let session = cx.session();
        let game = session.read(cx).game();
        let id = game.map(|game| game.id.clone());
        let folders = game.map(|game| [game.game_path.clone(), game.mod_folder_path.clone()]).unwrap_or_default();
        if self.game != id {
            *self = Self { game: id, folders, counts: std::mem::take(&mut self.counts), ..Self::default() };
            cx.notify();
        } else if self.folders != folders {
            self.folders = folders;
        } else {
            // A loader was switched on or off, which may change what there is to update.
            return self.read_again(cx);
        }
        self.read_again(cx);
        self.check(false, cx);
    }

    fn receive(&mut self, record: GameUpdates, cx: &mut Context<Self>) {
        let current = self.game.as_ref() == Some(&record.game_id);
        if current {
            let done = !record.checking;
            self.record = Some(record);
            cx.notify();
            if !done {
                return;
            }
        }
        self.read_again(cx);
    }

    fn read_again(&mut self, cx: &mut Context<Self>) {
        self.reading += 1;
        let reading = self.reading;
        let game = self.game.clone();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || {
                let counts = install::game_update_counts();
                Ok(match game {
                    Some(game) => {
                        let (record, items) = install::game_update_overview(&game)?;
                        (Some(record), items, counts)
                    }
                    None => (None, Vec::new(), counts),
                })
            })
            .await;
            let _ = this.update(cx, |updates, cx| {
                if updates.reading != reading {
                    return;
                }
                match result {
                    Ok((record, items, counts)) => {
                        updates.record = record;
                        updates.items = items;
                        updates.counts = counts;
                        updates.error = None;
                    }
                    Err(error) => updates.error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn check(&mut self, manual: bool, cx: &mut Context<Self>) {
        let Some(game) = self.game.clone() else { return };
        if self.working.is_some() || (manual && self.is_checking()) {
            return;
        }
        if manual {
            self.failures.clear();
            self.completed = 0;
        }
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || install::game_update_check(&game, manual)).await;
            let _ = this.update(cx, |updates, cx| updates.checked(result, cx));
        })
        .detach();
    }

    fn checked(&mut self, result: Result<GameUpdates>, cx: &mut Context<Self>) {
        match result {
            Ok(record) if self.game.as_ref() == Some(&record.game_id) => {
                self.record = Some(record);
                self.error = None;
            }
            Ok(_) => {}
            Err(error) => self.error = Some(format!("{error:#}").into()),
        }
        cx.notify();
    }
}

/// Asks for new versions of the current game and its components now.
pub fn check(cx: &mut App) {
    cx.updates().update(cx, |updates, cx| updates.check(true, cx));
}

/// Turns the hourly check on or off and chooses whose version of the client counts.
pub fn configure(enabled: bool, region: ClientRegion, cx: &mut App) {
    cx.updates().update(cx, |updates, cx| {
        let Some(game) = updates.game.clone() else { return };
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || install::game_update_configure(&game, enabled, region)).await;
            let again = result.is_ok() && enabled;
            let _ = this.update(cx, |updates, cx| {
                updates.checked(result, cx);
                if again {
                    updates.check(false, cx);
                }
            });
        })
        .detach();
    });
}

/// Runs one change of the loaders' files. Another one that is running makes it fail at once. The work goes on when the
/// result is not awaited; afterwards the list of updates is read again.
pub fn perform<T: Send + 'static>(
    id: impl Into<SharedString>,
    work: impl FnOnce() -> Result<T> + Send + 'static,
    cx: &mut App,
) -> Task<Result<T>> {
    let updates = cx.updates();
    if updates.read(cx).working.is_some() {
        return Task::ready(Err(Error::msg(t!("settings.mi.busy"))));
    }
    let id = id.into();
    updates.update(cx, |updates, cx| {
        updates.working = Some(id);
        cx.notify();
    });
    let (sender, receiver) = async_channel::bounded(1);
    cx.spawn(async move |cx| {
        let result = task::attempt(work).await;
        updates.update(cx, |updates, cx| {
            updates.working = None;
            updates.read_again(cx);
            cx.notify();
        });
        let _ = sender.try_send(result);
    })
    .detach();
    cx.spawn(async move |_| receiver.recv().await.unwrap_or_else(|_| Err(canceled())))
}

/// Installs the items with these ids one after the other. One that fails keeps its place in the list with the reason.
pub fn update(ids: Vec<String>, cx: &mut App) {
    let updates = cx.updates();
    let Some(game) = updates.read(cx).game.clone() else { return };
    updates.update(cx, |updates, cx| {
        updates.failures.clear();
        updates.completed = 0;
        cx.notify();
    });
    cx.spawn(async move |cx| {
        for id in ids {
            let work = {
                let (game, id) = (game.clone(), id.clone());
                move || install::game_update_apply(&game, &id)
            };
            let result = cx.update(|cx| perform(id.clone(), work, cx)).await;
            updates.update(cx, |updates, cx| {
                match result {
                    Ok(()) if updates.item(&id).is_some_and(|item| item.source == UpdateSource::Client) => {}
                    Ok(()) => updates.completed += 1,
                    Err(error) => {
                        updates.failures.insert(id, format!("{error:#}").into());
                    }
                }
                cx.notify();
            });
        }
    })
    .detach();
}

/// Opens the page of an item at its version row, or the page of the client's version.
pub fn open_details(id: Option<&str>, cx: &mut App) {
    let updates = cx.updates();
    let page = updates.update(cx, |updates, cx| {
        let item = id.and_then(|id| updates.item(id)).cloned();
        updates.target = item.as_ref().map(|item| item.id.clone().into());
        cx.notify();
        item.map_or(CLIENT_PAGE, |item| item.page)
    });
    session::open(Route::GameSettings(Some(page.into())), cx);
}
