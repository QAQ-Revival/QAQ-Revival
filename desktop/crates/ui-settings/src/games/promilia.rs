//! APMI, the 3DMigoto loader of Azur Promilia, which the manager installs into its own data folder.

use qaqr_core::{
    api::games::{self, ApmiStatus, ComponentVersion, GameInfo, GameUpdate},
    task,
};
use qaqr_ui::prelude::*;

use super::{open_path, placeholder_rows};
use crate::{
    registry::{Head, SettingsPart, groups},
    status::{Acting, Acts, Status, act, say},
};

pub struct ApmiPage {
    game_id: String,
    status: Entity<Status<ApmiStatus>>,
    acting: Acting,
}

impl Acts for ApmiPage {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

fn component_row(
    id: &'static str,
    name: &str,
    hint: String,
    component: &ComponentVersion,
    tokens: &Tokens,
) -> SettingRow {
    let version = component.version.clone().unwrap_or_else(|| t!("common.status.notInstalled"));
    let build = component.build.clone().map(|build| {
        div().font_family(theme::FONT_MONO).text_size(text::TINY).text_color(tokens.fg3).child(build)
    });
    SettingRow::new(id, name.to_owned())
        .description(hint)
        .control(div().flex().items_baseline().gap(px(8.)).child(version).children(build))
}

impl ApmiPage {
    pub fn new(game: &GameInfo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            game_id: game.id.clone(),
            status: Status::new(&[], || Ok(games::apmi_status()), window, cx),
            acting: Acting::default(),
        }
    }

    fn install(&mut self, cx: &mut Context<Self>) {
        let done = |page: &mut Self, status, cx: &mut Context<Self>| {
            page.status.update(cx, |shown, cx| shown.publish(status, cx));
            say(t!("settings.apmi.installed"), cx);
        };
        act(self, "install", task::attempt(games::apmi_install), done, cx);
    }

    /// APMI reads its own folder only, so another one from elsewhere is put back.
    fn restore_folder(&mut self, mods: String, cx: &mut Context<Self>) {
        let game_id = self.game_id.clone();
        let update = GameUpdate { mod_folder_path: Some(mods), ..Default::default() };
        let done = |page: &mut Self, _, cx: &mut Context<Self>| {
            page.status.update(cx, |status, cx| status.refresh(cx));
            say(t!("common.status.saved"), cx);
        };
        act(self, "mods", task::attempt(move || games::game_update(&game_id, &update)), done, cx);
    }
}

impl SettingsPart for ApmiPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        head.description(t!("settings.apmi.summary")).action(
            Button::new("detect", t!("settings.loaders.detectAgain"))
                .icon(Lucide::RefreshCw)
                .loading(self.status.read(cx).is_reading())
                .on_click(cx.listener(|page, _, _, cx| page.status.update(cx, |status, cx| status.refresh(cx)))),
        )
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.acting.clear();
        self.status.update(cx, |status, cx| status.show(shown, cx));
    }
}

impl Render for ApmiPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let status = self.status.read(cx);
        let page = groups().children(self.acting.notice()).children(status.failure());
        let Some(status) = status.value().cloned() else {
            return page.when(status.is_loading(), |page| page.child(placeholder_rows(5)));
        };
        let busy = self.acting.is_busy();
        let elsewhere = status.checks.iter().any(|check| check.id == "mods" && !check.ok);
        // The right Mods folder is shown below already.
        let checks: Vec<_> = status.checks.iter().filter(|check| check.id != "mods" || elsewhere).collect();
        let install = (!status.installed || status.outdated).then(|| {
            let (title, hint, action) = match status.installed {
                true => ("settings.apmi.update", "settings.apmi.updateHint", "common.actions.update"),
                false => ("settings.apmi.install", "settings.apmi.installHint", "common.actions.install"),
            };
            SettingGroup::new("").child(
                SettingRow::new("install", t!(title)).description(t!(hint)).control(
                    Button::new("install", t!(action))
                        .primary()
                        .loading(self.acting.is("install"))
                        .disabled(busy)
                        .on_click(cx.listener(|page, _, _, cx| page.install(cx))),
                ),
            )
        });
        let state = (!checks.is_empty()).then(|| {
            let title = match checks.iter().all(|check| check.ok) {
                true => t!("settings.loaders.ready", loader = "APMI"),
                false => t!("settings.loaders.needsCheck", loader = "APMI"),
            };
            let list = checks.iter().fold(CheckList::new(), |list, check| {
                list.item(check.ok, format!("{}：{}", check.title, check.message))
            });
            SettingGroup::new(title).child(div().py(px(10.)).child(list))
        });
        let components = status.installed.then(|| {
            SettingGroup::new(t!("settings.game.components"))
                .child(component_row(
                    "runtime",
                    "XXMI-Libs",
                    t!("settings.apmi.runtimeHint"),
                    &status.runtime,
                    &tokens,
                ))
                .child(component_row("core", "APMI-Package", t!("settings.apmi.coreHint"), &status.core, &tokens))
        });
        let session = cx.session();
        let game = session.read(cx).all_games().iter().find(|game| game.id == self.game_id).cloned();
        let own = status.paths.mods.clone();
        let mods = game.map(|game| game.mod_folder_path.into()).filter(|_| elsewhere).unwrap_or_else(|| own.clone());
        let (root, open_mods) = (status.paths.root.clone(), mods.clone());
        let mut mods_row = PathRow::new("mods", t!("settings.game.modsFolder"), Some(mods.as_path()))
            .description(t!("settings.apmi.modsFolderHint"))
            .on_open(move |_, cx| open_path(&open_mods, cx));
        if elsewhere {
            let own = own.display().to_string();
            mods_row = mods_row.action(
                Button::new("own-mods", t!("common.actions.restoreDefault"))
                    .loading(self.acting.is("mods"))
                    .disabled(busy)
                    .on_click(cx.listener(move |page, _, _, cx| page.restore_folder(own.clone(), cx))),
            );
        }
        let folders = SettingGroup::new(t!("settings.apmi.folders"))
            .child(
                PathRow::new("root", t!("settings.apmi.dataFolder"), Some(status.paths.root.as_path()))
                    .description(t!("settings.apmi.dataFolderHint"))
                    .on_open(move |_, cx| open_path(&root, cx)),
            )
            .child(mods_row);
        page.children(install).children(state).children(components).child(folders)
    }
}
