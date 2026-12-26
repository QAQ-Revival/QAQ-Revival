//! Playing the official clients through Steam, so that Steam counts the time.

use qaqr_core::{
    api::games::{
        self, ChannelId, GameInfo, LaunchMethod, SteamBridgeChange, SteamBridgeOptions, SteamBridgeStatus,
        SteamGameStatus,
    },
    error::Result,
    task,
};
use qaqr_ui::prelude::*;

use super::placeholder_rows;
use crate::{
    registry::{Head, SettingsPart, groups},
    status::{Acting, Acts, Status, act, handler, say},
};

pub struct SteamPage {
    game_id: String,
    status: Entity<Status<SteamBridgeStatus>>,
    /// Choices made on the page and not applied yet.
    draft: Option<SteamBridgeOptions>,
    acting: Acting,
}

impl Acts for SteamPage {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

/// What the bridge needs, with what was found.
fn requirements(game: &SteamGameStatus) -> [(bool, String, String); 4] {
    let library = match (game.account_known, game.owned) {
        (true, true) => t!("settings.steam.gameOwned"),
        (true, false) => t!("settings.steam.addToLibrary"),
        (false, _) => game.account_error.clone().unwrap_or_else(|| t!("settings.steam.noLibrary")),
    };
    let steam = if game.steam_installed() { "detected" } else { "notDetected" };
    let client = match game.client_ready {
        true => t!("settings.steam.ready"),
        false => game.client_status.clone().unwrap_or_else(|| t!("settings.steam.gamePathRequired")),
    };
    let version = if game.metadata_ready {
        t!("settings.steam.cacheAvailable")
    } else {
        game.metadata_error.clone().unwrap_or_else(|| t!("settings.steam.refreshMetadataHint"))
    };
    [
        (game.steam_installed(), "Steam".into(), t!(format!("settings.steam.{steam}"))),
        (game.account_known && game.owned, t!("settings.steam.library"), library),
        (game.client_ready, t!("settings.steam.client"), client),
        (game.metadata_ready, t!("settings.steam.version"), version),
    ]
}

impl SteamPage {
    pub fn new(game: &GameInfo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let id = game.id.clone();
        Self {
            game_id: game.id.clone(),
            status: Status::new(&[], move || games::steam_bridge_status(&id, None), window, cx),
            draft: None,
            acting: Acting::default(),
        }
    }

    fn options(&self, cx: &App) -> SteamBridgeOptions {
        let saved = || self.status.read(cx).value().map(|status| status.game.options.clone());
        self.draft.clone().or_else(saved).unwrap_or_default()
    }

    fn edit(&mut self, edit: impl FnOnce(&mut SteamBridgeOptions), cx: &mut Context<Self>) {
        let mut options = self.options(cx);
        edit(&mut options);
        self.draft = Some(options);
        cx.notify();
    }

    /// Looks again with the choices on the page.
    fn detect(&mut self, cx: &mut Context<Self>) {
        let (game_id, options) = (self.game_id.clone(), self.options(cx));
        let work = task::attempt(move || games::steam_bridge_status(&game_id, Some(&options)));
        let done = |page: &mut Self, status, cx: &mut Context<Self>| {
            page.status.update(cx, |shown, cx| shown.publish(status, cx));
        };
        act(self, "detect", work, done, cx);
    }

    /// Changes the bridge. Whatever came of it, the state is read again.
    fn change(
        &mut self,
        id: &'static str,
        work: impl FnOnce(&str) -> Result<Option<SteamBridgeChange>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let game_id = self.game_id.clone();
        let work = task::attempt(move || {
            let result = work(&game_id);
            Ok((result, games::steam_bridge_status(&game_id, None)))
        });
        type Outcome = (Result<Option<SteamBridgeChange>>, Result<SteamBridgeStatus>);
        let done = |page: &mut Self, (result, status): Outcome, cx: &mut Context<Self>| {
            match result {
                Ok(None) => return,
                Ok(Some(change)) => {
                    if let Some(message) = change.message {
                        say(message, cx);
                    }
                    if !change.warnings.is_empty() {
                        page.acting.fail(change.warnings.join("；"));
                    }
                }
                Err(error) => page.acting.fail(format!("{error:#}")),
            }
            page.draft = None;
            if let Ok(status) = status {
                page.status.update(cx, |shown, cx| shown.publish(status, cx));
            }
        };
        act(self, id, work, done, cx);
    }

    fn apply(&mut self, all: bool, cx: &mut Context<Self>) {
        let options = self.options(cx);
        let id = if all { "apply-all" } else { "apply" };
        self.change(id, move |game| games::steam_bridge_apply(game, &options, all), cx);
    }

    fn choose_launcher(&mut self, cx: &mut Context<Self>) {
        let game_id = self.game_id.clone();
        let work = task::attempt(move || games::steam_bridge_select_launcher(&game_id));
        let done = |page: &mut Self, launcher: Option<String>, cx: &mut Context<Self>| {
            if launcher.is_some() {
                page.edit(|options| options.launcher = launcher, cx);
            }
        };
        act(self, "launcher", work, done, cx);
    }

    fn open_library(&mut self, cx: &mut Context<Self>) {
        let game_id = self.game_id.clone();
        let app_id = self.status.read(cx).value().and_then(|status| status.game.app_id);
        let work = task::attempt(move || games::steam_bridge_open_library(&game_id, app_id));
        act(self, "library", work, |_, (), _| {}, cx);
    }

    fn state(&self, game: &SteamGameStatus, cx: &mut Context<Self>) -> SettingGroup {
        let requirements = requirements(game);
        let title = match (game.installed, game.phase.as_deref()) {
            (true, Some("enabled")) => t!("settings.steam.configured"),
            (true, _) => t!("settings.steam.incompleteHint"),
            (false, _) => t!("settings.steam.title"),
        };
        let list = requirements.into_iter().fold(CheckList::new(), |list, (ok, name, detail)| {
            list.item(ok, format!("{name}：{detail}"))
        });
        SettingGroup::new(title)
            .action(
                Button::new("detect", t!("settings.steam.detectAgain"))
                    .ghost()
                    .small()
                    .loading(self.acting.is("detect"))
                    .disabled(self.acting.is_busy())
                    .on_click(cx.listener(|page, _, _, cx| page.detect(cx))),
            )
            .child(div().py(px(10.)).child(list))
    }

    fn choices(&self, game: &SteamGameStatus, cx: &mut Context<Self>) -> SettingGroup {
        let options = self.options(cx);
        let method = options.launch_method.unwrap_or_default();
        let managed = options.qaqr_steam_managed.unwrap_or(false);
        let launcher = options.launcher.clone().unwrap_or_default();
        let not_found = || t!("settings.steam.notDetected");
        let mut group = SettingGroup::new(t!("settings.steam.options")).child(
            SettingRow::new("method", t!("settings.steam.launchMode"))
                .description(t!("settings.steam.launchDescription"))
                .control(
                    Segmented::new("method", method)
                        .option(LaunchMethod::Qaqr, qaqr_core::APP_NAME)
                        .hint(t!("settings.steam.currentManager"))
                        .option(LaunchMethod::Official, t!("settings.steam.officialLauncher"))
                        .hint(t!("settings.steam.officialLauncherHint"))
                        .on_change(cx.listener(|page, method: &LaunchMethod, _, cx| {
                            page.edit(|options| options.launch_method = Some(*method), cx);
                        })),
                ),
        );
        if self.game_id == "endfield" {
            group = group.child(
                SettingRow::new("channel", t!("settings.steam.endfieldServer")).control(
                    Segmented::new("channel", options.channel_id.unwrap_or_default())
                        .option(ChannelId::Official, t!("settings.steam.officialServer"))
                        .option(ChannelId::Bilibili, t!("settings.steam.bilibiliServer"))
                        .on_change(cx.listener(|page, channel: &ChannelId, _, cx| {
                            page.edit(|options| options.channel_id = Some(*channel), cx);
                        })),
                ),
            );
        }
        if method == LaunchMethod::Qaqr {
            let hint = if managed { "managedSessionHint" } else { "independentSessionHint" };
            group = group.child(
                SettingRow::new("managed", t!("settings.steam.managedSession"))
                    .description(t!(format!("settings.steam.{hint}")))
                    .control(Switch::new("managed", managed).on_change(cx.listener(|page, on: &bool, _, cx| {
                        page.edit(|options| options.qaqr_steam_managed = Some(*on), cx);
                    }))),
            );
        }
        group
            .child(
                SettingRow::new("sync", t!("settings.steam.autoSync"))
                    .description(t!("settings.steam.autoSyncHint"))
                    .control(Switch::new("sync", options.auto_sync != Some(false)).on_change(cx.listener(
                        |page, on: &bool, _, cx| page.edit(|options| options.auto_sync = Some(*on), cx),
                    ))),
            )
            .child(
                PathRow::new("launcher", t!("settings.steam.officialLauncher"), Some(launcher.as_ref()))
                    .description(t!("settings.steam.detectLauncherHint"))
                    .placeholder(not_found())
                    .busy(self.acting.is("launcher"))
                    .on_choose(handler(cx, |page, _, cx| page.choose_launcher(cx))),
            )
            .child(
                PathRow::new("game", t!("settings.game.executable"), game.game_path.as_ref().map(|path| path.as_ref()))
                    .description(t!("settings.steam.gameExecutableHint"))
                    .placeholder(not_found()),
            )
    }

    fn actions(&self, game: &SteamGameStatus, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.acting.is_busy();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(
                Button::new("apply", t!("settings.steam.applyCurrent"))
                    .primary()
                    .loading(self.acting.is("apply"))
                    .disabled(busy)
                    .on_click(cx.listener(|page, _, _, cx| page.apply(false, cx))),
            )
            .child(
                Button::new("apply-all", t!("settings.steam.applyReady"))
                    .loading(self.acting.is("apply-all"))
                    .disabled(busy)
                    .on_click(cx.listener(|page, _, _, cx| page.apply(true, cx))),
            )
            .child(div().flex_1())
            .child(
                Button::new("restore", t!("settings.steam.restoreCurrent"))
                    .icon(Lucide::Undo2)
                    .loading(self.acting.is("restore"))
                    .disabled(busy || !game.installed)
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.change("restore", games::steam_bridge_restore, cx);
                    })),
            )
    }
}

impl SettingsPart for SteamPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        head.description(t!("settings.steam.description")).action(
            Button::new("library", t!("settings.steam.openLibrary"))
                .icon(Lucide::ExternalLink)
                .loading(self.acting.is("library"))
                .on_click(cx.listener(|page, _, _, cx| page.open_library(cx))),
        )
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.acting.clear();
        self.status.update(cx, |status, cx| status.show(shown, cx));
    }
}

impl Render for SteamPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.status.read(cx);
        let page = groups().children(self.acting.notice()).children(status.failure());
        let Some(status) = status.value().cloned() else {
            return page.when(status.is_loading(), |page| page.child(placeholder_rows(6)));
        };
        let game = &status.game;
        let automation = status.automation.as_ref();
        let message = automation.and_then(|last| last.message.clone()).map(|text| Notice::new(Tone::Info, text));
        let warnings = automation.map(|last| last.warnings.join("；")).filter(|text| !text.is_empty());
        let error = game.error.clone().or_else(|| automation.and_then(|last| last.error.clone()));
        page.children(error.map(|error| Notice::new(Tone::Danger, error)))
            .children(warnings.map(|text| Notice::new(Tone::Warning, text)))
            .children(message)
            .child(self.state(game, cx))
            .child(self.choices(game, cx))
            .child(self.actions(game, cx))
    }
}
