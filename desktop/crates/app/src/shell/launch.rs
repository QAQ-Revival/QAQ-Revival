//! Starting the game: one button for the way it was started last, the other ways and the loaders beside it.

use qaqr_core::{
    api::{
        arknights::arknights_check_bindings,
        games::{self, GameInfo, LaunchRequest},
    },
    games::definitions::ARKNIGHTS,
    prefs, task,
    view::{
        launch::{self, LaunchOption},
        loaders::LaunchLoaders,
    },
};
use qaqr_ui::prelude::*;

/// Messages about a start replace each other.
const MESSAGE: &str = "launch";
const BINDINGS_SHOWN: &str = "qaqm.arknights.bindingCheckShown";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Work {
    Starting(LaunchRequest),
    Switching,
}

pub struct Launch {
    work: Option<Work>,
    game: Option<String>,
    preferred: LaunchRequest,
}

impl Launch {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&cx.session(), |launch: &mut Self, _, cx| launch.follow_game(cx)).detach();
        let mut launch = Self { work: None, game: None, preferred: LaunchRequest::Direct };
        launch.follow_game(cx);
        launch
    }

    fn follow_game(&mut self, cx: &mut Context<Self>) {
        let game = cx.session().read(cx).game_id().map(str::to_owned);
        if self.game != game {
            self.preferred = game.as_deref().map(launch::preferred).unwrap_or_default();
            self.game = game;
            Toast::dismiss(MESSAGE, cx);
            if self.game.as_deref() == Some(ARKNIGHTS) {
                self.check_bindings(cx);
            }
        }
        cx.notify();
    }

    /// After a game update, says once which Arknights Mods a start will leave out.
    fn check_bindings(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let Ok(check) = task::attempt(|| Ok(arknights_check_bindings())).await else { return };
            let Some(notice) = check.notice.filter(|notice| !notice.is_empty()) else { return };
            if prefs::get(BINDINGS_SHOWN).as_deref() == Some(check.signature.as_str()) {
                return;
            }
            let _ = this.update(cx, |launch, cx| {
                if launch.game.as_deref() == Some(ARKNIGHTS) {
                    prefs::set(BINDINGS_SHOWN, check.signature);
                    Toast::new(notice).info().key(MESSAGE).sticky().show(cx);
                }
            });
        })
        .detach();
    }

    pub fn start(&mut self, request: LaunchRequest, cx: &mut Context<Self>) {
        let Some(game) = self.game.clone().filter(|_| self.work.is_none()) else { return };
        // The made-up profiles name the games of this PC.
        if crate::window::is_driven() {
            return Toast::new("a script drives the program: no game is started").warning().key(MESSAGE).show(cx);
        }
        self.work = Some(Work::Starting(request));
        Toast::dismiss(MESSAGE, cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let id = game.clone();
            let result = task::attempt(move || games::launch_game(request, Some(&id))).await;
            let _ = this.update(cx, |launch, cx| {
                launch.work = None;
                let shown = launch.game.as_ref() == Some(&game);
                match result {
                    Ok(done) => {
                        launch::remember(&game, request);
                        if shown {
                            launch.preferred = request;
                            if let Some(notice) = done.notice.filter(|notice| !notice.is_empty()) {
                                Toast::new(notice).info().key(MESSAGE).sticky().show(cx);
                            }
                        }
                    }
                    Err(error) if shown && !qaqr_core::error::is_canceled(&error) => launch.report(&error, cx),
                    Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn report(&self, error: &qaqr_core::error::Error, cx: &mut App) {
        let text = format!("{error:#}");
        let text = if text.is_empty() { t!("games.launch.checkPaths") } else { text };
        Toast::new(text)
            .danger()
            .key(MESSAGE)
            .sticky()
            .action(t!("navigation.gameSettings"), |_, cx| session::open(Route::GameSettings(Some("game-paths".into())), cx))
            .show(cx);
    }

    fn set_loader(&mut self, loader: String, enabled: bool, cx: &mut Context<Self>) {
        let Some(game) = self.game.clone().filter(|_| self.work.is_none()) else { return };
        self.work = Some(Work::Switching);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || games::game_set_loader_enabled(&game, &loader, enabled)).await;
            let _ = this.update(cx, |launch, cx| {
                launch.work = None;
                if let Err(error) = result {
                    launch.report(&error, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn menu(&self, others: Vec<LaunchOption>, loaders: LaunchLoaders, cx: &mut Context<Self>) -> Menu {
        let busy = self.work.is_some();
        let mut menu = Menu::new();
        if !loaders.switches.is_empty() {
            menu = menu.heading(t!("games.launch.loadersTitle")).items(loaders.switches.into_iter().map(|loader| {
                let (id, enabled) = (loader.id.clone(), loader.enabled);
                MenuItem::check(loader.label, enabled)
                    .keep_open()
                    .disabled(busy)
                    .on_click(cx.listener(move |launch, _, _, cx| launch.set_loader(id.clone(), !enabled, cx)))
            }));
            menu = menu.separator();
        }
        menu.items(others.into_iter().map(|option| {
            let symbol = if option.request == LaunchRequest::Official { Lucide::ExternalLink } else { Lucide::Play };
            MenuItem::new(option.label)
                .description(option.hint)
                .icon(symbol)
                .disabled(busy)
                .on_click(cx.listener(move |launch, _, _, cx| launch.start(option.request, cx)))
        }))
    }
}

impl Render for Launch {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let game: Option<GameInfo> = cx.session().read(cx).game().cloned();
        let switching = cx.session().read(cx).switching().is_some();
        let busy = self.work.is_some() || game.is_none() || switching;
        let game = game.unwrap_or_default();
        let mut options = launch::options(&game).to_vec();
        let place = options.iter().position(|option| option.request == self.preferred).unwrap_or(0);
        let main = options.remove(place);
        let starting = matches!(self.work, Some(Work::Starting(_)));
        let loaders = LaunchLoaders::new(&game);
        let request = main.request;
        let label = if starting { t!("games.launch.launching") } else { main.label };
        SplitButton::new("launch", label)
            .icon(Lucide::Play)
            .loading(starting)
            .disabled(busy)
            .tooltip(main.hint)
            .on_click(cx.listener(move |launch, _, _, cx| launch.start(request, cx)))
            .menu(
                t!("games.launch.moreOptions"),
                view_menu(cx, move |launch: &mut Self, _, cx| launch.menu(options.clone(), loaders.clone(), cx)),
            )
    }
}
