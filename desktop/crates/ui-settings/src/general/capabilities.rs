//! What the installed loaders of each game can do, judged by their files.

use std::sync::Arc;

use qaqr_core::api::maintenance::{
    self, CapabilityMatrix, CapabilityState, CoreChannel, GameCapabilities, LoaderCard, PackageOrigin, PackageStatus,
};
use qaqr_ui::{label::Tone, prelude::*, surface::hairline};

use crate::{
    registry::{Head, SettingsPart, groups},
    status::handler,
    work::{Loaded, moment, read},
};

#[derive(Default)]
pub struct CapabilitiesPage {
    matrix: Loaded<Arc<CapabilityMatrix>>,
    /// The game the user looks at, the current one until another was picked.
    selected: Option<String>,
    reading: bool,
}

fn capability(name: &str) -> String {
    t!(format!("capabilities.{name}"))
}

/// The name, the tone and the icon of what was found about a feature.
fn finding(state: CapabilityState) -> (String, Tone, Lucide) {
    let (name, tone, icon) = match state {
        CapabilityState::Supported => ("supported", Tone::Success, Lucide::Check),
        CapabilityState::Outdated => ("outdated", Tone::Warning, Lucide::ArrowUp),
        CapabilityState::NoProtocol => ("noProtocol", Tone::Warning, Lucide::TriangleAlert),
        CapabilityState::Missing => ("missing", Tone::Neutral, Lucide::Minus),
        CapabilityState::Unknown => ("unknown", Tone::Neutral, Lucide::CircleQuestionMark),
    };
    (capability(&format!("states.{name}")), tone, icon)
}

fn version(version: &Option<String>, build: &Option<String>) -> String {
    let version = version.clone().unwrap_or_else(|| capability("unknownVersion"));
    match build {
        Some(build) => format!("{version}  {build}"),
        None => version,
    }
}

impl CapabilitiesPage {
    fn read(&mut self, refresh: bool, cx: &mut Context<Self>) {
        self.reading = true;
        cx.notify();
        read(
            cx,
            move || maintenance::game_loader_capabilities(refresh),
            |page| {
                page.reading = false;
                &mut page.matrix
            },
        );
    }

    /// The versions on the disk, and whether they are the ones the manager would install.
    fn evidence(loader: &LoaderCard) -> Vec<(String, String)> {
        let same =
            |matches: Option<bool>| matches.map(|same| capability(if same { "sameFiles" } else { "otherFiles" }));
        let mut lines = Vec::new();
        let efmr = loader.id == "efmr";
        let (name, matches) = match efmr {
            true => ("onDiskDll", loader.runtime_matches_package),
            false => ("onDisk", loader.matches_package),
        };
        let mut found = vec![version(&loader.version, &loader.build)];
        found.extend(same(matches));
        lines.push((capability(name), found.join(" · ")));
        if efmr {
            let state = same(loader.loader_matches_package).unwrap_or_else(|| capability("states.unknown"));
            lines.push(("EFMRLoader.exe".into(), state));
        }
        if let Some(core) = &loader.core {
            let channel = core.channel.map(|channel| match channel {
                CoreChannel::Official => capability("official"),
                CoreChannel::Fork => capability("fork"),
            });
            let mut found = vec![version(&core.version, &None)];
            found.extend(channel);
            lines.push(("EFMI Core".into(), found.join(" · ")));
        }
        for package in &loader.packages {
            let state = match (package.origin, package.status) {
                (Some(origin), _) => {
                    let origin = match origin {
                        PackageOrigin::Bundled => "packages.bundled",
                        PackageOrigin::Downloaded => "packages.downloaded",
                    };
                    format!("{} · {}", version(&package.version, &package.build), capability(origin))
                }
                (None, PackageStatus::Invalid) => capability("packages.invalid"),
                (None, PackageStatus::Unreadable) => capability("packages.unreadable"),
                (None, PackageStatus::Missing | PackageStatus::Ok) => capability("packages.missing"),
            };
            lines.push((format!("{} {}", capability("package"), package.name), state));
        }
        lines
    }

    fn loader(&self, loader: &LoaderCard, primary: bool, tokens: &Tokens) -> impl IntoElement + use<> {
        let installed = match loader.installed {
            Some(true) => "states.installed",
            Some(false) => "states.missing",
            None => "states.unknown",
        };
        let (tone, enabled) = match loader.enabled {
            Some(true) => (Tone::Success, t!("common.status.enabled")),
            Some(false) => (Tone::Neutral, capability("off")),
            None => (Tone::Neutral, capability("switchUnknown")),
        };
        let line = || div().min_h(px(34.)).py(px(6.)).flex().items_center().gap(px(12.));
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .pb(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(text::LARGE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .pr(px(4.))
                            .child(loader.label.clone()),
                    )
                    .children(loader.backend.map(|backend| Badge::new(backend_name(backend))))
                    .child(Badge::new(capability(installed)))
                    .when(primary, |head| head.child(Badge::new(capability("primary")).tone(Tone::Accent)))
                    .child(div().flex_1())
                    .child(Badge::new(enabled).tone(tone)),
            )
            .children(
                loader.advice.iter().map(|code| {
                    div().pb(px(8.)).child(Notice::new(Tone::Warning, capability(&format!("advice.{code}"))))
                }),
            )
            .child(
                Disclosure::new(SharedString::from(format!("files-{}", loader.id)), t!("desktop.settings.componentDetails"))
                    .children(Self::evidence(loader).into_iter().map(|(name, value)| {
                        div()
                            .py(px(3.))
                            .flex()
                            .gap(px(12.))
                            .text_size(text::SMALL)
                            .child(div().w(px(180.)).flex_none().truncate().text_color(tokens.fg3).child(name))
                            .child(div().flex_1().min_w_0().text_color(tokens.fg2).child(value))
                    })),
            )
            .child(div().h(px(8.)))
            .map(|card| match loader.rows.is_empty() {
                true => {
                    card.child(div().text_size(text::SMALL).text_color(tokens.fg3).child(capability("noRequirements")))
                }
                false => card.children(loader.rows.iter().map(|row| {
                    let (label, tone, name) = finding(row.state);
                    let color = if tone == Tone::Neutral { tokens.fg3 } else { tone.color(tokens) };
                    div().w_full().child(hairline(tokens)).child(
                        line()
                            .child(icon(name, px(14.), color))
                            .child(
                                div().flex_1().min_w_0().truncate().child(capability(&format!("features.{}", row.id))),
                            )
                            .child(
                                div()
                                    .font_family(theme::FONT_MONO)
                                    .text_size(text::SMALL)
                                    .text_color(tokens.fg3)
                                    .child(row.requirement.to_string()),
                            )
                            .child(div().w(px(72.)).flex_none().text_right().text_color(color).child(label)),
                    )
                })),
            })
    }

    fn game(&self, matrix: &CapabilityMatrix, current: Option<&str>) -> Option<GameCapabilities> {
        let wanted = self.selected.as_deref().or(current);
        let game = matrix.games.iter().find(|game| Some(game.id.as_str()) == wanted);
        game.or(matrix.games.first()).cloned()
    }
}

fn backend_name(backend: qaqr_core::install::mi_forks::RuntimeBackend) -> &'static str {
    use qaqr_core::install::mi_forks::RuntimeBackend;
    match backend {
        RuntimeBackend::Dx11 => "DX11",
        RuntimeBackend::Vulkan => "Vulkan over DX12",
        RuntimeBackend::VulkanNative => "Vulkan",
    }
}

impl SettingsPart for CapabilitiesPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        let head = head.description(capability("description"));
        let head = match self.matrix.get() {
            Some(matrix) => head.action(
                div()
                    .text_size(text::SMALL)
                    .text_color(cx.tokens().fg3)
                    .child(t!("games.updates.lastChecked", time = moment(matrix.checked_at))),
            ),
            None => head,
        };
        head.action(
            Button::new("refresh", t!("common.actions.refresh"))
                .icon(Lucide::RefreshCw)
                .loading(self.reading)
                .on_click(cx.listener(|page, _, _, cx| page.read(true, cx))),
        )
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        if shown {
            self.read(false, cx);
        }
    }
}

impl Render for CapabilitiesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(matrix) = self.matrix.get().cloned() else {
            return self.matrix.placeholder(handler(cx, |page, _, cx| page.read(true, cx)));
        };
        let tokens = cx.tokens().clone();
        let session = cx.session();
        let current = session.read(cx).game_id().map(str::to_owned).or_else(|| matrix.active_game_id.clone());
        let known = current.as_ref().is_some_and(|id| matrix.games.iter().any(|game| game.id == *id));
        let Some(game) = self.game(&matrix, current.as_deref()) else {
            return EmptyState::new(Lucide::ListChecks, capability("unavailable")).into_any_element();
        };
        // The current game stands first.
        let mut games: Vec<_> = matrix.games.iter().map(|game| (game.id.clone(), game.name.clone())).collect();
        games.sort_by_key(|(id, _)| Some(id) != current.as_ref());
        groups()
            .gap(px(24.))
            .child(chips().children(games.into_iter().map(|(id, name)| {
                Chip::new(SharedString::from(id.clone()), name).selected(id == game.id).on_click(cx.listener(
                    move |page, _, _, cx| {
                        page.selected = Some(id.clone());
                        cx.notify();
                    },
                ))
            })))
            .when(!matrix.config_known, |page| {
                page.child(Notice::new(Tone::Warning, capability("advice.configUnavailable")))
            })
            .when(!known && current.is_some(), |page| page.child(Notice::new(Tone::Info, capability("customGame"))))
            .when_some(game.launch_mode.clone(), |page, mode| {
                page.child(div().text_color(tokens.fg2).child(t!("capabilities.launch", mode = mode)))
            })
            .children(
                game.loaders
                    .iter()
                    .map(|loader| self.loader(loader, Some(&loader.id) == game.current_loader.as_ref(), &tokens)),
            )
            .into_any_element()
    }
}
