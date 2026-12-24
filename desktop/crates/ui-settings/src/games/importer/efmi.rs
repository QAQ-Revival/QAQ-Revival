//! EFMI's runtime for Vulkan: Mods run in D3D12 while the game draws with Vulkan.

use qaqr_core::{
    api::graphics::{self, BackendChange, RuntimeChannel, VulkanStatus},
    install::mi_forks::RuntimeBackend,
};
use qaqr_ui::prelude::*;

use super::{ImporterPage, Renderer, fork_updated};
use crate::{
    games::source_button,
    status::say,
    versions::{Component, ForkRelease, VersionRow, VersionState},
};

const NAME: &str = "XXMI-Libs";
const FORK: &str = "https://github.com/QAQ-Revival/XXMI-Libs-Vulkan";
const UPSTREAM: &str = "https://github.com/myparsleycat/XXMI-Libs-Package-Forked";

impl ImporterPage {
    fn vulkan_status(&self, cx: &App) -> Option<VulkanStatus> {
        self.vulkan.as_ref()?.read(cx).value().cloned()
    }

    pub(super) fn apply_efmi_renderer(&mut self, renderer: Renderer, window: &mut Window, cx: &mut Context<Self>) {
        let unknown = self.vulkan_status(cx).is_some_and(|status| status.confirm_replace);
        if renderer == Renderer::Dx11 || !unknown {
            return self.set_renderer(renderer, false, cx);
        }
        let answer = confirm(
            t!("settings.efmiVulkan.confirmTitle"),
            t!("settings.efmiVulkan.confirmDescription"),
            t!("settings.efmiVulkan.confirmAction"),
            window,
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await {
                let _ = this.update(cx, |page, cx| page.set_renderer(renderer, true, cx));
            }
        })
        .detach();
    }

    fn set_renderer(&mut self, renderer: Renderer, confirmed: bool, cx: &mut Context<Self>) {
        let backend = if renderer == Renderer::Vulkan { RuntimeBackend::Vulkan } else { RuntimeBackend::Dx11 };
        let work = move || graphics::efmi_set_backend(backend, confirmed);
        let done = move |page: &mut Self, _: BackendChange, cx: &mut Context<Self>| {
            page.preview = None;
            say(t!("settings.efmiVulkan.switched", target = renderer.name()), cx);
        };
        self.change("renderer", work, done, cx);
    }

    fn set_channel(&mut self, channel: RuntimeChannel, updating: bool, cx: &mut Context<Self>) {
        let done = move |_: &mut Self, _: BackendChange, cx: &mut Context<Self>| {
            let target = if channel == RuntimeChannel::Fork { "fork" } else { "official" };
            say(
                match updating {
                    true => t!("settings.versions.forkUpdated", name = NAME),
                    false => {
                        t!("settings.efmiVulkan.switched", target = t!(format!("settings.efmiVulkan.{target}")))
                    }
                },
                cx,
            );
        };
        self.change("switch", move || graphics::efmi_vulkan_set_channel(channel), done, cx);
    }

    fn channel_button(&self, id: &'static str, channel: RuntimeChannel, locked: bool, cx: &mut Context<Self>) -> Button {
        Button::new(id, t!("settings.versions.use"))
            .small()
            .disabled(locked)
            .on_click(cx.listener(move |page, _, _, cx| page.set_channel(channel, false, cx)))
    }

    pub(super) fn efmi_vulkan(&self, cx: &mut Context<Self>) -> Option<Component> {
        let status = self.vulkan_status(cx)?;
        let preview = self.renderer(cx) != Renderer::Vulkan;
        let locked = self.is_locked(cx);
        // Nothing is in use while the other renderer is.
        let channel = status.channel.filter(|_| !preview);

        let updates = &status.updates;
        let state = if updates.error.is_some() {
            VersionState::Failed
        } else if updates.update_available {
            VersionState::Update
        } else if updates.available.is_some() {
            VersionState::Current
        } else {
            VersionState::Unknown
        };
        let use_official = (!preview && channel != Some(RuntimeChannel::Official))
            .then(|| self.channel_button("use-official", RuntimeChannel::Official, locked, cx));
        let update_official = updates.update_available.then(|| {
            let button = Button::new("update-official", t!("settings.mi.update"));
            let button = match status.channel {
                Some(RuntimeChannel::Fork) => button.tooltip(t!("settings.mi.fork.runtime.updateHint")),
                _ => button,
            };
            button.primary().small().disabled(locked).on_click(cx.listener(|page, _, _, cx| {
                page.change("update", graphics::efmi_vulkan_update, |_, _, _| {}, cx);
            }))
        });
        let official = VersionRow::new("vulkan-official", t!("settings.mi.fork.kinds.official"))
            .in_use(channel == Some(RuntimeChannel::Official))
            .local(Some(status.official_version.clone()))
            .latest(updates.available.clone(), state)
            .action(use_official)
            .action(update_official);

        let outdated = status.channel == Some(RuntimeChannel::Outdated);
        let held = status.fork.as_ref().map(|fork| fork.version.clone().unwrap_or_else(|| fork.build.clone()));
        let behind = if outdated { VersionState::Update } else { VersionState::Current };
        let release = ForkRelease::new(Some(&status.fork_updates), held.as_deref(), behind);
        let fork = (status.fork.is_some() || release.released).then(|| {
            let switch = (!preview && status.fork.is_some() && !outdated && channel != Some(RuntimeChannel::Fork))
                .then(|| self.channel_button("use-fork", RuntimeChannel::Fork, locked, cx));
            let update = if release.released {
                let button = Button::new("update-fork", t!("settings.mi.update"))
                    .tooltip(t!("settings.versions.downloadForkHint"))
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.change(
                            "update",
                            graphics::efmi_vulkan_update_fork,
                            |_, update, cx| say(fork_updated(NAME, &update.updated, update.applied), cx),
                            cx,
                        );
                    }));
                Some(button)
            } else if outdated {
                let button = Button::new("update-fork", t!("settings.mi.update"))
                    .tooltip(t!("settings.versions.updateForkHint"))
                    .on_click(cx.listener(|page, _, _, cx| page.set_channel(RuntimeChannel::Fork, true, cx)));
                Some(button)
            } else {
                None
            };
            let build = status.fork.as_ref().filter(|fork| !outdated && fork.version.is_some());
            VersionRow::new("vulkan-fork", t!("settings.mi.fork.kinds.fork"))
                .in_use(matches!(channel, Some(RuntimeChannel::Fork | RuntimeChannel::Outdated)))
                .local(if outdated { Some(t!("settings.efmiVulkan.kinds.outdated")) } else { held })
                .build(build.map(|fork| fork.build.clone()))
                .latest(release.latest.clone(), release.state)
                .action(switch)
                .action(update.map(|button| button.primary().small().disabled(locked)))
        });
        let unknown = (channel == Some(RuntimeChannel::Other)).then(|| {
            VersionRow::new("vulkan-local", t!("settings.efmiVulkan.kinds.other"))
                .in_use(true)
                .local(Some(t!("settings.mi.fork.kinds.other")))
                .unpublished()
        });

        let upstream = (t!("settings.efmiVulkan.upstreamInfo"), UPSTREAM);
        let folder = (t!("settings.efmiVulkan.openMiDirectory"), status.mi_root.clone());
        let menu = self.more("vulkan-more", folder, Some(upstream), cx);
        let problems: Vec<_> = status.checks.iter().filter(|check| !check.ok).collect();
        let checks = (!preview && !problems.is_empty()).then(|| {
            let list = problems.iter().fold(CheckList::new(), |list, check| {
                list.item(false, format!("{}：{}", check.title, check.message))
            });
            list.action(
                Button::new("detect", t!("settings.efmiVulkan.detectAgain"))
                    .ghost()
                    .small()
                    .on_click(cx.listener(|page, _, _, cx| page.refresh(cx))),
            )
        });
        let small = |tone: Tone, text: String| {
            div().text_size(text::SMALL).text_color(tone.color(cx.tokens())).child(text)
        };
        let legacy = status.channel == Some(RuntimeChannel::Native);
        Some(
            Component::new(NAME)
                .tag(t!("settings.efmiVulkan.runtimeTag"))
                .description(t!("settings.efmiVulkan.runtimeDescription"))
                .action(source_button("vulkan-source", FORK))
                .action(menu)
                .rows(unknown)
                .row(official)
                .rows(fork)
                .note(status.fork.is_none().then(|| small(Tone::Warning, t!("settings.efmiVulkan.forkMissing"))))
                .note(legacy.then(|| small(Tone::Warning, t!("settings.efmiVulkan.legacyNative"))))
                .note(updates.error.clone().map(|error| small(Tone::Danger, error)))
                .note(checks),
        )
    }
}
