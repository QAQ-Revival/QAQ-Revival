//! The importer of a game: installing it, the versions of its runtime and Core, and which builds are in use.

mod efmi;
mod part;
mod wuwa;

use std::path::PathBuf;

use qaqr_core::{
    api::{
        games::GameInfo,
        graphics::{self, VulkanStatus},
        install::{
            self, ComponentSource, IMPORTER_PROGRESS, ImporterComponent, ImporterPart, ImporterProgress, ImporterStage,
            ImporterStatus, Variant,
        },
        wuwa::{Dx12Status, wuwa_dx12_status},
    },
    error::Result,
    install::mi_forks::RuntimeBackend,
};
use qaqr_ui::prelude::*;

use super::{
    client::{check_button, last_checked},
    open_path, placeholder_rows,
};
use crate::{
    registry::{Head, SettingsPart, groups},
    status::{Acting, Acts, Status, act, say},
    versions::Component,
};

/// How the game draws, for the games that have a runtime for more than one way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Renderer {
    Dx11,
    /// EFMI's Vulkan over DX12.
    Vulkan,
    /// Wuthering Waves with the `wwmi-dx12` add-on.
    Dx12,
}

impl Renderer {
    fn name(self) -> &'static str {
        match self {
            Self::Dx11 => "DX11",
            Self::Vulkan => "Vulkan over DX12",
            Self::Dx12 => "DX12",
        }
    }
}

pub struct ImporterPage {
    game_id: String,
    /// What the list of games said, used until the runtime was read.
    first_renderer: Renderer,
    status: Entity<Status<ImporterStatus>>,
    vulkan: Option<Entity<Status<VulkanStatus>>>,
    dx12: Option<Entity<Status<Dx12Status>>>,
    /// The renderer whose versions are shown when it is not the one in use.
    preview: Option<Renderer>,
    /// What a switch had to say about the pair of versions it made.
    note: Option<(ImporterPart, SharedString)>,
    progress: Option<ImporterProgress>,
    acting: Acting,
}

impl Acts for ImporterPage {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

/// The name of a game's importer.
pub fn importer_name(game_id: &str) -> &'static str {
    match game_id {
        "endfield" => "EFMI",
        "genshin-impact" => "GIMI",
        "zzz" => "ZZMI",
        "wuthering-waves" => "WWMI",
        "honkai-star-rail" => "SRMI",
        "azur-promilia" => "APMI",
        _ => "",
    }
}

impl ImporterPage {
    pub fn new(game: &GameInfo, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let id = game.id.clone();
        let sources = &[ComponentSource::Importer, ComponentSource::Vulkan];
        let status = Status::new(sources, move || install::importer_status(&id), window, cx);
        let vulkan = (game.id == "endfield").then(|| Status::new(sources, graphics::efmi_vulkan_status, window, cx));
        let dx12 = (game.id == "wuthering-waves")
            .then(|| Status::new(&[ComponentSource::Dx12], wuwa_dx12_status, window, cx));
        cx.observe(&cx.updates(), |page, updates, cx| {
            if let Some(item) = updates.read(cx).target() {
                page.preview = match item.backend {
                    Some("DX11") => Some(Renderer::Dx11),
                    Some("DX12") => Some(Renderer::Dx12),
                    Some(_) => Some(Renderer::Vulkan),
                    None => page.preview,
                };
            }
            if updates.read(cx).working().is_none() {
                page.progress = None;
            }
            cx.notify();
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let mut progress = IMPORTER_PROGRESS.stream();
            while let Some(progress) = progress.latest().await {
                let shown = this.update(cx, |page, cx| {
                    if page.game_id == progress.game_id {
                        page.progress = Some(progress);
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
        let first_renderer = match game.id.as_str() {
            "endfield" if game.efmi_backend == Some(RuntimeBackend::Vulkan) => Renderer::Vulkan,
            "wuthering-waves" if game.wuwa_dx12_enabled => Renderer::Dx12,
            _ => Renderer::Dx11,
        };
        Self {
            game_id: game.id.clone(),
            first_renderer,
            status,
            vulkan,
            dx12,
            preview: None,
            note: None,
            progress: None,
            acting: Acting::default(),
        }
    }

    /// The renderer in use.
    fn renderer(&self, cx: &App) -> Renderer {
        if let Some(status) = self.vulkan.as_ref().and_then(|status| status.read(cx).value()) {
            return if status.backend == RuntimeBackend::Vulkan { Renderer::Vulkan } else { Renderer::Dx11 };
        }
        if let Some(status) = self.dx12.as_ref().and_then(|status| status.read(cx).value()) {
            return if status.enabled { Renderer::Dx12 } else { Renderer::Dx11 };
        }
        self.first_renderer
    }

    /// The renderer whose versions are on the page.
    fn view(&self, cx: &App) -> Renderer {
        self.preview.unwrap_or_else(|| self.renderer(cx))
    }

    fn is_locked(&self, cx: &App) -> bool {
        let busy = self.status.read(cx).value().is_none_or(|status| status.busy);
        busy || self.acting.is_busy() || cx.updates().read(cx).is_busy()
    }

    /// Changes files of a loader. Only one such change runs in the whole program.
    fn change<T: Send + 'static>(
        &mut self,
        id: &'static str,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.note = None;
        let work = updates::perform(id, work, cx);
        let done = move |page: &mut Self, result, cx: &mut Context<Self>| {
            done(page, result, cx);
            page.refresh(cx);
        };
        act(self, id, work, done, cx);
    }

    fn refresh(&self, cx: &mut Context<Self>) {
        self.status.update(cx, |status, cx| status.refresh(cx));
        if let Some(status) = &self.vulkan {
            status.update(cx, |status, cx| status.refresh(cx));
        }
        if let Some(status) = &self.dx12 {
            status.update(cx, |status, cx| status.refresh(cx));
        }
    }

    fn install(&mut self, cx: &mut Context<Self>) {
        let (game_id, name) = (self.game_id.clone(), importer_name(&self.game_id));
        let work = move || install::importer_install(&game_id);
        self.change("importer", work, move |_, (), cx| say(t!("settings.mi.completed", name = name), cx), cx);
    }

    /// Uses the other build of a part. Files nobody could bring back are asked about first.
    fn use_variant(&mut self, part: &ImporterComponent, variant: Variant, window: &mut Window, cx: &mut Context<Self>) {
        let target = match variant {
            Variant::Official => t!("settings.mi.fork.official"),
            Variant::Fork => t!("settings.mi.fork.fork"),
        };
        let part = part.clone();
        if !part.confirm_replace {
            return self.switch(part, variant, target, false, cx);
        }
        let detail = t!("settings.mi.fork.confirmDescription", name = part.name, target = target);
        let answer = Question::new(t!("settings.mi.fork.confirmTitle"))
            .detail(detail)
            .action(t!("settings.mi.fork.confirmAction"))
            .danger()
            .confirm(window, cx);
        cx.spawn(async move |this, cx| {
            if answer.await {
                let _ = this.update(cx, |page, cx| page.switch(part, variant, target, true, cx));
            }
        })
        .detach();
    }

    fn switch(
        &mut self,
        part: ImporterComponent,
        variant: Variant,
        target: String,
        confirmed: bool,
        cx: &mut Context<Self>,
    ) {
        let (game_id, id) = (self.game_id.clone(), part.id);
        let work = move || install::importer_switch(&game_id, id, variant, confirmed);
        let done = move |page: &mut Self, (), cx: &mut Context<Self>| {
            let updated = part.local.kind == install::LocalKind::Outdated && variant == Variant::Fork;
            page.note = part.note.map(|note| (part.id, note.into()));
            say(
                match updated {
                    true => t!("settings.versions.forkUpdated", name = part.name),
                    false => t!("settings.mi.fork.switched", name = part.name, target = target),
                },
                cx,
            );
        };
        self.change("switch", work, done, cx);
    }

    fn update_official(&mut self, part: &ImporterComponent, cx: &mut Context<Self>) {
        let (game_id, id, name) = (self.game_id.clone(), part.id, part.name.clone());
        let work = move || install::importer_update_official(&game_id, id);
        let done = move |_: &mut Self, update: install::OfficialUpdate, cx: &mut Context<Self>| {
            say(t!("settings.mi.fork.officialUpdated", name = name, version = update.version), cx);
        };
        self.change("update", work, done, cx);
    }

    fn update_fork(&mut self, part: &ImporterComponent, cx: &mut Context<Self>) {
        let (game_id, id, name) = (self.game_id.clone(), part.id, part.name.clone());
        let work = move || install::importer_update_fork(&game_id, id);
        let done = move |_: &mut Self, update: install::ForkUpdate, cx: &mut Context<Self>| {
            say(fork_updated(&name, &update.version, update.applied), cx);
        };
        self.change("update", work, done, cx);
    }

    /// The choice between the renderers. It shows the versions of one; a button puts that one into use.
    fn renderers(&self, cx: &mut Context<Self>) -> Option<SettingRow> {
        let (other, texts) = match self.game_id.as_str() {
            "endfield" => (Renderer::Vulkan, "settings.efmiVulkan"),
            "wuthering-waves" => (Renderer::Dx12, "settings.wuwaDx12"),
            _ => return None,
        };
        let (view, current) = (self.view(cx), self.renderer(cx));
        let read = self.vulkan.as_ref().is_some_and(|status| status.read(cx).value().is_some())
            || self.dx12.as_ref().is_some_and(|status| status.read(cx).value().is_some());
        let apply = (view != current).then(|| {
            Button::new("apply-renderer", t!("games.updates.applyBackend", name = view.name()))
                .primary()
                .loading(self.acting.is("renderer"))
                .disabled(!read || self.is_locked(cx))
                .on_click(cx.listener(move |page, _, window, cx| page.apply_renderer(view, window, cx)))
        });
        let choice = Segmented::new("renderer", view)
            .option(Renderer::Dx11, Renderer::Dx11.name())
            .option(other, other.name())
            .on_change(cx.listener(|page, renderer: &Renderer, _, cx| {
                page.preview = Some(*renderer);
                cx.notify();
            }));
        let hint = match view {
            Renderer::Dx11 => "dx11Hint",
            Renderer::Vulkan => "vulkanHint",
            Renderer::Dx12 => "dx12Hint",
        };
        let mut row = SettingRow::new("renderer-row", t!(format!("{texts}.backendLabel")));
        // What a switch does is of interest only before one.
        if let Some(apply) = apply {
            row = row
                .description(t!(format!("{texts}.{hint}")))
                .note(Tone::Info, t!("games.updates.activeBackend", name = current.name()))
                .control(apply);
        }
        Some(row.control(choice))
    }

    fn apply_renderer(&mut self, renderer: Renderer, window: &mut Window, cx: &mut Context<Self>) {
        match self.game_id.as_str() {
            "endfield" => self.apply_efmi_renderer(renderer, window, cx),
            _ => self.apply_wuwa_renderer(renderer, cx),
        }
    }

    /// The runtime of the renderer on view.
    fn runtime(&self, status: Option<&ImporterStatus>, cx: &mut Context<Self>) -> Vec<Component> {
        match self.view(cx) {
            Renderer::Dx11 => {
                let part = status.and_then(|status| part::find(status, ImporterPart::Runtime));
                let preview = self.renderer(cx) != Renderer::Dx11;
                part.map(|part| self.part(part, preview, cx)).into_iter().collect()
            }
            Renderer::Vulkan => self.efmi_vulkan(cx).into_iter().collect(),
            Renderer::Dx12 => self.wuwa_dx12(cx),
        }
    }

    /// Further actions of a runtime: reading it again, its folder, and the page of the project behind it.
    fn more(
        &self,
        id: &'static str,
        (label, folder): (String, Option<PathBuf>),
        project: Option<(String, &'static str)>,
        cx: &mut Context<Self>,
    ) -> IconButton {
        let page = cx.weak_entity();
        IconButton::new(id, Lucide::Ellipsis, t!("common.actions.more")).align_end().menu(move |_, _| {
            let (page, folder) = (page.clone(), folder.clone());
            Menu::new()
                .item(MenuItem::new(t!("settings.loaders.detectAgain")).icon(Lucide::RefreshCw).on_click(
                    move |_, _, cx| {
                        let _ = page.update(cx, |page, cx| page.refresh(cx));
                    },
                ))
                .item(
                    MenuItem::new(label.clone())
                        .icon(Lucide::FolderOpen)
                        .disabled(folder.is_none())
                        .on_click(move |_, _, cx| {
                            if let Some(folder) = &folder {
                                open_path(folder, cx);
                            }
                        }),
                )
                .items(project.clone().map(|(label, address)| {
                    MenuItem::new(label).icon(Lucide::ExternalLink).on_click(move |_, _, cx| cx.open_url(address))
                }))
        })
    }

    fn progress(&self) -> Option<String> {
        let progress = self.progress.as_ref()?;
        let text = match progress.stage {
            ImporterStage::Download => t!("settings.mi.progress.download", name = progress.package),
            ImporterStage::Install => t!("settings.mi.progress.install", name = progress.package),
        };
        if progress.total == 0 {
            return Some(text);
        }
        Some(format!("{text} · {}%", progress.downloaded * 100 / progress.total))
    }

    fn install_prompt(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let name = importer_name(&self.game_id);
        let hint = self.progress().unwrap_or_else(|| t!("settings.mi.notInstalledHint", name = name));
        EmptyState::new(Lucide::PackageOpen, hint).action(
            Button::new("install", t!("settings.mi.install"))
                .primary()
                .icon(Lucide::Download)
                .loading(self.acting.is("importer"))
                .disabled(self.is_locked(cx))
                .on_click(cx.listener(|page, _, _, cx| page.install(cx))),
        )
    }
}

/// What to say after a repaired build was downloaded.
fn fork_updated(name: &str, version: &str, applied: bool) -> String {
    match applied {
        true => t!("settings.versions.forkUpdated", name = name, version = version),
        false => t!("settings.versions.forkDownloaded", name = name, version = version),
    }
}

impl SettingsPart for ImporterPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        head.description(last_checked(cx)).action(check_button(cx))
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.acting.clear();
        self.note = None;
        if !shown {
            self.preview = None;
        }
        self.status.update(cx, |status, cx| status.show(shown, cx));
        if let Some(status) = &self.vulkan {
            status.update(cx, |status, cx| status.show(shown, cx));
        }
        if let Some(status) = &self.dx12 {
            status.update(cx, |status, cx| status.show(shown, cx));
        }
    }
}

impl Render for ImporterPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let status = self.status.read(cx);
        let (failure, waiting) = (status.failure(), status.is_loading());
        let status = status.value().cloned();
        let installed = status.as_ref().is_some_and(|status| status.installed);
        let missing = status.as_ref().is_some_and(|status| !status.installed);
        let failed = cx.updates().read(cx).record().is_some_and(|record| record.importer_failed);
        let root: Option<PathBuf> = status.as_ref().and_then(|status| status.root.clone());

        let page = groups()
            .children(self.acting.notice())
            .children(failure)
            .when(failed, |page| page.child(Notice::new(Tone::Warning, t!("games.updates.miFailed"))));
        if waiting {
            return page.child(placeholder_rows(6));
        }
        let progress = self.progress().filter(|_| installed);
        let renderers = self.renderers(cx).filter(|_| installed || self.dx12.is_some());
        // The DX12 add-on of Wuthering Waves reads the importer's folder, but its files are the game's.
        let runtime = match installed || self.view(cx) == Renderer::Dx12 {
            true => self.runtime(status.as_ref(), cx),
            false => Vec::new(),
        };
        let core = status.as_ref().filter(|_| installed).and_then(|status| part::find(status, ImporterPart::Core));
        let core = core.map(|core| self.part(core, false, cx));
        page.children(renderers.map(|row| SettingGroup::new("").child(row)))
            .children(progress.map(|text| Notice::new(Tone::Info, text)))
            .children(runtime)
            .when(missing, |page| page.child(self.install_prompt(cx)))
            .children(core)
            .when_some(root.filter(|_| installed), |page, root| {
                let open = root.clone();
                let title = t!("settings.mi.directory", importer = importer_name(&self.game_id));
                page.child(
                    SettingGroup::new("").child(
                        PathRow::new("root", title, Some(root.as_path()))
                            .description(t!("settings.mi.directoryHint"))
                            .on_open(move |_, cx| open_path(&open, cx)),
                    ),
                )
            })
            .when(installed, |page| {
                page.child(
                    div().text_size(text::SMALL).text_color(tokens.fg3).child(t!("settings.mi.fork.scope")),
                )
            })
    }
}
