//! How the program starts and closes, where downloads go, and which games are shown.

use qaqr_core::api::{
    desktop::{self, CloseBehavior, Settings},
    downloads::{self, DownloadSettings},
    games,
    maintenance::{self, RandomLaunch},
};
use qaqr_core::i18n;
use qaqr_ui::prelude::*;

use crate::{
    registry::{SettingsPart, groups},
    status::handler,
    work::{Loaded, act, read, reveal},
};

struct Basics {
    settings: Settings,
    random: RandomLaunch,
    downloads: DownloadSettings,
}

#[derive(Default)]
pub struct BasicsPage {
    data: Loaded<Basics>,
    choosing: bool,
    /// The game that is being hidden or shown.
    hiding: Option<String>,
}

impl BasicsPage {
    pub const FINDS: &[&str] = &[
        "settings.window.closeBehavior",
        "settings.randomLaunch.manager",
        "settings.downloadStorage.directory",
        "desktop.settings.server",
        "settings.gameVisibility.title",
    ];

    fn read(&mut self, cx: &mut Context<Self>) {
        let work = || {
            Ok(Basics {
                settings: desktop::get_config(),
                random: maintenance::random_launch_settings(),
                downloads: downloads::get_download_settings(),
            })
        };
        read(cx, work, |page| &mut page.data);
    }

    /// Shows a choice at once and saves it. What is saved is read again when that fails.
    fn change(
        &mut self,
        show: impl FnOnce(&mut Basics),
        save: impl FnOnce() -> qaqr_core::error::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if let Some(data) = self.data.get_mut() {
            show(data);
        }
        cx.notify();
        act(cx, save, |page, saved, cx| {
            if saved.is_none() {
                page.read(cx);
            }
        });
    }

    fn set_close(&mut self, behavior: &CloseBehavior, _: &mut Window, cx: &mut Context<Self>) {
        let behavior = *behavior;
        self.change(|data| data.settings.close_behavior = behavior, move || desktop::set_close_behavior(behavior), cx);
    }

    fn set_random(&mut self, manager: &bool, _: &mut Window, cx: &mut Context<Self>) {
        let Some(data) = self.data.get_mut() else { return };
        data.random.manager = *manager;
        let settings = data.random;
        cx.notify();
        act(
            cx,
            move || maintenance::update_random_launch_settings(settings),
            |page, saved, cx| match saved {
                Some(()) => Toast::new(t!("settings.randomLaunch.managerRestart")).success().show(cx),
                None => page.read(cx),
            },
        );
    }

    fn set_language(&mut self, language: &String, _: &mut Window, cx: &mut Context<Self>) {
        let (shown, language) = (language.clone(), language.clone());
        self.change(|data| data.settings.language = shown, move || desktop::i18n_set_language(&language), cx);
    }

    fn set_server(&mut self, address: String, cx: &mut Context<Self>) {
        let developer = cx.session().read(cx).developer_mode();
        act(
            cx,
            move || desktop::set_server_url(&address, developer),
            |page, saved, cx| match (saved, page.data.get_mut()) {
                (Some(address), Some(data)) => {
                    data.settings.server_url = address;
                    Toast::new(t!("common.status.saved")).success().show(cx);
                }
                _ => page.read(cx),
            },
        );
    }

    fn choose_folder(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.choosing, true) {
            return;
        }
        act(cx, downloads::select_download_cache_dir, |page, chosen, _| {
            page.choosing = false;
            if let (Some(Some(chosen)), Some(data)) = (chosen, page.data.get_mut()) {
                data.downloads = chosen;
            }
        });
        cx.notify();
    }

    fn reset_folder(&mut self, cx: &mut Context<Self>) {
        act(cx, downloads::reset_download_cache_dir, |page, settings, _| {
            if let (Some(settings), Some(data)) = (settings, page.data.get_mut()) {
                data.downloads = settings;
            }
        });
    }

    fn hide(&mut self, id: String, hidden: bool, cx: &mut Context<Self>) {
        if self.hiding.is_some() {
            return;
        }
        let next = cx.session().read(cx).games().find(|game| game.id != id).map(|game| game.id.clone());
        self.hiding = Some(id.clone());
        cx.notify();
        act(cx, move || games::game_set_hidden(&id, hidden, next.as_deref()), |page, _, _| page.hiding = None);
    }

    fn window(&self, data: &Basics, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let languages = i18n::available();
        SettingGroup::new(t!("settings.window.title"))
            .when(languages.len() > 1, |group| {
                let choice = languages
                    .into_iter()
                    .fold(Select::new("language", data.settings.language.clone()), |choice, (code, name)| {
                        choice.option(code.to_owned(), name)
                    });
                group.child(
                    SettingRow::new("language-row", t!("desktop.settings.language"))
                        .control(choice.on_change(cx.listener(Self::set_language))),
                )
            })
            .child(
                SettingRow::new("close", t!("settings.window.closeBehavior")).control(
                    Segmented::new("close-behavior", data.settings.close_behavior)
                        .option(CloseBehavior::Ask, t!("settings.window.askEveryTime"))
                        .option(CloseBehavior::Minimize, t!("settings.window.minimizeToTray"))
                        .hint(t!("settings.window.trayDescription"))
                        .option(CloseBehavior::Quit, t!("settings.window.exit"))
                        .on_change(cx.listener(Self::set_close)),
                ),
            )
            .child(
                SettingRow::new("random", t!("settings.randomLaunch.manager"))
                    .description(t!("settings.randomLaunch.managerHint"))
                    .control(
                        Switch::new("random-manager", data.random.manager).on_change(cx.listener(Self::set_random)),
                    ),
            )
    }

    fn network(&self, data: &Basics, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let folder = data.downloads.cache_dir.clone();
        let usual = qaqr_core::net::qaqm::DEFAULT_SERVER_URL;
        let address = data.settings.server_url.clone();
        SettingGroup::new(t!("desktop.settings.downloads"))
            .child(
                PathRow::new("downloads", t!("settings.downloadStorage.directory"), Some(&folder))
                    .description(t!("settings.downloadStorage.description"))
                    .busy(self.choosing)
                    .on_open(move |_, cx| reveal(folder.clone(), cx))
                    .on_choose(handler(cx, |page, _, cx| page.choose_folder(cx)))
                    .when(!data.downloads.is_default, |row| {
                        row.action(
                            Button::new("downloads-reset", t!("common.actions.restoreDefault"))
                                .on_click(cx.listener(|this, _, _, cx| this.reset_folder(cx))),
                        )
                    }),
            )
            .child(
                SettingRow::new("server", t!("desktop.settings.server"))
                    .description(t!("desktop.settings.serverHint"))
                    .when(address != usual, |row| {
                        row.control(
                            Button::new("server-reset", t!("common.actions.restoreDefault"))
                                .ghost()
                                .on_click(cx.listener(|this, _, _, cx| this.set_server(String::new(), cx))),
                        )
                    })
                    .control(TextField::new("server-url", address).width(px(300.)).placeholder(usual).on_commit(
                        cx.listener(|this, address: &SharedString, _, cx| {
                            this.set_server(address.to_string(), cx);
                        }),
                    )),
            )
    }

    /// Every game as a chip; the marked ones are in the rail.
    fn visible_games(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let session = cx.session();
        let session = session.read(cx);
        let last = session.games().count() <= 1;
        let games: Vec<_> =
            session.all_games().iter().map(|game| (game.id.clone(), game.name.clone(), !game.hidden)).collect();
        SettingGroup::new(t!("settings.gameVisibility.title"))
            .description(t!("settings.gameVisibility.description"))
            .child(chips().py(px(12.)).children(games.into_iter().map(|(id, name, shown)| {
                let keep = shown && last;
                Chip::new(SharedString::from(id.clone()), name)
                    .selected(shown)
                    .disabled(keep || self.hiding.as_ref() == Some(&id))
                    .when(shown, |chip| chip.icon(Lucide::Check))
                    .on_click(cx.listener(move |this, _, _, cx| this.hide(id.clone(), shown, cx)))
            })))
    }
}

impl SettingsPart for BasicsPage {
    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        if shown {
            self.read(cx);
        }
    }
}

impl Render for BasicsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(data) = self.data.get() else {
            return self.data.placeholder(handler(cx, |page, _, cx| page.read(cx)));
        };
        groups()
            .child(self.window(data, cx))
            .child(self.network(data, cx))
            .child(self.visible_games(cx))
            .into_any_element()
    }
}
