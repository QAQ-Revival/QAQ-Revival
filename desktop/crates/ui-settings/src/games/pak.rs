//! The loader of a game whose Mods are Unreal packages: the user's Aurora, which the manager starts without a window.
//! The Mods stay in the library and are in the game's folder only while the game runs.

use qaqr_core::{
    api::games::{self, GameInfo, PakStatus},
    error::Result,
    task,
};
use qaqr_ui::prelude::*;

use super::placeholder_rows;
use crate::{
    registry::{Head, SettingsPart, groups},
    status::{Acting, Acts, Status, act, handler, say},
};

pub struct PakPage {
    game_id: String,
    status: Entity<Status<PakStatus>>,
    acting: Acting,
}

impl Acts for PakPage {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

/// What a start needs, the problem in the core's words where it found one.
fn facts(status: &PakStatus) -> Vec<(bool, String)> {
    let own = [
        ("client", t!("settings.pak.client"), status.client.found, {
            let region = Some(&status.client.region).filter(|region| !region.is_empty());
            let region = region.map(|region| t!(format!("games.updates.regions.{region}")));
            let parts = [region.unwrap_or_default(), status.client.version.clone()];
            parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
        }),
        ("loader", "Aurora".to_owned(), status.loader.found, String::new()),
        ("mods", "Mod".to_owned(), true, {
            t!("settings.pak.modCount", enabled = status.mods.enabled, total = status.mods.total)
        }),
    ];
    let known: Vec<_> = own.iter().map(|(id, ..)| *id).collect();
    let mut facts: Vec<_> = own
        .into_iter()
        .map(|(id, title, found, detail)| {
            let problem = status.checks.iter().find(|check| check.id == id && !check.ok);
            let message = match problem {
                Some(check) => check.message.clone(),
                None if !found => t!("settings.pak.missing"),
                None if detail.is_empty() => t!("settings.pak.found"),
                None => detail,
            };
            (found && problem.is_none(), format!("{title}：{message}"))
        })
        .collect();
    let others = status.checks.iter().filter(|check| !check.ok && !known.contains(&check.id.as_str()));
    facts.extend(others.map(|check| (false, format!("{}：{}", check.title, check.message))));
    facts
}

impl PakPage {
    pub fn new(game: &GameInfo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let id = game.id.clone();
        Self {
            game_id: game.id.clone(),
            status: Status::new(&[], move || games::pak_status(&id), window, cx),
            acting: Acting::default(),
        }
    }

    /// Runs an action and reads the page again. Nothing is said when the user backed out of it.
    fn change<T: Send + 'static>(
        &mut self,
        id: &'static str,
        work: impl FnOnce(&str) -> Result<Option<T>> + Send + 'static,
        said: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let game_id = self.game_id.clone();
        let done = move |page: &mut Self, result: Option<T>, cx: &mut Context<Self>| {
            page.status.update(cx, |status, cx| status.refresh(cx));
            if let (Some(_), Some(said)) = (result, said) {
                say(said, cx);
            }
        };
        act(self, id, task::attempt(move || work(&game_id)), done, cx);
    }
}

impl SettingsPart for PakPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        head.description(t!("settings.pak.summary")).action(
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

impl Render for PakPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.status.read(cx);
        let page = groups().children(self.acting.notice()).children(status.failure());
        let Some(status) = status.value().cloned() else {
            return page.when(status.is_loading(), |page| page.child(placeholder_rows(5)));
        };
        let busy = self.acting.is_busy();
        let facts = facts(&status);
        let title = match facts.iter().all(|(ok, _)| *ok) {
            true => t!("settings.loaders.ready", loader = "Pak"),
            false => t!("settings.loaders.needsCheck", loader = "Pak"),
        };
        let list = facts.into_iter().fold(CheckList::new(), |list, (ok, text)| list.item(ok, text));
        let saved = || Some(t!("common.status.saved"));

        let mut program = PathRow::new("aurora", "Aurora.exe", Some(status.loader.path.as_path()))
            .description(t!("settings.pak.programHint"))
            .busy(self.acting.is("loader"))
            .on_choose(handler(cx, move |page, _, cx| {
                page.change("loader", games::pak_select_loader, saved(), cx);
            }));
        if status.loader.custom {
            program = program.action(
                Button::new("found", t!("settings.pak.useDetected")).disabled(busy).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.change("loader", |game| games::pak_reset_loader(game).map(Some), saved(), cx);
                    },
                )),
            );
        }
        // The way to get the loader is the page's main action only while it is missing.
        let releases = Button::new("releases", t!("settings.pak.openReleases")).icon(Lucide::ExternalLink).on_click(
            cx.listener(|page, _, _, cx| {
                page.change("page", |game| games::pak_open_loader_page(game).map(Some), None, cx);
            }),
        );
        let mut aurora = SettingGroup::new("Aurora");
        if status.loader.found {
            aurora = aurora.action(releases.ghost().small());
        } else {
            aurora = aurora.child(
                SettingRow::new("get", t!("settings.pak.getAurora"))
                    .description(t!("settings.pak.getAuroraHint"))
                    .control(releases.primary()),
            );
        }

        let session = &status.session;
        let (tone, left) = match (session.running, session.deployed) {
            (true, _) => (Tone::Neutral, t!("settings.pak.leftoversRunning")),
            (false, 0) => (Tone::Neutral, t!("settings.pak.leftoversNone")),
            (false, count) => (Tone::Warning, t!("settings.pak.leftoversCount", count = count)),
        };
        let mut leftovers = SettingRow::new("leftovers", t!("settings.pak.leftovers"));
        leftovers = if tone == Tone::Neutral { leftovers.description(left) } else { leftovers.note(tone, left) };
        let folders = SettingGroup::new(t!("settings.pak.folders"))
            .child(
                PathRow::new("mods", t!("settings.game.modsFolder"), Some(status.mods.root.as_path()))
                    .description(t!("settings.pak.modsFolderHint"))
                    .busy(self.acting.is("mods"))
                    // The folder may have to be made first.
                    .on_open(handler(cx, |page, _, cx| {
                        page.change("open", |game| games::pak_open_mods_folder(game).map(Some), None, cx);
                    }))
                    .on_choose(handler(cx, move |page, _, cx| {
                        page.change("mods", |game| games::select_mods_folder(Some(game)), saved(), cx);
                    })),
            )
            .child(leftovers.control(
                Button::new("restore", t!("settings.pak.restore"))
                    .loading(self.acting.is("restore"))
                    .disabled(busy || session.running || session.deployed == 0)
                    .on_click(cx.listener(|page, _, _, cx| {
                        let said = Some(t!("settings.pak.restored"));
                        page.change("restore", |game| games::pak_restore_game(game).map(Some), said, cx);
                    })),
            ));
        page.child(SettingGroup::new(title).child(div().py(px(10.)).child(list)))
            .child(aurora.child(program))
            .child(folders)
            .child(Notice::new(Tone::Warning, t!("settings.pak.risk")))
    }
}
