//! Pages of the games: their loaders, components, fixes and bridges.

pub mod arknights;
pub mod client;
pub mod genshin;
pub mod hotkeys;
pub mod importer;
pub mod overview;
pub mod pak;
pub mod promilia;
pub mod steam;
pub mod tuning;

use std::path::Path;

use qaqr_core::api::games::HotkeyLoader;
use qaqr_ui::prelude::*;

pub use self::{client::ClientVersion, hotkeys::LoaderHotkeysPage};
use crate::registry::PageDef;

pub fn pages() -> Vec<PageDef> {
    vec![
        PageDef::game("loader-overview", |game, window, cx| {
            cx.new(|cx| overview::LoaderOverview::new(game, window, cx)).into()
        })
        .finds(
            "",
            &[
                "settings.game.modsFolder",
                "settings.game.fixerExecutable",
                "settings.adjustGame.title",
                "arknights.settings.loader",
                "arknights.layout.backup",
            ],
        ),
        PageDef::game("loader-components", |game, window, cx| {
            cx.new(|cx| importer::ImporterPage::new(game, window, cx)).into()
        })
        .finds("", &["settings.game.components", "settings.mi.fork.runtime.tag", "settings.mi.fork.core.tag"]),
        PageDef::game("loader-hotkeys", |game, window, cx| {
            cx.new(|cx| LoaderHotkeysPage::new(game, HotkeyLoader::Xxmi, window, cx)).into()
        })
        .finds("", &["settings.hotkeys.rows.reload", "settings.hotkeys.rows.wipe", "settings.hotkeys.rows.input"]),
        PageDef::game("genshin-anticrash", |_, window, cx| {
            cx.new(|cx| genshin::anti_error::AntiErrorPage::new(window, cx)).into()
        })
        .finds(
            "",
            &[
                "settings.genshin.plan.twin",
                "settings.genshin.plan.customComponent",
                "settings.genshin.original.title",
                "settings.genshin.injection.title",
                "settings.genshin.network.title",
            ],
        ),
        PageDef::game("genshin-compatibility", |_, window, cx| {
            cx.new(|cx| genshin::compatibility::CompatibilityPage::new(window, cx)).into()
        })
        .finds("", &["settings.genshin.check.beforeLaunch", "settings.genshin.check.launchArguments"]),
        PageDef::game("wuwa-tuning", |_, window, cx| cx.new(|cx| tuning::TuningPage::new(window, cx)).into())
            .finds("", &["settings.wuwaTuning.profilesPlan"]),
        PageDef::game("pak", |game, window, cx| cx.new(|cx| pak::PakPage::new(game, window, cx)).into())
            .finds("", &["settings.game.modsFolder", "settings.pak.leftovers"]),
        PageDef::game("apmi", |game, window, cx| cx.new(|cx| promilia::ApmiPage::new(game, window, cx)).into())
            .finds("", &["settings.apmi.dataFolder", "settings.game.modsFolder"]),
        PageDef::game("steam-bridge", |game, window, cx| cx.new(|cx| steam::SteamPage::new(game, window, cx)).into())
            .finds("", &["settings.steam.launchMode", "settings.steam.managedSession", "settings.steam.autoSync"]),
        PageDef::game("arknights-quality", |_, window, cx| {
            cx.new(|cx| arknights::quality::QualityPage::new(window, cx)).into()
        })
        .finds("", &["arknights.quality.global", "arknights.originalHD.label"]),
        PageDef::game("arknights-input", |_, window, cx| {
            cx.new(|cx| arknights::input::InputPage::new(window, cx)).into()
        })
        .finds("", &["arknights.cursor.useSystem", "arknights.mouse.label", "arknights.window.label"]),
    ]
}

/// Opens a folder in Explorer.
pub(crate) fn open_path(path: &Path, cx: &mut App) {
    let path = path.to_path_buf();
    cx.background_spawn(async move {
        if let Err(error) = qaqr_core::system::launch::open_with_shell(&path, &path, "") {
            log::warn!("could not open {}: {error:#}", path.display());
        }
    })
    .detach();
}

/// The page where a component comes from.
pub(crate) fn source_button(id: impl Into<ElementId>, address: &str) -> IconButton {
    let address = address.to_owned();
    IconButton::new(id, Lucide::ExternalLink, t!("settings.mi.fork.source"))
        .on_click(move |_, _, cx| cx.open_url(&address))
}

/// What keeps a loader from working, below its versions, with the buttons that help.
pub(crate) fn missing<const N: usize>(title: String, problems: Vec<String>, actions: [Button; N], cx: &App) -> Div {
    let tokens = cx.tokens();
    let list = problems.into_iter().fold(CheckList::new(), |list, problem| list.item(false, problem));
    div()
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .rounded(radius::CARD)
        .bg(tokens.warning_soft)
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
        .child(list)
        .child(div().flex().gap(px(8.)).children(actions))
}

/// Keeps the room of rows that are being read.
pub(crate) fn placeholder_rows(count: usize) -> Div {
    div().flex().flex_col().children((0..count).map(|_| {
        div()
            .h(px(52.))
            .flex()
            .items_center()
            .justify_between()
            .child(Skeleton::new().width(px(160.)).height(px(14.)))
            .child(Skeleton::new().width(px(38.)).height(px(20.)))
    }))
}
