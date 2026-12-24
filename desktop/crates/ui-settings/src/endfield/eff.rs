//! EFF, the loader that replaces resources while the game loads them. It runs beside the others.

use qaqr_core::{
    api::{
        endfield::{self, EffStatus, RuntimeChannel},
        games::HotkeyLoader,
        install::ComponentSource,
    },
    error::Result,
};
use qaqr_ui::prelude::*;

use crate::{
    games::{
        LoaderHotkeysPage,
        client::{check_button, last_checked},
        open_path, placeholder_rows, source_button,
    },
    registry::{Head, PageDef, SettingsPart, groups},
    status::{Acting, Acts, Status, act, say},
    versions::{Component, ForkRelease, VersionRow, VersionState},
};

const UPSTREAM: &str = "https://github.com/ssice-a/EFF";
const FORK: &str = "https://github.com/QAQ-Revival/EFF";
const MOD_MANAGER: &str = "https://github.com/ssice-a/EFF-Mod-Manager";

pub fn pages() -> Vec<PageDef> {
    vec![
        PageDef::game("eff", |_, window, cx| cx.new(|cx| EffPage::new(window, cx)).into()).finds(
            "",
            &["settings.eff.install", "settings.eff.menuOnly", "settings.eff.modsFolder", "settings.eff.uninstall"],
        ),
        PageDef::game("eff-hotkeys", |game, window, cx| {
            cx.new(|cx| LoaderHotkeysPage::new(game, HotkeyLoader::Eff, window, cx)).into()
        })
        .finds("", &["settings.hotkeys.rows.gui", "settings.hotkeys.rows.toggle_mods"]),
    ]
}

fn text(key: &str) -> String {
    t!(format!("settings.eff.{key}"))
}

fn channel_name(channel: RuntimeChannel) -> String {
    t!(format!("settings.mi.fork.kinds.{}", if channel == RuntimeChannel::Official { "official" } else { "fork" }))
}

pub struct EffPage {
    status: Entity<Status<EffStatus>>,
    acting: Acting,
}

impl Acts for EffPage {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

impl EffPage {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let updates = cx.updates();
        cx.observe(&updates, |_, _, cx| cx.notify()).detach();
        Self {
            status: Status::new(&[ComponentSource::Eff], endfield::eff_status, window, cx),
            acting: Acting::default(),
        }
    }

    fn busy(&self, cx: &App) -> bool {
        self.acting.is_busy() || cx.updates().read(cx).working().is_some()
    }

    /// Runs a change that answers with the state it left.
    fn change(
        &mut self,
        id: &'static str,
        work: impl FnOnce() -> Result<EffStatus> + Send + 'static,
        said: String,
        cx: &mut Context<Self>,
    ) {
        let work = updates::perform("eff", work, cx);
        let done = move |page: &mut Self, status, cx: &mut Context<Self>| {
            page.status.update(cx, |state, cx| state.publish(status, cx));
            say(said, cx);
        };
        act(self, id, work, done, cx);
    }

    fn use_channel(&mut self, channel: RuntimeChannel, cx: &mut Context<Self>) {
        let said = t!("settings.eff.switched", target = channel_name(channel));
        self.change("channel", move || endfield::eff_set_channel(channel), said, cx);
    }

    fn update_fork(&mut self, cx: &mut Context<Self>) {
        let work = updates::perform("eff", endfield::eff_update_fork, cx);
        let done = |page: &mut Self, update: endfield::EffForkUpdate, cx: &mut Context<Self>| {
            let key = if update.applied { "settings.versions.forkUpdated" } else { "settings.versions.forkDownloaded" };
            page.status.update(cx, |state, cx| state.publish(update.status, cx));
            say(t!(key, name = "EFF", version = update.updated), cx);
        };
        act(self, "update-fork", work, done, cx);
    }

    fn uninstall(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.weak_entity();
        Question::new(text("uninstallTitle"))
            .detail(text("uninstallDescription"))
            .action(text("uninstall"))
            .danger()
            .then(window, cx, move |_, cx| {
                let _ = page.update(cx, |page, cx| {
                    page.change("uninstall", || endfield::eff_set_installed(false), text("uninstalled"), cx);
                });
            });
    }

    fn state(&self, status: &EffStatus, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let busy = self.busy(cx);
        let row = if status.installed {
            SettingRow::new("loader", text("toggle")).description(text("description")).control(
                Switch::new("loader", status.enabled).disabled(busy).on_change(cx.listener(
                    |page, on: &bool, _, cx| {
                        let on = *on;
                        let said = text(if on { "enabled" } else { "disabled" });
                        page.change("switch", move || endfield::eff_set_enabled(on), said, cx);
                    },
                )),
            )
        } else {
            SettingRow::new("install", text("install")).description(text("installDescription")).control(
                Button::new("install", text("installAction"))
                    .primary()
                    .icon(Lucide::Download)
                    .loading(self.acting.is("install"))
                    .disabled(busy || status.paths.game.is_none())
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.change("install", || endfield::eff_set_installed(true), text("installed"), cx);
                    })),
            )
        };
        // That it runs beside Vulkan is no fault to mend.
        let mut missing = status.checks.iter().filter(|check| !check.ok && check.id != "backend").peekable();
        let checks = missing.peek().is_some().then(|| {
            let again = Button::new("detect", text("detectAgain"))
                .small()
                .on_click(cx.listener(|page, _, _, cx| page.status.update(cx, |status, cx| status.refresh(cx))));
            missing
                .fold(CheckList::new(), |list, check| list.item(false, format!("{}：{}", check.title, check.message)))
                .action(again)
        });
        SettingGroup::new("").child(row).children(checks.map(|checks| {
            div()
                .py(px(12.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(text("needsCheck")))
                .child(checks)
        }))
    }

    /// Changes to a build that is not in use.
    fn use_button(&self, channel: RuntimeChannel, cx: &mut Context<Self>) -> Button {
        let id = if channel == RuntimeChannel::Official { "use-official" } else { "use-fork" };
        Button::new(id, t!("settings.versions.use"))
            .small()
            .disabled(self.busy(cx))
            .on_click(cx.listener(move |page, _, _, cx| page.use_channel(channel, cx)))
    }

    fn component(&self, status: &EffStatus, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let busy = self.busy(cx);
        let channel = status.channel.filter(|_| status.installed);
        let updates = &status.updates;
        let official_state = match (&updates.error, updates.update_available, &updates.available) {
            (Some(_), _, _) => VersionState::Failed,
            (None, true, _) => VersionState::Update,
            (None, false, Some(_)) => VersionState::Current,
            (None, false, None) => VersionState::Unknown,
        };
        let in_use = |kind| channel == Some(kind);
        let official = in_use(RuntimeChannel::Official);
        let official_row = VersionRow::new("eff-official", channel_name(RuntimeChannel::Official))
            .in_use(official)
            .local(if official { status.version.clone() } else { Some(status.official_version.clone()) })
            .latest(updates.available.clone(), official_state)
            .action(updates.update_available.then(|| {
                Button::new("update-official", t!("settings.mi.update"))
                    .small()
                    .loading(self.acting.is("update-official"))
                    .disabled(busy)
                    .on_click(cx.listener(|page, _, _, cx| {
                        let said = t!("settings.mi.completed");
                        page.change("update-official", endfield::eff_update, said, cx);
                    }))
            }));
        let fork = status.fork.as_ref();
        let held = fork.map(|fork| fork.version.clone().unwrap_or_else(|| fork.build.clone()));
        let release = ForkRelease::new(Some(&status.fork_updates), held.as_deref(), VersionState::Current);
        let fork_in_use = in_use(RuntimeChannel::Fork);
        let fork_row = (fork.is_some() || release.released).then(|| {
            VersionRow::new("eff-fork", channel_name(RuntimeChannel::Fork))
                .in_use(fork_in_use)
                .local(held)
                .build(fork.filter(|fork| fork.version.is_some()).map(|fork| fork.build.clone()))
                .latest(release.latest.clone(), release.state)
                .action((status.installed && !fork_in_use).then(|| self.use_button(RuntimeChannel::Fork, cx)))
                .action(release.released.then(|| {
                    Button::new("update-fork", t!("settings.mi.update"))
                        .small()
                        .tooltip(t!("settings.versions.downloadForkHint"))
                        .loading(self.acting.is("update-fork"))
                        .disabled(busy)
                        .on_click(cx.listener(|page, _, _, cx| page.update_fork(cx)))
                }))
        });
        let unknown = in_use(RuntimeChannel::Other).then(|| {
            VersionRow::new("eff-other", text("kinds.other")).in_use(true).local(status.version.clone()).unpublished()
        });
        let quiet = |words: String| div().text_size(text::SMALL).text_color(cx.tokens().fg3).child(words);
        Component::new("EFF")
            .tag(text("runtimeTag"))
            .description(text("runtimeDescription"))
            .action(source_button("source", if fork.is_some() { FORK } else { UPSTREAM }))
            .rows(unknown)
            .row(official_row)
            .rows(fork_row)
            .note(Some(quiet(text("externalRequired"))))
            .note(fork.is_none().then(|| Notice::new(Tone::Warning, text("forkMissing"))))
            .note(updates.error.clone().map(|error| Notice::new(Tone::Warning, error)))
    }
}

impl SettingsPart for EffPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        let status = self.status.read(cx).value();
        let installed = status.is_some_and(|status| status.installed);
        let plugin = status.map(|status| status.paths.plugin.clone());
        let busy = self.busy(cx);
        let more =
            IconButton::new("more", Lucide::Ellipsis, t!("common.actions.more")).menu(view_menu(
                cx,
                move |_, _, cx| {
                    let plugin = plugin.clone();
                    Menu::new()
                        .item(MenuItem::new(text("detectAgain")).icon(Lucide::RefreshCw).on_click(cx.listener(
                            |page: &mut Self, _, _, cx| page.status.update(cx, |status, cx| status.refresh(cx)),
                        )))
                        .item(
                            MenuItem::new(text("openGameDirectory"))
                                .icon(Lucide::FolderOpen)
                                .disabled(plugin.is_none())
                                .on_click(move |_, _, cx| {
                                    if let Some(plugin) = &plugin {
                                        open_path(plugin, cx);
                                    }
                                }),
                        )
                        .separator()
                        .item(
                            MenuItem::new(text("upstreamInfo"))
                                .icon(Lucide::ExternalLink)
                                .on_click(|_, _, cx| cx.open_url(UPSTREAM)),
                        )
                        .item(
                            MenuItem::new(text("modManager"))
                                .icon(Lucide::ExternalLink)
                                .on_click(|_, _, cx| cx.open_url(MOD_MANAGER)),
                        )
                        .separator()
                        .item(
                            MenuItem::new(text("uninstall"))
                                .icon(Lucide::Trash)
                                .danger()
                                .disabled(busy || !installed)
                                .on_click(cx.listener(|page: &mut Self, _, window, cx| page.uninstall(window, cx))),
                        )
                },
            ));
        head.description(text("summary")).action(check_button(cx).tooltip(last_checked(cx))).action(more)
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.acting.clear();
        self.status.update(cx, |status, cx| status.show(shown, cx));
    }
}

impl Render for EffPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.status.read(cx);
        let (failure, loading, value) = (state.failure(), state.is_loading(), state.value().cloned());
        let page = groups().children(self.acting.notice()).children(failure);
        let Some(status) = value else {
            return page.when(loading, |page| page.child(placeholder_rows(5)));
        };
        let mods = status.paths.mods.clone();
        let menu_only = status.installed.then(|| {
            SettingGroup::new(text("optionsTitle")).child(
                SettingRow::new("menu-only", text("menuOnly")).description(text("menuOnlyHint")).control(
                    Switch::new("menu-only", status.menu_only).disabled(self.busy(cx)).on_change(cx.listener(
                        |page, on: &bool, _, cx| {
                            let on = *on;
                            page.change("menu-only", move || endfield::eff_set_menu_only(on), text("optionSaved"), cx);
                        },
                    )),
                ),
            )
        });
        let astray = &status.unassigned_mods;
        let astray = (!astray.is_empty()).then(|| {
            let names = astray.join(&t!("common.listSeparator"));
            Notice::new(Tone::Warning, t!("settings.eff.unassigned", count = astray.len(), names = names))
        });
        page.child(self.state(&status, cx)).child(self.component(&status, cx)).children(menu_only).child(
            SettingGroup::new(text("pathsTitle"))
                .child(
                    PathRow::new("mods", text("modsFolder"), Some(&status.paths.mods))
                        .description(text("modsFolderHint"))
                        .on_open(move |_, cx| open_path(&mods, cx)),
                )
                .children(astray),
        )
    }
}
