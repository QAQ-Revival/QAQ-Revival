//! Where a game and its publisher's launcher are.

use std::path::PathBuf;

use qaqr_core::{
    api::games::{self, GAMES_CHANGED, GameInfo},
    error::Result,
    task,
};
use qaqr_ui::prelude::*;

use crate::{
    games::ClientVersion,
    registry::{SettingsPart, groups},
    status::handler,
    work::{act, reveal},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Work {
    Detect,
    Game,
    Launcher,
}

pub struct PathsPage {
    game: GameInfo,
    working: Option<Work>,
    client: Entity<ClientVersion>,
}

impl PathsPage {
    pub const FINDS: &[&str] = &["settings.game.executable", "settings.game.officialLauncher"];

    pub fn new(game: &GameInfo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            let mut changes = GAMES_CHANGED.stream();
            while changes.latest().await.is_some() {
                if this.update(cx, |page: &mut Self, cx| page.read(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self { game: game.clone(), working: None, client: cx.new(|cx| ClientVersion::new(game, window, cx)) }
    }

    /// The page shows a launcher that was found when none was picked, which only this call knows.
    fn read(&mut self, cx: &mut Context<Self>) {
        let id = self.game.id.clone();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || games::game_get_settings(Some(&id))).await;
            let _ = this.update(cx, |page, cx| {
                match result {
                    Ok(game) => page.game = game,
                    Err(error) => log::warn!("game settings: {error:#}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn work<T: Send + 'static>(
        &mut self,
        kind: Work,
        work: impl FnOnce(&str) -> Result<T> + Send + 'static,
        done: impl FnOnce(T) -> Option<String> + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.working.is_some() {
            return;
        }
        self.working = Some(kind);
        cx.notify();
        let id = self.game.id.clone();
        act(
            cx,
            move || work(&id),
            |page, value, cx| {
                page.working = None;
                if let Some(text) = value.and_then(done) {
                    Toast::new(text).success().show(cx);
                    page.read(cx);
                }
            },
        );
    }

    fn row(
        &self,
        kind: Work,
        id: &'static str,
        title: String,
        hint: String,
        path: &str,
        cx: &mut Context<Self>,
    ) -> PathRow {
        let path = PathBuf::from(path);
        let opened = path.clone();
        PathRow::new(id, title, Some(&path))
            .description(hint)
            .busy(self.working == Some(kind))
            .on_open(move |_, cx| reveal(opened.clone(), cx))
            .on_choose(handler(cx, move |page, _, cx| {
                let choose = match kind {
                    Work::Launcher => games::select_official_launcher_path,
                    _ => games::select_game_path,
                };
                let saved = |path: Option<PathBuf>| path.map(|_| t!("common.status.saved"));
                page.work(kind, move |id| choose(Some(id)), saved, cx);
            }))
    }
}

impl SettingsPart for PathsPage {
    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        if shown {
            self.read(cx);
        }
    }
}

impl Render for PathsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let game = &self.game;
        let hint = if game.id == "neverness-to-everness" {
            t!("settings.game.nteExecutableHint")
        } else {
            let program = Some(game.executable_hint.clone()).filter(|hint| !hint.is_empty());
            t!(
                "settings.game.executableHint",
                executableHint = program.unwrap_or_else(|| t!("settings.game.mainExecutable"))
            )
        };
        groups()
            .child(
                SettingGroup::new(t!("settings.game.paths"))
                    .action(
                        Button::new("detect", t!("settings.game.detectPaths"))
                            .small()
                            .icon(Lucide::ScanSearch)
                            .loading(self.working == Some(Work::Detect))
                            .disabled(self.working.is_some())
                            .on_click(cx.listener(|page, _, _, cx| {
                                page.work(Work::Detect, |id| games::auto_detect_paths(Some(id)), Some, cx);
                            })),
                    )
                    .child(self.row(
                        Work::Game,
                        "game-program",
                        t!("settings.game.executable"),
                        hint,
                        &game.game_path,
                        cx,
                    ))
                    .child(self.row(
                        Work::Launcher,
                        "official-launcher",
                        t!("settings.game.officialLauncher"),
                        t!("settings.game.officialLauncherHint"),
                        &game.official_launcher_path,
                        cx,
                    )),
            )
            .child(self.client.clone())
    }
}
