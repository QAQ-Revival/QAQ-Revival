//! The publish dialog: what it remembers about authors and sources, and how a task is going.

use url::Url;

use crate::{
    api::market::GameVersion,
    developer::{
        LogLevel,
        publish::{PublishLinks, PublishStep, UploadMetrics},
    },
    prelude::*,
};

const MAX_AUTHORS: usize = 30;
const MAX_SOURCES: usize = 80;
const MAX_SOURCES_OF_AUTHOR: usize = 20;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AuthorEntry {
    pub name: String,
    pub sources: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SourceEntry {
    pub url: String,
    pub author: String,
    pub updated_at: i64,
}

/// What was entered for a game before, the latest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PublishPreferences {
    pub last_game_version: String,
    pub authors: Vec<AuthorEntry>,
    pub recent_sources: Vec<SourceEntry>,
}

/// An address as the comparison uses it. Text that is no address stays.
pub fn normalize_source(value: &str) -> String {
    let text = value.trim();
    Url::parse(text).map_or_else(|_| text.to_owned(), |url| url.to_string())
}

impl PublishPreferences {
    fn key(game_id: &str) -> String {
        format!("qaqm-dev-publish-prefs:{}", if game_id.is_empty() { "endfield" } else { game_id })
    }

    pub fn load(game_id: &str) -> Self {
        prefs::json::<Self>(&Self::key(game_id)).unwrap_or_default().normalized()
    }

    pub fn save(&self, game_id: &str) {
        prefs::set_json(&Self::key(game_id), self);
    }

    fn normalized(self) -> Self {
        let mut result = Self { last_game_version: self.last_game_version.trim().into(), ..Default::default() };
        for author in self.authors {
            let name = author.name.trim();
            if name.is_empty() || result.author(name).is_some() {
                continue;
            }
            let mut sources: Vec<String> = Vec::new();
            for source in author.sources.iter().map(|source| normalize_source(source)) {
                if !source.is_empty() && !sources.contains(&source) {
                    sources.push(source);
                }
            }
            sources.truncate(MAX_SOURCES_OF_AUTHOR);
            result.authors.push(AuthorEntry { name: name.into(), sources });
        }
        for source in self.recent_sources {
            let url = normalize_source(&source.url);
            if !url.is_empty() && !result.recent_sources.iter().any(|known| known.url == url) {
                result.recent_sources.push(SourceEntry { url, author: source.author.trim().into(), ..source });
            }
        }
        result.authors.truncate(MAX_AUTHORS);
        result.recent_sources.truncate(MAX_SOURCES);
        result
    }

    fn author(&self, name: &str) -> Option<&AuthorEntry> {
        let name = name.trim().to_lowercase();
        self.authors.iter().find(|author| author.name.to_lowercase() == name)
    }

    /// The author a source was published for before.
    pub fn author_of(&self, source: &str) -> Option<&str> {
        let source = normalize_source(source);
        if source.is_empty() {
            return None;
        }
        let recent = self.recent_sources.iter().find(|item| item.url == source && !item.author.is_empty());
        let author = || self.authors.iter().find(|author| author.sources.contains(&source)).map(|author| author.name.as_str());
        recent.map(|item| item.author.as_str()).or_else(author)
    }

    /// Remembers what was entered. Empty values change nothing.
    pub fn remember(&mut self, game_version: &str, author: &str, source: &str) {
        let (game_version, author, source) = (game_version.trim(), author.trim(), normalize_source(source));
        if !game_version.is_empty() {
            self.last_game_version = game_version.into();
        }
        if !author.is_empty() {
            let known = self.authors.iter().position(|item| item.name.to_lowercase() == author.to_lowercase());
            let mut entry = known.map(|index| self.authors.remove(index)).unwrap_or_default();
            entry.name = author.into();
            if !source.is_empty() {
                entry.sources.retain(|known| *known != source);
                entry.sources.insert(0, source.clone());
            }
            self.authors.insert(0, entry);
        }
        if !source.is_empty() {
            let author = if author.is_empty() { self.author_of(&source).unwrap_or_default().into() } else { author.into() };
            self.recent_sources.retain(|known| known.url != source);
            let updated_at = chrono::Utc::now().timestamp_millis();
            self.recent_sources.insert(0, SourceEntry { url: source, author, updated_at });
        }
        *self = std::mem::take(self).normalized();
    }

    /// The sources offered while typing: those of the author first, then recent ones.
    pub fn sources(&self, author: &str) -> Vec<(&str, &str)> {
        fn of(author: &AuthorEntry) -> impl Iterator<Item = (&str, &str)> {
            author.sources.iter().map(|url| (url.as_str(), author.name.as_str()))
        }
        let mut options: Vec<(&str, &str)> = Vec::new();
        let own = self.author(author).into_iter().flat_map(of);
        let recent = self.recent_sources.iter().map(|item| (item.url.as_str(), item.author.as_str()));
        let all = self.authors.iter().flat_map(of);
        for option in own.chain(recent).chain(all) {
            if !options.iter().any(|known| known.0 == option.0) {
                options.push(option);
            }
        }
        options
    }
}

/// The versions of a game, the newest first. The server lists those of all games and begins with
/// the first one a game had.
pub fn versions_of(versions: &[GameVersion], game_id: &str) -> Vec<String> {
    let of_game = |version: &&GameVersion| matches!(version.game_id.as_str(), "" | "all") || version.game_id == game_id;
    let mut names: Vec<String> = Vec::new();
    for version in versions.iter().filter(of_game) {
        let known = names.iter().any(|name| name.eq_ignore_ascii_case(&version.version));
        if !version.version.is_empty() && !known {
            names.push(version.version.clone());
        }
    }
    let numbers = |name: &str| -> Vec<u64> {
        name.split(|digit: char| !digit.is_ascii_digit()).filter_map(|part| part.parse().ok()).collect()
    };
    names.sort_by_key(|name| std::cmp::Reverse(numbers(name)));
    names
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PublishPhase {
    #[default]
    Form,
    Publishing,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub message: String,
    pub level: LogLevel,
}

/// How a publishing task is going, built up from the steps it reports.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PublishState {
    pub phase: PublishPhase,
    pub step: u32,
    pub total: u32,
    pub message: String,
    pub metrics: Option<UploadMetrics>,
    pub links: PublishLinks,
    /// The final message, of success or failure.
    pub result: String,
    pub logs: Vec<LogLine>,
}

impl PublishState {
    /// A task that was just started. A retry keeps the links that are known already.
    pub fn started(message: impl Into<String>, links: PublishLinks) -> Self {
        Self { phase: PublishPhase::Publishing, total: 5, message: message.into(), links, ..Default::default() }
    }

    fn log(&mut self, message: impl Into<String>, level: LogLevel) {
        self.logs.push(LogLine { message: message.into(), level });
    }

    pub fn fail(&mut self, message: impl Into<String>) {
        self.result = message.into();
        self.phase = PublishPhase::Failed;
        self.log(self.result.clone(), LogLevel::Error);
    }

    /// `done` is the result when a successful script says nothing itself.
    pub fn apply(&mut self, step: &PublishStep, done: &str) {
        match step {
            PublishStep::Progress { step, total, message } => {
                (self.step, self.total, self.message) = (*step, *total, message.clone());
                self.log(format!("[{step}/{total}] {message}"), LogLevel::Progress);
            }
            PublishStep::Log { message, level } => {
                self.links.merge(PublishLinks::from_log(message));
                if let Some(metrics) = UploadMetrics::from_log(message) {
                    self.metrics = Some(metrics);
                }
                self.log(message.clone(), *level);
            }
            PublishStep::Success { message, links } => {
                self.links.merge(links.clone());
                self.result = if message.is_empty() { done.into() } else { message.clone() };
                self.phase = PublishPhase::Done;
            }
            PublishStep::Failure { message } => self.fail(message.clone()),
            PublishStep::Finished { exit_code } => {
                if *exit_code != 0 && self.phase == PublishPhase::Publishing {
                    self.result = t!("market.cloud.processExited", exitCode = exit_code);
                    self.phase = PublishPhase::Failed;
                }
            }
        }
    }

    /// The text of the log, for a file or the clipboard.
    pub fn log_text(&self) -> String {
        self.logs.iter().map(|line| line.message.as_str()).collect::<Vec<_>>().join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_are_remembered_with_their_author() {
        let mut preferences = PublishPreferences::default();
        preferences.remember("2.1", "Ann", "https://site.example/a");
        preferences.remember("", "Bob", "https://site.example/b");
        preferences.remember("", "ANN", "https://site.example");
        assert_eq!(preferences.last_game_version, "2.1");
        let authors: Vec<_> = preferences.authors.iter().map(|author| (author.name.as_str(), author.sources.len())).collect();
        assert_eq!(authors, [("ANN", 2), ("Bob", 1)]);
        assert_eq!(preferences.author_of(" https://site.example/ "), Some("ANN"));
        assert_eq!(preferences.author_of("https://site.example/b"), Some("Bob"));
        preferences.remember("", "", "https://site.example/b");
        assert_eq!(preferences.recent_sources[0].author, "Bob");
        let urls: Vec<_> = preferences.sources("ann").into_iter().map(|source| source.0).collect();
        assert_eq!(urls, ["https://site.example/", "https://site.example/a", "https://site.example/b"]);
        let text = serde_json::to_string(&preferences).unwrap();
        assert!(text.starts_with(r#"{"lastGameVersion":"2.1","authors":[{"name":"ANN","sources":["#), "{text}");
    }

    #[test]
    fn versions_are_those_of_the_game_and_begin_with_the_newest() {
        let version = |game: &str, version: &str| GameVersion { game_id: game.into(), version: version.into() };
        let listed = [
            version("endfield", "v1.0"),
            version("endfield", "v1.9"),
            version("honkai-star-rail", "v4.4"),
            version("endfield", "v1.10"),
            version("endfield", "V1.9"),
        ];
        assert_eq!(versions_of(&listed, "endfield"), ["v1.10", "v1.9", "v1.0"]);
        assert!(versions_of(&listed, "arknights").is_empty());
    }

    #[test]
    fn a_task_ends_as_the_script_says_or_with_its_exit_code() {
        let log = |message: &str| PublishStep::Log { message: message.into(), level: LogLevel::Info };
        let mut state = PublishState::started("starting", PublishLinks::default());
        state.apply(&PublishStep::Progress { step: 2, total: 6, message: "upload".into() }, "");
        state.apply(&log("市场 ID: 42"), "");
        state.apply(&log("R2 10% 1 MB/10 MB"), "");
        state.apply(&log("夸克: https://q/1"), "");
        assert_eq!((state.step, state.total, state.links.mod_id, state.links.quark.as_str()), (2, 6, Some(42), "https://q/1"));
        let mut failed = state.clone();
        failed.apply(&PublishStep::Finished { exit_code: 1 }, "");
        assert_eq!(failed.phase, PublishPhase::Failed);
        state.apply(&PublishStep::Success { message: String::new(), links: PublishLinks::default() }, "published");
        state.apply(&PublishStep::Finished { exit_code: 1 }, "");
        assert_eq!((state.phase, state.result.as_str()), (PublishPhase::Done, "published"));
        assert_eq!(state.log_text().lines().next(), Some("[2/6] upload"));
    }
}
