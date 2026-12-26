//! EFMR at a glance: whether it is on, up to date and ready.

use qaqr_core::{
    api::{
        endfield::{self, EfmrStatus, OptionField},
        games::{self, ModLoaderInfo},
    },
    error::Result,
};
use qaqr_ui::prelude::*;

use super::{
    runtime::RuntimeRecord,
    state::{Efmr, placeholder},
};
use crate::{
    games::{
        client::{check_button, last_checked},
        open_path, source_button,
    },
    registry::{Head, SettingsPart, groups},
    status::{Acting, Acts, act, say},
    versions::{Component, ForkRelease, VersionRow, VersionState},
};

const SOURCE: &str = "https://github.com/Mira-Tools/EFMR";

fn text(key: &str) -> String {
    t!(format!("settings.efmr.{key}"))
}

pub struct OverviewPage {
    efmr: Entity<Efmr>,
    record: Entity<RuntimeRecord>,
    acting: Acting,
}

impl Acts for OverviewPage {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

impl OverviewPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let updates = cx.updates();
        cx.observe(&updates, |_, _, cx| cx.notify()).detach();
        Self { efmr: Efmr::of(window, cx), record: cx.new(|_| RuntimeRecord::default()), acting: Acting::default() }
    }

    /// A change of any loader keeps the others from being changed. A check for updates does not.
    fn busy(&self, cx: &App) -> bool {
        self.acting.is_busy() || cx.updates().read(cx).working().is_some()
    }

    /// Changes the loader's files or its switch, one change at a time for all loaders, and reads EFMR again.
    fn change<T: Send + 'static>(
        &mut self,
        id: &'static str,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        said: impl FnOnce(&T) -> String + 'static,
        cx: &mut Context<Self>,
    ) {
        let work = updates::perform("efmr", work, cx);
        let done = move |page: &mut Self, result: T, cx: &mut Context<Self>| {
            say(said(&result), cx);
            page.refresh(cx);
        };
        act(self, id, work, done, cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let status = self.efmr.read(cx).status.clone();
        status.update(cx, |status, cx| status.refresh(cx));
    }

    fn switch(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let game = cx.session().read(cx).game_id().unwrap_or("endfield").to_owned();
        let key = if enabled { "settings.loaders.enabled" } else { "settings.loaders.disabled" };
        let work = move || games::game_set_loader_enabled(&game, "efmr", enabled);
        self.change("switch", work, move |()| t!(key, loader = "EFMR"), cx);
    }

    fn install(&mut self, cx: &mut Context<Self>) {
        self.change("install", endfield::efmr_install, |_| text("installed"), cx);
    }

    fn update(&mut self, cx: &mut Context<Self>) {
        let said = |update: &endfield::EfmrUpdate| {
            let key = if update.applied { "updated" } else { "downloaded" };
            t!(format!("settings.efmr.{key}"), version = update.updated.as_deref().unwrap_or("—"))
        };
        self.change("update", endfield::efmr_update, said, cx);
    }

    /// The switch, and beside it whatever keeps EFMR from working.
    fn state(&self, status: &EfmrStatus, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let busy = self.busy(cx);
        let game = cx.session().read(cx).game().cloned().unwrap_or_default();
        let find = |id: &str| game.mod_loaders.iter().find(|loader: &&ModLoaderInfo| loader.id == id).cloned();
        let mut group = SettingGroup::new("");
        if status.installed
            && let Some(loader) = find("efmr")
        {
            let hint = match find("efmi").filter(|other| other.enabled) {
                Some(other) => t!("settings.loaders.exclusive", loader = loader.label, other = other.label),
                None => text("toggleDescription"),
            };
            let row = SettingRow::new("loader", t!("settings.loaders.toggle", loader = loader.label)).description(hint);
            group = group.child(
                row.control(
                    Switch::new("loader", loader.enabled)
                        .disabled(busy)
                        .on_change(cx.listener(|page, enabled: &bool, _, cx| page.switch(*enabled, cx))),
                ),
            );
        }
        if !status.installed || status.outdated {
            let [title, description, action] = if status.installed {
                ["repair", "repairDescription", "repairAction"]
            } else {
                ["install", "installDescription", "installAction"]
            };
            let mut button = Button::new("install", text(action)).loading(self.acting.is("install")).disabled(busy);
            // A repair is done by itself before the next start.
            if !status.installed {
                button = button.primary().icon(Lucide::Download);
            }
            group = group.child(
                SettingRow::new("install", text(title))
                    .description(text(description))
                    .control(button.on_click(cx.listener(|page, _, _, cx| page.install(cx)))),
            );
        }
        let checks = status
            .checks
            .iter()
            .filter(|check| status.ready || !check.ok)
            .fold(CheckList::new(), |list, check| list.item(check.ok, format!("{}：{}", check.title, check.message)))
            .action(
                Button::new("detect", text("detectAgain"))
                    .small()
                    .loading(self.efmr.read(cx).status.read(cx).is_reading())
                    .on_click(cx.listener(|page, _, _, cx| page.refresh(cx))),
            );
        if status.ready {
            group.child(Disclosure::new("checks", text("ready")).child(div().py(px(6.)).child(checks)))
        } else {
            group.child(
                div()
                    .py(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(text("needsCheck")))
                    .child(checks),
            )
        }
    }

    fn component(&self, status: &EfmrStatus, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let busy = self.busy(cx);
        let held = status.package.as_ref().and_then(|package| package.version.as_deref());
        let state = if status.installed && status.outdated { VersionState::Update } else { VersionState::Current };
        let release = ForkRelease::new(Some(&status.updates), held, state);
        let update = (release.released && status.installed).then(|| {
            Button::new("update", t!("settings.mi.update"))
                .small()
                .tooltip(text("updateHint"))
                .loading(self.acting.is("update"))
                .disabled(busy)
                .on_click(cx.listener(|page, _, _, cx| page.update(cx)))
        });
        let row = VersionRow::new("efmr", text("build"))
            .in_use(status.enabled)
            .local(status.version.clone().filter(|_| status.installed))
            .build(status.build.clone().filter(|_| !status.outdated))
            .latest(release.latest, release.state)
            .action(update);
        Component::new("EFMR")
            .tag(text("tag"))
            .action(source_button("source", SOURCE))
            .row(row)
            .note(status.updates.error.clone().map(|error| Notice::new(Tone::Warning, error)))
    }

    fn diagnostics(&self, status: &EfmrStatus, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let field = OptionField::BlockLogUpload;
        let options = status.options.as_ref();
        SettingGroup::new(text("options.groups.diagnostics"))
            .action(
                Button::new("diagnostics", t!("desktop.efmr.diagnostics.title"))
                    .small()
                    .icon(Lucide::Activity)
                    .on_click(|_, _, cx| session::open(Route::GameSettings(Some("efmr-diagnostics".into())), cx)),
            )
            .children(
                options
                    .filter(|options| options.read_only)
                    .map(|_| Notice::new(Tone::Warning, t!("backend.efmr.optionsProtected"))),
            )
            .children(
                options
                    .filter(|options| options.has(field))
                    .map(|options| super::switch_row(&self.efmr, field, options, cx)),
            )
            .child(self.record.clone())
    }
}

impl SettingsPart for OverviewPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        Efmr::head(&self.efmr, head.description(text("summary")), cx).action(check_button(cx).tooltip(last_checked(cx)))
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.acting.clear();
        self.efmr.update(cx, |efmr, cx| efmr.show(shown, cx));
    }
}

impl Render for OverviewPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.efmr.read(cx).status.read(cx);
        let (failure, value) = (state.failure(), state.value().cloned());
        let page = groups().children(self.acting.notice()).children(failure);
        let Some(status) = value else {
            let loading = state.is_loading();
            return page.when(loading, |page| page.child(placeholder()));
        };
        let (root, mods) = (status.paths.root.clone(), status.paths.mods.clone());
        page.child(self.state(&status, cx))
            .child(self.component(&status, cx))
            .when(status.installed, |page| page.child(self.diagnostics(&status, cx)))
            .child(
                SettingGroup::new(text("pathsTitle"))
                    .child(
                        PathRow::new("mods", text("modsFolder"), Some(&status.paths.mods))
                            .description(text("modsFolderHint"))
                            .on_open(move |_, cx| open_path(&mods, cx)),
                    )
                    .child(
                        PathRow::new("root", text("dataFolder"), Some(&status.paths.root))
                            .description(text("dataFolderHint"))
                            .on_open(move |_, cx| open_path(&root, cx)),
                    ),
            )
    }
}
