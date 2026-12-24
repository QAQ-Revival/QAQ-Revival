//! The sources of posts and the section a site has for a game.

use crate::prelude::*;

/// Where a post or a download comes from. GameBanana is read here, the last two are archives, see
/// [`market::pawchive`](crate::market::pawchive). The others are no longer read; saved downloads
/// still name them.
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

/// A site as one game sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Site {
    pub id: Source,
    pub label: String,
    /// The game's section, or the home page when there is none.
    pub url: String,
    pub game_id: String,
    pub game_name: String,
    pub has_section: bool,
}

impl Source {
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
        let all =
            [Self::Gamebanana, Self::Arca, Self::Loverslab, Self::Huiyue, Self::Keke, Self::Pawchive, Self::Kemono];
        all.into_iter().find(|source| source.id() == id)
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

/// The site for a game. `custom` is the section the user configured.
pub fn resolve_site(source: Source, game_id: &str, custom: Option<&str>) -> Result<Site> {
    ensure!(source == Source::Gamebanana, t!("backend.modSites.sourceUnsupported"));
    let game = game(game_id);
    let section = custom
        .filter(|url| site_url(url, source))
        .map(str::to_owned)
        .or_else(|| game.map(|game| format!("https://gamebanana.com/mods/games/{}", game.banana)));
    Ok(Site {
        id: source,
        label: source.label(),
        has_section: section.is_some(),
        url: section.unwrap_or_else(|| source.home().into()),
        game_id: game_id.into(),
        game_name: game.map(|game| game.name.into()).unwrap_or_else(|| t!("backend.fixes.service.currentGame")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_known_game_has_a_section_and_a_configured_one_wins_only_on_the_same_site() {
        let site = |game: &str, custom| resolve_site(Source::Gamebanana, game, custom).unwrap();
        for game in &GAMES {
            assert!(site(game.id, None).has_section);
        }
        let unknown = site("unknown", None);
        assert_eq!((unknown.has_section, unknown.url.as_str()), (false, "https://gamebanana.com/"));
        assert_eq!(site("unknown", Some("https://gamebanana.com/mods/games/1")).url, "https://gamebanana.com/mods/games/1");
        assert_eq!(site("zzz", Some("https://evil.test/a")).url, "https://gamebanana.com/mods/games/19567");
        assert!(resolve_site(Source::Kemono, "zzz", None).is_err());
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
}
