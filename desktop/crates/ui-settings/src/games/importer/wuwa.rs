//! Wuthering Waves on DX12: the `wwmi-dx12` add-on loads the Mods, and ReShade carries it.

use qaqr_core::api::wuwa::{self, Dx12Channel, Dx12Component, Dx12Source, Dx12Status, Origin};
use qaqr_ui::prelude::*;

use super::{ImporterPage, Renderer};
use crate::{
    games::source_button,
    status::say,
    versions::{Component, ForkRelease, VersionRow, VersionState},
};

impl ImporterPage {
    /// Changes the DX12 files. The answer holds the new state and what to say.
    fn change_dx12(
        &mut self,
        id: &'static str,
        work: impl FnOnce() -> qaqr_core::error::Result<Dx12Status> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let done = |page: &mut Self, status: Dx12Status, cx: &mut Context<Self>| {
            page.preview = None;
            if let Some(message) = &status.message {
                say(message.clone(), cx);
            }
            if let Some(shown) = &page.dx12 {
                shown.update(cx, |shown, cx| shown.publish(status, cx));
            }
        };
        self.change(id, work, done, cx);
    }

    pub(super) fn apply_wuwa_renderer(&mut self, renderer: Renderer, cx: &mut Context<Self>) {
        self.change_dx12("renderer", move || wuwa::wuwa_dx12_set_enabled(renderer == Renderer::Dx12), cx);
    }

    pub(super) fn wuwa_dx12(&self, cx: &mut Context<Self>) -> Vec<Component> {
        let Some(status) = self.dx12.as_ref().and_then(|status| status.read(cx).value()).cloned() else {
            return Vec::new();
        };
        let preview = self.renderer(cx) != Renderer::Dx12;
        let component = |component| self.dx12_component(&status, component, preview, cx);
        [Dx12Component::Addon, Dx12Component::Reshade].map(component).into()
    }

    fn dx12_component(
        &self,
        status: &Dx12Status,
        component: Dx12Component,
        preview: bool,
        cx: &mut Context<Self>,
    ) -> Component {
        let addon = component == Dx12Component::Addon;
        let id = if addon { "addon" } else { "reshade" };
        let source = status.sources.get(&component).cloned().unwrap_or_default();
        let locked = self.is_locked(cx);
        let mut shown = Component::new(component.name())
            .description(t!(format!("settings.wuwaDx12.{id}Description")))
            .tag(origin(&source))
            .rows(self.dx12_rows(status, component, &source, preview, cx));
        shown = shown.action(match addon {
            true => source_button("addon-source", "https://github.com/lekarsenten/wwmi-dx12"),
            false => source_button("reshade-source", "https://reshade.me/"),
        });
        let danger = cx.tokens().danger;
        let small = move |text: String| div().text_size(text::SMALL).text_color(danger).child(text);
        shown = shown.note(status.updates.errors.get(&component).cloned().map(small));
        if !addon {
            return shown;
        }
        let folder = (t!("settings.wuwaDx12.openGameDirectory"), status.paths.win64.clone());
        let menu = self.more("dx12-more", folder, None, cx);
        let checks = (!preview && !status.ready).then(|| {
            let list = CheckList::new();
            let problems = status.checks.iter().filter(|check| !check.ok);
            problems
                .fold(list, |list, check| list.item(false, format!("{}：{}", check.title, check.message)))
                .action(
                    Button::new("complete", t!("settings.wuwaDx12.installMissing")).small().disabled(locked).on_click(
                        cx.listener(|page, _, _, cx| page.apply_wuwa_renderer(Renderer::Dx12, cx)),
                    ),
                )
                .action(
                    Button::new("detect", t!("settings.wuwaDx12.detectAgain"))
                        .ghost()
                        .small()
                        .on_click(cx.listener(|page, _, _, cx| page.refresh(cx))),
                )
        });
        shown.action(menu).note(status.updates.storage_error.clone().map(small)).note(checks)
    }

    fn dx12_rows(
        &self,
        status: &Dx12Status,
        component: Dx12Component,
        source: &Dx12Source,
        preview: bool,
        cx: &mut Context<Self>,
    ) -> Vec<VersionRow> {
        let addon = component == Dx12Component::Addon;
        let locked = self.is_locked(cx);
        let managed = source.origin == Origin::Managed;
        let fork = status.channel.fork.as_ref().filter(|_| addon);
        let on_fork = fork.is_some() && status.channel.current == Dx12Channel::Fork;
        let use_button = |id: &'static str, channel, cx: &mut Context<Self>| {
            Button::new(id, t!("settings.versions.use")).small().disabled(locked || !managed).on_click(
                cx.listener(move |page, _, _, cx| {
                    page.change_dx12("switch", move || wuwa::wuwa_dx12_set_channel(channel), cx);
                }),
            )
        };
        let mut rows = Vec::new();
        if source.origin == Origin::User {
            let row = VersionRow::new(format!("{component:?}-user"), t!("settings.wuwaDx12.userSource"));
            let text = t!("settings.wuwaDx12.userComponentHint");
            rows.push(row.in_use(!preview).local(Some(text)).unpublished());
        }

        let update = status.updates.components.get(&component).cloned().unwrap_or_default();
        let state = if status.updates.errors.contains_key(&component) {
            VersionState::Failed
        } else if update.update_available {
            VersionState::Update
        } else if update.available_version.is_some() {
            VersionState::Current
        } else {
            VersionState::Unknown
        };
        let installed = managed && !on_fork;
        let version = if installed || update.bundled_version.is_empty() { &source.version } else { &update.bundled_version };
        let (id, name) = match component {
            Dx12Component::Addon => ("addon-official", t!("settings.mi.fork.kinds.official")),
            Dx12Component::Reshade => ("reshade-official", t!("settings.versions.official")),
        };
        let button = update.update_available.then(|| {
            let button = Button::new("update-official", t!("settings.mi.update"));
            let button = if on_fork { button.tooltip(t!("settings.mi.fork.runtime.updateHint")) } else { button };
            button.primary().small().disabled(locked).on_click(cx.listener(move |page, _, _, cx| {
                page.change_dx12("update", move || wuwa::wuwa_dx12_update_component(component), cx);
            }))
        });
        rows.push(
            VersionRow::new(id, name)
                .in_use(!preview && fork.is_some() && installed)
                .local(Some(version.clone()))
                .latest(update.available_version.clone(), state)
                .action((on_fork && !preview).then(|| use_button("use-official", Dx12Channel::Official, cx)))
                .action(button),
        );

        let held = fork.map(|fork| fork.version.clone());
        let updates = Some(&status.channel.fork_updates).filter(|_| addon);
        let release = ForkRelease::new(updates, held.as_deref(), VersionState::Current);
        if fork.is_some() || release.released {
            let update = release.released.then(|| {
                Button::new("update-fork", t!("settings.mi.update"))
                    .primary()
                    .small()
                    .disabled(locked)
                    .tooltip(t!("settings.versions.downloadForkHint"))
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.change_dx12("update", wuwa::wuwa_dx12_update_fork, cx);
                    }))
            });
            rows.push(
                VersionRow::new("addon-fork", t!("settings.mi.fork.kinds.fork"))
                    .in_use(!preview && on_fork)
                    .local(held)
                    .build(fork.map(|fork| fork.build.clone()))
                    .latest(release.latest, release.state)
                    .action((!on_fork && !preview).then(|| use_button("use-fork", Dx12Channel::Fork, cx)))
                    .action(update),
            );
        }
        rows
    }
}

/// Where the files in the game's folder came from.
fn origin(source: &Dx12Source) -> String {
    match source.origin {
        Origin::User => t!("settings.wuwaDx12.userSource"),
        Origin::Missing => t!("settings.wuwaDx12.missingSource"),
        Origin::Managed => {
            let status = if source.active { t!("common.status.enabled") } else { t!("common.status.disabled") };
            t!("settings.wuwaDx12.bundledSource", status = status)
        }
    }
}
