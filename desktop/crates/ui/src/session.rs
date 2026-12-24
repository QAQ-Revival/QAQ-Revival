//! What the whole window shares: the games, the current one, and which page is open.
//!
//! ```ignore
//! let game = cx.session().read(cx).game().cloned();
//! session::open(Route::GameSettings(Some("paths".into())), cx);
//! cx.subscribe(&cx.session(), |page, _, event: &SessionEvent, cx| match event { … }).detach();
//! ```

use std::path::PathBuf;

use gpui_kit::{App, AppContext, AsyncApp, Context, Entity, EventEmitter, Global, SharedString};
use qaqr_core::{
    api::games::{self, GAMES_CHANGED, GameInfo},
    error::Result,
    prefs, task,
};

/// A page, and what to show on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Library(LibraryTarget),
    Downloads(DownloadsTarget),
    Presets,
    /// The wish history of Wuthering Waves.
    Gacha,
    /// Settings of the current game, at a section.
    GameSettings(Option<SharedString>),
    /// Settings of the program, at a section.
    Settings(Option<SharedString>),
}

impl Default for Route {
    fn default() -> Self {
        Route::Library(LibraryTarget::default())
    }
}

/// Where in the library.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LibraryTarget {
    /// The character or category; the overview when missing.
    pub character: Option<SharedString>,
    /// The Mod to select.
    pub game_mod: Option<SharedString>,
    /// An Arknights story, name card or other listed thing, in the form `kind:id`.
    pub resource: Option<SharedString>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DownloadsTarget {
    /// A site or the catalog, by its id.
    pub source: Option<SharedString>,
    /// A post or a Mod to open there.
    pub item: Option<SharedString>,
    /// Text to search for.
    pub search: Option<SharedString>,
}

impl Route {
    /// True when both are the same page, whatever they show on it.
    pub fn same_page(&self, other: &Route) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionEvent {
    /// Another game is current.
    GameSwitched,
    /// The settings of a game, the list or its order changed.
    GamesChanged,
    RouteChanged,
    DeveloperModeChanged,
    /// A Mod is to be published. The publishing sheet answers.
    PublishRequested(PublishTarget),
    /// Show the list of downloads, for example because something was added to it.
    ShowDownloads,
    /// Take a finished download through the import review.
    ImportDownload {
        task_id: String,
        /// The loader to install to; the one picked for the download when missing.
        loader: Option<String>,
        /// The character the review starts with, by the manager's name.
        character: Option<String>,
    },
}

/// A Mod in the library that developer mode publishes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PublishTarget {
    pub game_id: String,
    pub character_name: String,
    pub mod_name: String,
    pub folder: PathBuf,
    /// A package of an Unreal game instead of a loader Mod.
    pub pak: bool,
}

const ORDER_KEY: &str = "qaqm.gameOrder";

#[derive(Default)]
pub struct Session {
    games: Vec<GameInfo>,
    active: Option<String>,
    route: Route,
    /// The game a switch is running for.
    switching: Option<String>,
    loaded: bool,
    error: Option<SharedString>,
    developer_mode: bool,
}

impl EventEmitter<SessionEvent> for Session {}

struct Current(Entity<Session>);

impl Global for Current {}

pub trait SessionExt {
    fn session(&self) -> Entity<Session>;
}

impl SessionExt for App {
    fn session(&self) -> Entity<Session> {
        self.global::<Current>().0.clone()
    }
}

pub(crate) fn init(cx: &mut App) {
    let session = cx.new(|cx| {
        cx.spawn(async move |this, cx| {
            let mut changes = GAMES_CHANGED.stream();
            loop {
                match task::attempt(|| games::game_list(true)).await {
                    Ok(list) => {
                        let _ = this.update(cx, |session: &mut Session, cx| session.receive(list.games, list.active_game_id, cx));
                    }
                    Err(error) => {
                        log::error!("games: {error:#}");
                        let _ = this.update(cx, |session: &mut Session, cx| {
                            session.loaded = true;
                            session.error = Some(format!("{error:#}").into());
                            cx.notify();
                        });
                    }
                }
                if changes.latest().await.is_none() {
                    break;
                }
            }
        })
        .detach();
        Session::default()
    });
    cx.set_global(Current(session));
}

impl Session {
    /// The games that are not hidden, in the user's order.
    pub fn games(&self) -> impl Iterator<Item = &GameInfo> {
        self.games.iter().filter(|game| !game.hidden)
    }

    pub fn all_games(&self) -> &[GameInfo] {
        &self.games
    }

    pub fn game(&self) -> Option<&GameInfo> {
        let id = self.active.as_deref()?;
        self.games.iter().find(|game| game.id == id)
    }

    pub fn game_id(&self) -> Option<&str> {
        self.active.as_deref()
    }

    pub fn is_game(&self, id: &str) -> bool {
        self.active.as_deref() == Some(id)
    }

    /// Why the games could not be read.
    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }
    /// False until the list was read, or failed to be, for the first time.
    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// True while the developer kit is unlocked. Pages show their publishing tools then.
    pub fn developer_mode(&self) -> bool {
        self.developer_mode
    }

    pub fn set_developer_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.developer_mode != on {
            self.developer_mode = on;
            cx.emit(SessionEvent::DeveloperModeChanged);
            cx.notify();
        }
    }

    pub fn switching(&self) -> Option<&str> {
        self.switching.as_deref()
    }

    pub fn route(&self) -> &Route {
        &self.route
    }

    fn receive(&mut self, mut games: Vec<GameInfo>, active: Option<String>, cx: &mut Context<Self>) {
        let order: Vec<String> = prefs::json(ORDER_KEY).unwrap_or_default();
        // Games the user has not placed come last, those with Mods first.
        games.sort_by_key(|game| {
            let place = order.iter().position(|id| *id == game.id).unwrap_or(usize::MAX);
            (place, game.mod_folder_path.is_empty())
        });
        self.loaded = true;
        self.error = None;
        let switched = self.active != active;
        if self.games != games || switched {
            self.games = games;
            self.active = active;
            cx.emit(if switched { SessionEvent::GameSwitched } else { SessionEvent::GamesChanged });
            if switched && matches!(self.route, Route::Gacha) && !self.is_game("wuthering-waves") {
                self.open(Route::default(), cx);
            }
            cx.notify();
        }
    }

    /// Puts the games into this order and remembers it.
    pub fn reorder(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        prefs::set_json(ORDER_KEY, &ids);
        self.games.sort_by_key(|game| ids.iter().position(|id| *id == game.id).unwrap_or(usize::MAX));
        cx.emit(SessionEvent::GamesChanged);
        cx.notify();
    }

    pub fn open(&mut self, route: Route, cx: &mut Context<Self>) {
        if self.route != route {
            self.route = route;
            cx.emit(SessionEvent::RouteChanged);
            cx.notify();
        }
    }
}

/// Opens a page.
pub fn open(route: Route, cx: &mut App) {
    cx.session().update(cx, |session, cx| session.open(route, cx));
}

/// Opens the publishing sheet for a Mod, or the one that is open for it already.
pub fn publish(target: PublishTarget, cx: &mut App) {
    cx.session().update(cx, |_, cx| cx.emit(SessionEvent::PublishRequested(target)));
}

/// Opens the list of downloads. The window does it.
pub fn show_downloads(cx: &mut App) {
    cx.session().update(cx, |_, cx| cx.emit(SessionEvent::ShowDownloads));
}

/// Starts the import review of a finished download. The window does it and shows what goes wrong.
pub fn import_download(task_id: String, loader: Option<String>, cx: &mut App) {
    import_download_for(task_id, loader, None, cx);
}

/// The same for a download whose character is known.
pub fn import_download_for(task_id: String, loader: Option<String>, character: Option<String>, cx: &mut App) {
    cx.session().update(cx, |_, cx| cx.emit(SessionEvent::ImportDownload { task_id, loader, character }));
}

/// Makes a game current. The error is for the user.
pub async fn switch_game(id: String, cx: &mut AsyncApp) -> Result<()> {
    let session = cx.update(|cx| cx.session());
    let begun = session.update(cx, |session, cx| {
        let begin = session.switching.is_none() && session.active.as_deref() != Some(&id);
        if begin {
            session.switching = Some(id.clone());
            cx.notify();
        }
        begin
    });
    if !begun {
        return Ok(());
    }
    let result = task::attempt(move || games::game_switch(&id)).await;
    let list = task::attempt(|| games::game_list(true)).await;
    session.update(cx, |session, cx| {
        session.switching = None;
        if let Ok(list) = list {
            session.receive(list.games, list.active_game_id, cx);
        }
        cx.notify();
    });
    result.map(|_| ())
}
