//! The sites and the section each has for a game.

use std::collections::BTreeMap;

use crate::prelude::*;

/// Where a post comes from. The first five are read as web sites, the last two are archives
/// with an API of their own, see [`market::pawchive`](crate::market::pawchive).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Gamebanana,
    Arca,
    Loverslab,
    Huiyue,
    Keke,
    Pawchive,
    Kemono,
}

pub struct Game {
    pub id: &'static str,
    /// The name Huiyue files the game under.
    pub name: &'static str,
    /// GameBanana's number of the game.
    pub banana: u64,
}

/// Verified game sections. A game that is not here has no section until one is configured.
pub static GAMES: [Game; 8] = [
    Game { id: "endfield", name: "终末地", banana: 21842 },
    Game { id: "wuthering-waves", name: "鸣潮", banana: 20357 },
    Game { id: "genshin-impact", name: "原神", banana: 8552 },
    Game { id: "zzz", name: "绝区零", banana: 19567 },
    Game { id: "honkai-star-rail", name: "星穹铁道", banana: 18366 },
    Game { id: "neverness-to-everness", name: "异环", banana: 23012 },
    Game { id: "silver-palace", name: "白银之城", banana: 24145 },
    Game { id: "azur-promilia", name: "蓝色星原", banana: 26516 },
];

pub fn game(id: &str) -> Option<&'static Game> {
    GAMES.iter().find(|game| game.id == id)
}

/// Another list of the same site, such as a second topic.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExtraSection {
    pub label: String,
    pub url: String,
}

/// A site as one game sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Site {
    pub id: Source,
    pub label: String,
    pub home: String,
    /// The game's section, or the home page when there is none.
    pub url: String,
    pub game_id: String,
    pub game_name: String,
    pub has_section: bool,
    /// The user chose the section himself.
    pub custom: bool,
    pub note: String,
    pub extra: Vec<ExtraSection>,
}

/// Sections the user configured: site, then game, then address. `mod-site-sections.json`.
pub type Overrides = BTreeMap<String, BTreeMap<String, String>>;

impl Source {
    pub const SITES: [Self; 5] = [Self::Gamebanana, Self::Arca, Self::Loverslab, Self::Huiyue, Self::Keke];

    pub fn id(self) -> &'static str {
        match self {
            Self::Gamebanana => "gamebanana",
            Self::Arca => "arca",
            Self::Loverslab => "loverslab",
            Self::Huiyue => "huiyue",
            Self::Keke => "keke",
            Self::Pawchive => "pawchive",
            Self::Kemono => "kemono",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::SITES.into_iter().chain([Self::Pawchive, Self::Kemono]).find(|source| source.id() == id)
    }

    pub fn is_archive(self) -> bool {
        matches!(self, Self::Pawchive | Self::Kemono)
    }

    /// The name shown for the source.
    pub fn label(self) -> String {
        match self {
            Self::Gamebanana => t!("backend.modSites.gamebananaLabel"),
            Self::Arca => t!("backend.modSites.arcaLabel"),
            Self::Loverslab => "LoversLab".into(),
            Self::Huiyue => t!("backend.modSites.huiyueLabel"),
            Self::Keke => t!("backend.modSites.kekeLabel"),
            Self::Pawchive => "Pawchive".into(),
            Self::Kemono => "Kemono".into(),
        }
    }

    pub fn home(self) -> &'static str {
        match self {
            Self::Gamebanana => "https://gamebanana.com/",
            Self::Arca => "https://arca.live/",
            Self::Loverslab => "https://www.loverslab.com/",
            Self::Huiyue => "https://huiyue.org/",
            Self::Keke => "https://kekehxl.org/",
            Self::Pawchive => "https://pawchive.pw/",
            Self::Kemono => "https://kemono.cr/",
        }
    }

    fn hosts(self) -> &'static [&'static str] {
        match self {
            Self::Gamebanana => &["gamebanana.com"],
            Self::Arca => &["arca.live"],
            Self::Loverslab => &["loverslab.com"],
            Self::Huiyue => &["huiyue.org"],
            Self::Keke => &["kekehxl.org", "kekehxl.top"],
            Self::Pawchive => &["pawchive.pw"],
            Self::Kemono => &["kemono.cr"],
        }
    }

    fn note(self) -> String {
        match self {
            Self::Gamebanana => t!("backend.modSites.gamebananaNote"),
            Self::Arca => t!("backend.modSites.arcaNote"),
            Self::Loverslab => t!("backend.modSites.loverslabNote"),
            Self::Huiyue => t!("backend.modSites.huiyueNote"),
            Self::Keke => t!("backend.modSites.kekeNote"),
            Self::Pawchive | Self::Kemono => String::new(),
        }
    }

    fn section(self, game: &Game) -> Option<String> {
        let section = match (self, game.id) {
            (Self::Gamebanana, _) => return Some(format!("https://gamebanana.com/mods/games/{}", game.banana)),
            (Self::Arca, "endfield") => "https://arca.live/b/thingzyoa?category=enFielMd",
            (Self::Arca, "wuthering-waves") => "https://arca.live/b/thingzyoa",
            (Self::Loverslab, "endfield") => {
                "https://www.loverslab.com/topic/262069-arknights-endfield-nude-mods"
            }
            (Self::Loverslab, "wuthering-waves") => "https://www.loverslab.com/topic/231084-req-wuthering-waves",
            (Self::Huiyue, "wuthering-waves") => "https://huiyue.org/#page=c7ab0d38c4d283468c5f5b44",
            (Self::Huiyue, "zzz") => "https://huiyue.org/#page=e9460edbfd6e8da0f2d21e5d",
            (Self::Huiyue, "endfield") => "https://huiyue.org/#page=898ed52c298c60d95a8c9888",
            (Self::Huiyue, "neverness-to-everness") => "https://huiyue.org/#page=3955fe7c22f2ae1923799433",
            (Self::Huiyue, "honkai-star-rail") => "https://huiyue.org/#page=9e30eaef61cb3f27c43b242c",
            (Self::Keke, "endfield") => "https://kekehxl.org/product-category/endfield-mod/",
            (Self::Keke, "wuthering-waves") => "https://kekehxl.org/product-category/wutheringwaves-mod/",
            _ => return None,
        };
        Some(section.into())
    }

    fn extra(self, game: &str) -> Vec<ExtraSection> {
        match (self, game) {
            (Self::Loverslab, "endfield") => vec![ExtraSection {
                label: t!("backend.modSites.adultTheme"),
                url: "https://www.loverslab.com/topic/264464-nude-arknights-endfield-mod-series".into(),
            }],
            _ => Vec::new(),
        }
    }
}

/// An `https` address without an account or a port in it.
pub fn safe_web_url(value: &str) -> Option<url::Url> {
    let url = url::Url::parse(value).ok()?;
    let plain = url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none();
    plain.then_some(url)
}

/// True for an address on one of the site's own hosts.
pub fn site_url(value: &str, source: Source) -> bool {
    let Some(url) = safe_web_url(value) else { return false };
    let host = url.host_str().unwrap_or_default();
    source.hosts().iter().any(|domain| {
        host == *domain || host.strip_suffix(domain).is_some_and(|rest| rest.ends_with('.'))
    })
}

pub fn resolve_site(source: Source, game_id: &str, overrides: &Overrides) -> Result<Site> {
    ensure!(!source.is_archive(), t!("backend.modSites.sourceUnsupported"));
    let game = game(game_id);
    let custom = overrides
        .get(source.id())
        .and_then(|sections| sections.get(game_id))
        .filter(|url| !url.is_empty());
    let section = custom
        .filter(|url| site_url(url, source))
        .cloned()
        .or_else(|| game.and_then(|game| source.section(game)));
    Ok(Site {
        id: source,
        label: source.label(),
        home: source.home().into(),
        has_section: section.is_some(),
        url: section.unwrap_or_else(|| source.home().into()),
        game_id: game_id.into(),
        game_name: game.map(|game| game.name.into()).unwrap_or_else(|| t!("backend.fixes.service.currentGame")),
        custom: custom.is_some(),
        note: source.note(),
        extra: source.extra(game_id),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(source: Source, game: &str) -> Site {
        resolve_site(source, game, &Overrides::new()).unwrap()
    }

    #[test]
    fn games_share_sources_and_an_unknown_section_never_falls_back_to_another_game() {
        for game in &GAMES {
            assert!(site(Source::Gamebanana, game.id).has_section);
        }
        assert!(site(Source::Arca, "endfield").url.contains("category=enFielMd"));
        assert_eq!(site(Source::Arca, "wuthering-waves").url, "https://arca.live/b/thingzyoa");
        assert!(site(Source::Keke, "wuthering-waves").url.contains("wutheringwaves-mod"));
        assert!(!site(Source::Huiyue, "genshin-impact").has_section);
        assert_eq!(site(Source::Loverslab, "zzz").url, "https://www.loverslab.com/");
        assert_eq!(site(Source::Loverslab, "endfield").extra.len(), 1);
        for url in [
            "file:///C:/a",
            "https://gamebanana.com.evil.test/a",
            "https://evilgamebanana.com/a",
            "https://user@gamebanana.com/a",
            "https://gamebanana.com:123/a",
        ] {
            assert!(!site_url(url, Source::Gamebanana), "{url}");
        }
        assert!(site_url("https://www.loverslab.com/topic/1-a", Source::Loverslab));
    }

    #[test]
    fn a_configured_section_wins_only_on_the_same_site() {
        let configured = |url: &str| {
            let games = BTreeMap::from([("zzz".to_owned(), url.to_owned())]);
            resolve_site(Source::Arca, "zzz", &Overrides::from([("arca".to_owned(), games)])).unwrap()
        };
        let own = configured("https://arca.live/b/zenless");
        assert_eq!((own.url.as_str(), own.has_section, own.custom), ("https://arca.live/b/zenless", true, true));
        assert_eq!(configured("https://evil.test/b/zenless").url, "https://arca.live/");
    }
}
