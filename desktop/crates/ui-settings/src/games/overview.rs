//! A loader at a glance: whether it is on, where its Mods are, and the program that repairs them.

use qaqr_core::{
    api::{
        games::{self, GameInfo, GameUpdate, ModLoaderInfo},
        imports,
        install::ComponentSource,
    },
    task,
};
use qaqr_ui::prelude::*;

use super::{arknights::loader::LoaderFiles, open_path};
use crate::{
    registry::{Head, SettingsPart, groups},
    status::{Acting, Acts, Status, act, handler, say},
};

struct Overview {
    game: GameInfo,
    fixer: Option<std::path::PathBuf>,
}

pub struct LoaderOverview {
    game_id: String,
    status: Entity<Status<Overview>>,
    /// The loader's own files, for Arknights.
    files: Option<Entity<LoaderFiles>>,
    acting: Acting,
}

impl Acts for LoaderOverview {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

/// The text that says which of the game's own settings a start changes.
fn adjusted(game_id: &str) -> Option<&'static str> {
    match game_id {
        "wuthering-waves" => Some("settings.adjustGame.wutheringWaves"),
        "genshin-impact" => Some("settings.adjustGame.genshin"),
        "zzz" => Some("settings.adjustGame.zenless"),
        _ => None,
    }
}

/// The loader this page belongs to: EFMI for Endfield, whose other loaders have pages of their own.
fn loader_of(game: &GameInfo) -> Option<&ModLoaderInfo> {
    game.mod_loaders.iter().find(|loader| if game.id == "endfield" { loader.id == "efmi" } else { loader.primary })
}

impl LoaderOverview {
    pub fn new(game: &GameInfo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let id = game.id.clone();
        let has_fixer = id != "arknights";
        let read = move || {
            let fixer = if has_fixer { imports::fix_get_exe_path(&id)? } else { None };
            Ok(Overview { game: games::game_get_settings(Some(&id))?, fixer })
        };
        Self {
            game_id: game.id.clone(),
            status: Status::new(&[] as &[ComponentSource], read, window, cx),
            files: (game.id == "arknights").then(|| cx.new(|cx| LoaderFiles::new(window, cx))),
            acting: Acting::default(),
        }
    }

    /// Runs an action and reads the page again.
    fn change<T: Send + 'static>(
        &mut self,
        id: &'static str,
        work: impl FnOnce(&str) -> qaqr_core::error::Result<Option<T>> + Send + 'static,
        said: impl FnOnce(&T) -> String + 'static,
        cx: &mut Context<Self>,
    ) {
        let game_id = self.game_id.clone();
        let work = task::attempt(move || work(&game_id));
        let done = move |page: &mut Self, result: Option<T>, cx: &mut Context<Self>| {
            if let Some(result) = result {
                say(said(&result), cx);
                page.status.update(cx, |status, cx| status.refresh(cx));
            }
        };
        act(self, id, work, done, cx);
    }

    fn switch(&mut self, loader: &ModLoaderInfo, enabled: bool, cx: &mut Context<Self>) {
        let (id, label) = (loader.id.clone(), loader.label.clone());
        let work = move |game: &str| games::game_set_loader_enabled(game, &id, enabled).map(Some);
        let said = move |_: &()| match enabled {
            true => t!("settings.loaders.enabled", loader = label),
            false => t!("settings.loaders.disabled", loader = label),
        };
        self.change("switch", work, said, cx);
    }

    fn switch_row(&self, game: &GameInfo, cx: &mut Context<Self>) -> Option<SettingRow> {
        let loader = loader_of(game).filter(|loader| loader.switchable)?.clone();
        let label = &loader.label;
        let mut row = SettingRow::new("loader", t!("settings.loaders.toggle", loader = label))
            .description(t!("settings.loaders.description", loader = label));
        // EFMI and EFMR take turns: switching one on parks the other.
        let other = game.mod_loaders.iter().find(|other| game.id == "endfield" && other.id == "efmr");
        if let Some(other) = other {
            let text = t!("settings.loaders.exclusive", loader = label, other = other.label);
            row = row.note(Tone::Neutral, text);
        }
        let (enabled, busy) = (loader.enabled, self.acting.is_busy());
        Some(row.control(
            Switch::new("loader", enabled)
                .disabled(busy)
                .on_change(cx.listener(move |page, enabled: &bool, _, cx| page.switch(&loader, *enabled, cx))),
        ))
    }
}

impl SettingsPart for LoaderOverview {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        head.description(t!("settings.game.loaderSummary")).action(
            Button::new("detect", t!("settings.game.detectPaths"))
                .icon(Lucide::ScanSearch)
                .loading(self.acting.is("detect"))
                .on_click(cx.listener(|page, _, _, cx| {
                    let work = |game: &str| games::auto_detect_paths(Some(game)).map(Some);
                    page.change("detect", work, String::clone, cx);
                })),
        )
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.acting.clear();
        self.status.update(cx, |status, cx| status.show(shown, cx));
        if let Some(files) = &self.files {
            files.update(cx, |files, cx| files.show(shown, cx));
        }
    }
}

impl Render for LoaderOverview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.status.read(cx);
        let failure = status.failure();
        let game = status.value().map(|status| status.game.clone());
        let fixer = status.value().and_then(|status| status.fixer.clone());
        // Until it was read, the list of games already knows the names and the loaders.
        let session = cx.session();
        let game = game.or_else(|| session.read(cx).all_games().iter().find(|game| game.id == self.game_id).cloned());
        let game = game.unwrap_or_default();
        let arknights = game.id == "arknights";
        let busy = self.acting.is_busy();

        let switch = self.switch_row(&game, cx);
        let mods = game.mod_folder_path.clone();
        let hint = if arknights { "arknights.settings.libraryHint" } else { "settings.game.modsFolderHint" };
        let mut folders = SettingGroup::new(t!("settings.game.paths")).child(
            PathRow::new("mods", t!("settings.game.modsFolder"), Some(game.mod_folder_path.as_ref()))
                .description(t!(hint))
                .busy(self.acting.is("mods"))
                .on_open(move |_, cx| open_path(mods.as_ref(), cx))
                .on_choose(handler(cx, |page, _, cx| {
                    let work = |game: &str| games::select_mods_folder(Some(game));
                    page.change("mods", work, |_| t!("common.status.saved"), cx);
                })),
        );
        if !arknights {
            let folder = fixer.as_ref().and_then(|file| file.parent()).map(|folder| folder.to_path_buf());
            folders = folders.child(
                PathRow::new("fixer", t!("settings.game.fixerExecutable"), fixer.as_deref())
                    .description(t!("settings.game.fixerHint"))
                    .busy(self.acting.is("fixer"))
                    .on_open(move |_, cx| {
                        if let Some(folder) = &folder {
                            open_path(folder, cx);
                        }
                    })
                    .on_choose(handler(cx, |page, _, cx| {
                        page.change("fixer", imports::fix_select_custom_exe, |_| t!("common.status.saved"), cx);
                    })),
            );
        }
        let adjust = adjusted(&game.id).map(|text| {
            SettingRow::new("adjust", t!("settings.adjustGame.title")).description(t!(text)).control(
                Switch::new("adjust", game.adjust_game_settings).disabled(busy).on_change(cx.listener(
                    |page, enabled: &bool, _, cx| {
                        let update = GameUpdate { adjust_game_settings: Some(*enabled), ..Default::default() };
                        let work = move |game: &str| games::game_update(game, &update).map(Some);
                        page.change("adjust", work, |_| t!("common.status.saved"), cx);
                    },
                )),
            )
        });
        let start = switch.into_iter().chain(adjust).collect::<Vec<_>>();

        groups()
            .children(self.acting.notice())
            .children(failure)
            .when(!start.is_empty(), |page| page.child(SettingGroup::new("").children(start)))
            .child(folders)
            .children(self.files.clone())
    }
}
