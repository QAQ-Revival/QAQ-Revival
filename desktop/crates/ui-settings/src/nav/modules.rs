//! Which pages there are and how they are grouped.
//!
//! A game's settings are peer modules: the game itself, its picture and its Mod loaders. Endfield
//! has four loaders. A module that names a `loader` belongs to it and is folded away while the
//! loader is not in use. Page ids are stable, links from other pages use them.

use qaqr_core::{api::games::GameInfo, t};
use qaqr_ui::prelude::Lucide;

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub id: &'static str,
    pub icon: Lucide,
    pub label: String,
    /// The label, or with the loader's name when the label alone does not say whose page it is.
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub id: &'static str,
    pub label: String,
    /// The loader this module belongs to, when the game has others beside it.
    pub loader: Option<&'static str>,
    pub pages: Vec<Page>,
}

fn page(id: &'static str, icon: Lucide, label: impl Into<String>) -> Page {
    let label = label.into();
    Page { id, icon, title: label.clone(), label }
}

fn module(id: &'static str, label: impl Into<String>, pages: Vec<Page>) -> Module {
    Module { id, label: label.into(), loader: None, pages }
}

/// How the manager looks and behaves, then what it keeps and how to look after it.
pub fn general() -> Vec<Module> {
    vec![
        module(
            "app",
            t!("settings.scope.general"),
            vec![
                page("general", Lucide::SlidersHorizontal, t!("settings.categories.basics")),
                page("appearance", Lucide::Palette, t!("settings.categories.appearance")),
                page("shortcuts", Lucide::PictureInPicture2, t!("settings.categories.overlay")),
            ],
        ),
        module(
            "upkeep",
            t!("settings.scope.upkeep"),
            vec![
                page("persist", Lucide::Database, t!("settings.categories.persist")),
                page("capabilities", Lucide::ListChecks, t!("capabilities.title")),
                page("logs", Lucide::ScrollText, t!("settings.logs.title")),
                page("maintenance", Lucide::Wrench, t!("settings.categories.maintenance")),
                page("about", Lucide::Info, t!("settings.categories.about")),
            ],
        ),
    ]
}

/// The importer a game's Mods are made for.
fn importer(game_id: &str) -> Option<&'static str> {
    Some(match game_id {
        "endfield" => "EFMI",
        "genshin-impact" => "GIMI",
        "zzz" => "ZZMI",
        "wuthering-waves" => "WWMI",
        "honkai-star-rail" => "SRMI",
        _ => return None,
    })
}

/// The Mod loader the second module of a game is named after.
pub fn loader_name(game_id: &str) -> String {
    match game_id {
        "azur-promilia" => "APMI".into(),
        "arknights" => "Arknights Loader".into(),
        _ => importer(game_id).map_or_else(|| t!("settings.game.loaderModule"), str::to_owned),
    }
}

pub fn of_game(game_id: &str) -> Vec<Module> {
    let pak = matches!(game_id, "neverness-to-everness" | "silver-palace");
    let endfield = game_id == "endfield";
    let arknights = game_id == "arknights";
    let promilia = game_id == "azur-promilia";
    let overview = |id, loader: &str| Page {
        title: loader.to_owned(),
        ..page(id, Lucide::LayoutGrid, t!("settings.game.overview"))
    };
    let hotkeys = |id, loader: &str| {
        let label = t!("settings.game.hotkeys");
        Page { title: format!("{loader} {label}"), ..page(id, Lucide::Keyboard, label) }
    };
    let mut modules = Vec::new();

    let mut game = vec![page("game-paths", Lucide::Folder, t!("settings.game.pathAndUpdate"))];
    if qaqr_core::api::games::supports_steam_bridge(game_id) {
        game.push(page("steam-bridge", Lucide::Link, t!("settings.game.steamBridge")));
    }
    modules.push(module("game", t!("settings.game.gameModule"), game));

    // Arknights is 2D: nothing for DLSS to work on, and it has a sharpening of its own. NVIDIA has no
    // profile of Azur Promilia. Asset bundles and Pak files hold no loose textures a loader uploads.
    let mut picture = Vec::new();
    if arknights {
        picture.push(page("arknights-quality", Lucide::Hd, t!("arknights.settings.quality")));
    } else if !promilia {
        picture.push(page("enhance", Lucide::Sparkles, t!("settings.enhance.title")));
    }
    if endfield {
        picture.push(page("endfield-hdr", Lucide::Sun, "HDR"));
    }
    if game_id == "wuthering-waves" {
        picture.push(page("wuwa-tuning", Lucide::Monitor, t!("settings.game.rendering")));
    }
    if !arknights && !pak {
        picture.push(page("texture-memory", Lucide::MemoryStick, t!("settings.textures.page")));
    }
    if !picture.is_empty() {
        modules.push(module("picture", t!("settings.game.pictureModule"), picture));
    }

    if endfield {
        modules.push(Module {
            loader: Some("efmr"),
            ..module(
                "efmr",
                "EFMR",
                vec![
                    overview("efmr", "EFMR"),
                    page("efmr-native", Lucide::Shirt, t!("settings.efmr.pages.mods")),
                    page("efmr-view", Lucide::Monitor, t!("settings.efmr.pages.view")),
                    page("efmr-camera", Lucide::Camera, t!("settings.efmr.pages.camera")),
                    hotkeys("efmr-hotkeys", "EFMR"),
                    page("efmr-diagnostics", Lucide::Activity, t!("desktop.efmr.diagnostics.title")),
                ],
            )
        });
    }
    if pak {
        modules.push(module("pak", "Pak", vec![overview("pak", "Pak")]));
    } else if promilia {
        modules.push(module("apmi", "APMI", vec![overview("apmi", "APMI"), hotkeys("loader-hotkeys", "APMI")]));
    } else {
        let name = loader_name(game_id);
        let mut loader = vec![overview("loader-overview", &name)];
        if importer(game_id).is_some() {
            loader.push(page("loader-components", Lucide::Package, t!("settings.game.components")));
            loader.push(hotkeys("loader-hotkeys", &name));
        }
        if game_id == "genshin-impact" {
            loader.push(page("genshin-anticrash", Lucide::Shield, t!("settings.game.antiError")));
            loader.push(page("genshin-compatibility", Lucide::Activity, t!("settings.game.compatibility")));
        }
        if arknights {
            loader.push(page("arknights-input", Lucide::MousePointer2, t!("arknights.settings.input")));
        }
        modules.push(Module { loader: endfield.then_some("efmi"), ..module("loader", name, loader) });
    }
    if endfield {
        modules.push(Module {
            loader: Some("eff"),
            ..module("eff", "EFF", vec![overview("eff", "EFF"), hotkeys("eff-hotkeys", "EFF")])
        });
        modules.push(Module {
            loader: Some("be"),
            ..module("be", "BEM", vec![overview("be", "BEM")])
        });
    }
    modules
}

/// Where the content of a page that became part of another one went. A remembered or linked id
/// still opens it.
pub fn resolve(id: &str) -> &str {
    match id {
        "game-updates" => "game-paths",
        "efmi-vulkan" | "wuwa-dx12" => "loader-components",
        "efmi-native" => "efmr-native",
        "eff-components" => "eff",
        "arknights-tools" => "loader-overview",
        id => id,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoaderState {
    Enabled,
    Disabled,
    Missing,
}

impl LoaderState {
    /// Whether the loader of a module is in use. `None` for a module that is not about one of
    /// several loaders; a loader the game does not list is not installed.
    pub fn of(game: Option<&GameInfo>, module: &Module) -> Option<Self> {
        let id = module.loader?;
        let loader = game.and_then(|game| game.mod_loaders.iter().find(|loader| loader.id == id));
        Some(match loader {
            Some(loader) if loader.enabled => Self::Enabled,
            Some(_) => Self::Disabled,
            None => Self::Missing,
        })
    }

    pub fn label(self) -> String {
        t!(match self {
            Self::Enabled => "settings.loaders.states.enabled",
            Self::Disabled => "settings.loaders.states.disabled",
            Self::Missing => "settings.loaders.states.missing",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAMES: [&str; 9] = [
        "endfield",
        "arknights",
        "genshin-impact",
        "zzz",
        "wuthering-waves",
        "honkai-star-rail",
        "neverness-to-everness",
        "silver-palace",
        "azur-promilia",
    ];

    fn ids(modules: &[Module]) -> Vec<&'static str> {
        modules.iter().flat_map(|module| module.pages.iter().map(|page| page.id)).collect()
    }

    #[test]
    fn every_page_is_listed_once_and_has_a_name() {
        for game in GAMES {
            let modules = of_game(game);
            let mut seen = ids(&modules);
            let count = seen.len();
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), count, "{game}");
            for page in modules.iter().flat_map(|module| &module.pages) {
                assert!(!page.label.contains('.'), "{game}: {}", page.label);
            }
        }
        assert_eq!(ids(&general()).len(), 8);
    }

    #[test]
    fn games_have_the_pages_that_fit_them() {
        for id in GAMES {
            assert_eq!(
                ids(&of_game(id)).contains(&"steam-bridge"),
                matches!(id, "endfield" | "wuthering-waves" | "zzz" | "neverness-to-everness"),
                "{id}"
            );
        }
        assert_eq!(
            ids(&of_game("endfield")),
            [
                "game-paths",
                "steam-bridge",
                "enhance",
                "endfield-hdr",
                "texture-memory",
                "efmr",
                "efmr-native",
                "efmr-view",
                "efmr-camera",
                "efmr-hotkeys",
                "efmr-diagnostics",
                "loader-overview",
                "loader-components",
                "loader-hotkeys",
                "eff",
                "eff-hotkeys",
                "be",
            ]
        );
        assert_eq!(
            ids(&of_game("arknights")),
            ["game-paths", "arknights-quality", "loader-overview", "arknights-input"]
        );
        assert_eq!(ids(&of_game("silver-palace")), ["game-paths", "enhance", "pak"]);
        assert_eq!(ids(&of_game("azur-promilia")), ["game-paths", "texture-memory", "apmi", "loader-hotkeys"]);
        for old in ["efmi-vulkan", "efmi-native", "eff-components", "game-updates"] {
            assert!(ids(&of_game("endfield")).contains(&resolve(old)));
        }
    }
}
