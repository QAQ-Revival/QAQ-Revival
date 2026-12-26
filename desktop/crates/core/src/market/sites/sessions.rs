//! One session per site: its section settings, its cookies and the visits of the user.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs, io,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use reqwest::blocking::Client;

use super::{
    browser::{self, BrowserDownload, OpenRequest, PageState, SiteBrowser, Step, Visit},
    cookies::Jar,
    definitions::{Site, Source, resolve_site, safe_web_url, site_url},
    fetch::{self, Reply},
    verification::{can_finish, verify_required},
};
use crate::{
    json_store,
    market::{archive_media::allowed_file_url, center, post_links},
    mods::source_links::public_page,
    net,
    prelude::*,
};

/// A site's session or settings changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteChanged {
    pub source: Source,
    /// Something the user should know, such as a download that could not be started.
    pub error: Option<String>,
}

pub static SITE_CHANGED: Topic<SiteChanged> = Topic::new();

/// A site as its page shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteState {
    pub site: Site,
    /// Cookies are kept for the site.
    pub has_session: bool,
    /// The section settings could not be read.
    pub warning: Option<String>,
}

/// Why the user visits a site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisitReason {
    /// A request failed with [`verify_url`](super::verification::verify_url). The window closes by
    /// itself once a verification it showed is passed.
    Verify,
    /// He wants to sign in, or opened a link of a post. The window stays until he is done.
    Browse,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VisitRequest {
    pub source: Source,
    pub game_id: String,
    /// An address of the site or of a post, or the token of a private link. Empty for the section.
    pub target: String,
    pub reason: VisitReason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisitOutcome {
    /// Load the list again: the site accepted the user.
    Finished,
    Canceled,
}

const REMEMBERED_LINKS: usize = 2000;

pub fn describe(source: Source, game_id: &str) -> Result<SiteState> {
    sessions().describe(source, game_id)
}

/// Changes a game's section. An empty address restores the default.
pub fn configure(source: Source, game_id: &str, url: &str) -> Result<SiteState> {
    sessions().configure(source, game_id, url)
}

/// Signs out: forgets the site's cookies and everything its browser kept.
pub fn clear(source: Source, game_id: &str) -> Result<SiteState> {
    sessions().clear(source, game_id)
}

/// Shows a page of the site to the user and waits until he is done with it.
pub fn visit(request: &VisitRequest, cancel: &task::CancelToken) -> Result<VisitOutcome> {
    sessions().visit(request, cancel)
}

/// A client with the site's cookies and user agent, for requests and file transfers. Fails while
/// the user is visiting the site. The caller checks the address first.
pub fn client(source: Source) -> Result<Client> {
    sessions().client(source, source.home())
}

/// Asks the site itself or one of its file servers.
pub(super) fn request(source: Source, url: &str, timeout: Duration) -> Result<Reply> {
    ensure!(site_url(url, source) || allowed_file_url(url, source), t!("backend.siteSessions.invalidDownloadUrl"));
    let client = sessions().client(source, url)?;
    fetch::read(net::get(url).client(&client).timeout(timeout), None)
}

/// Remembers the addresses of posts shown to the user. Only these can be opened or drawn.
pub(super) fn remember_links(source: Source, game_id: &str, urls: impl IntoIterator<Item = String>) {
    sessions().remember_links(source, game_id, urls);
}

pub(super) fn is_remembered(source: Source, game_id: &str, url: &str) -> bool {
    sessions().is_remembered(source, game_id, url)
}

/// Folders that only spare a download: kept pictures, and what the browser of GameBanana keeps
/// beside the user's session. Cleaning may delete them whole; one in use by an open window stays.
pub fn cache_folders() -> Vec<PathBuf> {
    let profile = paths::profile_dir().join("site-profiles").join(Source::Gamebanana.id()).join("browser/EBWebView/Default");
    let browser = ["Cache", "Code Cache", "GPUCache", "DawnGraphiteCache", "DawnWebGPUCache"].map(|name| profile.join(name));
    std::iter::once(super::images::folder()).chain(browser).filter(|folder| folder.is_dir()).collect()
}

/// True while the user is on the site himself. Requests wait until he is done.
pub(super) fn is_visited(source: Source) -> bool {
    sessions().session(source).is_ok_and(|session| lock(&session.visit).is_some())
}

fn sessions() -> &'static Sessions {
    static SESSIONS: OnceLock<Sessions> = OnceLock::new();
    SESSIONS.get_or_init(|| Sessions::open(paths::profile_dir().to_owned(), browser::browser()))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The sections the user configured: site, then game, then address. `mod-site-sections.json`.
struct Sections {
    file: PathBuf,
    values: Map<String, Value>,
    /// A file that cannot be read is left as it is and nothing is saved.
    error: Option<String>,
}

impl Sections {
    fn open(file: PathBuf) -> Self {
        let (values, error) = match json_store::read::<Map<String, Value>>(&file) {
            Ok(values) => (values, None),
            Err(_) if !file.exists() => (Map::new(), None),
            Err(_) => (Map::new(), Some(t!("backend.siteSessions.settingsReadFailed"))),
        };
        Self { file, values, error }
    }

    fn get(&self, source: Source, game_id: &str) -> Option<&str> {
        self.values.get(source.id())?.get(game_id)?.as_str()
    }

    fn set(&mut self, source: Source, game_id: &str, url: &str) -> Result<()> {
        if let Some(error) = &self.error {
            bail!(error.clone());
        }
        let mut values = self.values.clone();
        let sections = values.entry(source.id()).or_insert_with(|| json!({}));
        if !sections.is_object() {
            *sections = json!({});
        }
        if let Value::Object(sections) = sections {
            if url.is_empty() {
                sections.shift_remove(game_id);
            } else {
                sections.insert(game_id.to_owned(), json!(url));
            }
        }
        json_store::write(&self.file, &values)?;
        self.values = values;
        Ok(())
    }
}

/// The last addresses, up to a limit.
#[derive(Default)]
struct Remembered {
    order: VecDeque<String>,
    known: HashSet<String>,
}

impl Remembered {
    fn add(&mut self, url: String) {
        if self.known.insert(url.clone()) {
            self.order.push_back(url);
        }
        while self.order.len() > REMEMBERED_LINKS {
            if let Some(oldest) = self.order.pop_front() {
                self.known.remove(&oldest);
            }
        }
    }
}

struct Session {
    /// The browser's data and our copy of its cookies.
    folder: PathBuf,
    jar: Arc<Jar>,
    /// With the user agent it was built for.
    client: Mutex<Option<(String, Client)>>,
    /// The visit that is going on: its number, and what ends it.
    visit: Mutex<Option<(u64, task::CancelToken)>>,
    /// Visits whose downloads may still be running.
    ended: Mutex<Vec<task::CancelToken>>,
}

struct Sessions {
    folder: PathBuf,
    browser: &'static dyn SiteBrowser,
    sections: Mutex<Sections>,
    sessions: Mutex<HashMap<Source, Arc<Session>>>,
    links: Mutex<HashMap<(Source, String), Remembered>>,
}

impl Sessions {
    fn open(folder: PathBuf, browser: &'static dyn SiteBrowser) -> Self {
        Self {
            sections: Mutex::new(Sections::open(folder.join("mod-site-sections.json"))),
            folder,
            browser,
            sessions: Mutex::default(),
            links: Mutex::default(),
        }
    }

    fn session(&self, source: Source) -> Result<Arc<Session>> {
        ensure!(source == Source::Gamebanana, t!("backend.modSites.sourceUnsupported"));
        let mut sessions = lock(&self.sessions);
        let session = sessions.entry(source).or_insert_with(|| {
            let folder = self.folder.join("site-profiles").join(source.id());
            Arc::new(Session {
                jar: Arc::new(Jar::open(folder.join("session.json"))),
                folder,
                client: Mutex::default(),
                visit: Mutex::default(),
                ended: Mutex::default(),
            })
        });
        Ok(session.clone())
    }

    fn site(&self, source: Source, game_id: &str) -> Result<Site> {
        resolve_site(source, game_id, lock(&self.sections).get(source, game_id))
    }

    fn describe(&self, source: Source, game_id: &str) -> Result<SiteState> {
        Ok(SiteState {
            site: self.site(source, game_id)?,
            has_session: !self.session(source)?.jar.is_empty(),
            warning: lock(&self.sections).error.clone(),
        })
    }

    fn configure(&self, source: Source, game_id: &str, url: &str) -> Result<SiteState> {
        ensure!(source == Source::Gamebanana, t!("backend.modSites.sourceUnsupported"));
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"_-".contains(&byte);
        let valid = (1..=100).contains(&game_id.len()) && game_id.bytes().all(plain) && game_id != "__proto__";
        ensure!(valid, t!("backend.siteSessions.invalidGameId"));
        let url = url.trim();
        let valid = url.is_empty() || (site_url(url, source) && url.len() <= 2000);
        ensure!(valid, t!("backend.siteSessions.httpsSectionRequired"));
        lock(&self.sections).set(source, game_id, url)?;
        self.describe(source, game_id)
    }

    fn clear(&self, source: Source, game_id: &str) -> Result<SiteState> {
        let session = self.session(source)?;
        session.jar.close();
        let current = lock(&session.visit).take().map(|(_, stop)| stop);
        for stop in lock(&session.ended).drain(..).chain(current) {
            stop.cancel();
        }
        // The browser needs a moment to let go of its files.
        let mut attempts = 0;
        while let Err(error) = fs::remove_dir_all(&session.folder) {
            if error.kind() == io::ErrorKind::NotFound {
                break;
            }
            attempts += 1;
            ensure!(attempts < 25, "{}: {error}", session.folder.display());
            std::thread::sleep(Duration::from_millis(200));
        }
        lock(&self.sessions).remove(&source);
        SITE_CHANGED.emit(SiteChanged { source, error: None });
        self.describe(source, game_id)
    }

    fn client(&self, source: Source, url: &str) -> Result<Client> {
        if source.is_archive() {
            return Ok(net::client().clone());
        }
        let session = self.session(source)?;
        if lock(&session.visit).is_some() {
            return Err(verify_required(t!("backend.siteSessions.verifyCurrentPageFirst"), url));
        }
        let agent = session.jar.user_agent().unwrap_or_else(net::user_agent);
        let mut client = lock(&session.client);
        if let Some((built_for, client)) = client.as_ref()
            && *built_for == agent
        {
            return Ok(client.clone());
        }
        let built = Client::builder()
            .user_agent(&agent)
            .cookie_provider(session.jar.clone())
            .connect_timeout(Duration::from_secs(30))
            .timeout(None)
            .build()?;
        *client = Some((agent, built.clone()));
        Ok(built)
    }

    fn remember_links(&self, source: Source, game_id: &str, urls: impl IntoIterator<Item = String>) {
        let mut links = lock(&self.links);
        let remembered = links.entry((source, game_id.to_owned())).or_default();
        urls.into_iter().filter(|url| safe_web_url(url).is_some()).for_each(|url| remembered.add(url));
    }

    fn is_remembered(&self, source: Source, game_id: &str, url: &str) -> bool {
        lock(&self.links).get(&(source, game_id.to_owned())).is_some_and(|links| links.known.contains(url))
    }

    fn visit(&self, request: &VisitRequest, cancel: &task::CancelToken) -> Result<VisitOutcome> {
        let source = request.source;
        let session = self.session(source)?;
        let site = self.site(source, &request.game_id)?;
        let private = request.target.starts_with("post-link:");
        let link = if private { post_links::resolve_external(&request.target, source, &request.game_id) } else { None };
        let (target, post_page) = match link {
            Some(link) => (link.url, link.source_url),
            None if request.target.is_empty() => (site.url.clone(), String::new()),
            None => (request.target.clone(), String::new()),
        };
        let known = site_url(&target, source) || self.is_remembered(source, &request.game_id, &target);
        ensure!(known, t!("backend.siteSessions.unknownContentLink"));

        let stop = task::CancelToken::new();
        cancel.on_cancel({
            let stop = stop.clone();
            move || stop.cancel()
        });
        // Only one window per site: a new visit closes the one before.
        static VISITS: AtomicU64 = AtomicU64::new(0);
        let number = VISITS.fetch_add(1, Ordering::Relaxed);
        let previous = lock(&session.visit).replace((number, stop.clone()));
        if let Some((_, previous)) = previous {
            previous.cancel();
        }
        let visit = Arc::new(UserVisit {
            source,
            game_id: request.game_id.clone(),
            section: site.url,
            target: target.clone(),
            post_page,
            reason: request.reason,
            held_up: AtomicBool::new(false),
        });
        let open = OpenRequest {
            source,
            title: format!("{} · {}", site.label, t!("downloads.site.verifyOrLogin")),
            url: target.clone(),
            profile: session.folder.join("browser"),
        };
        let end = self.browser.open(&open, visit, &stop);
        {
            let mut current = lock(&session.visit);
            if current.as_ref().is_some_and(|(current, _)| *current == number) {
                *current = None;
            }
        }
        let end = end?;
        if let Some(browsed) = &end.session {
            session.jar.replace(browsed);
        }
        lock(&session.ended).push(stop);
        SITE_CHANGED.emit(SiteChanged { source, error: None });
        Ok(if end.finished { VisitOutcome::Finished } else { VisitOutcome::Canceled })
    }
}

/// The user is on the site.
struct UserVisit {
    source: Source,
    game_id: String,
    section: String,
    target: String,
    /// The post a private link was in.
    post_page: String,
    reason: VisitReason,
    /// The site showed a verification.
    held_up: AtomicBool,
}

impl Visit for UserVisit {
    fn page(&self, page: &PageState) -> Step {
        let wants_user = page.challenge || matches!(page.status, 401 | 403);
        if wants_user {
            self.held_up.store(true, Ordering::SeqCst);
        }
        // Without a verification in between the page was not what was missing: the user may have
        // to sign in, so the window stays.
        let passed = self.reason == VisitReason::Verify && !wants_user && self.held_up.load(Ordering::SeqCst);
        if can_finish(page) && (page.confirmed || passed) {
            return Step::Finish;
        }
        match page.confirmed {
            true if !page.ready => Step::Explain(t!("backend.siteSessions.verificationNavigating")),
            true => Step::Explain(t!("backend.siteSessions.verificationIncomplete")),
            false => Step::Continue,
        }
    }

    fn download(&self, page_url: &str, download: Arc<dyn BrowserDownload>) -> bool {
        if !pattern!(r"(?i)\.(zip|rar|7z|ini|pak|mp4|bem)$").is_match(&download.file_name()) {
            return false;
        }
        // The section is a list, not a post. Another site's page belongs to the post whose link
        // opened it, as long as the user has not gone on from there.
        let post = if page_url == self.target && !self.post_page.is_empty() {
            Some(self.post_page.clone())
        } else if page_url != self.section {
            public_page(page_url, Some(self.source.id()))
        } else {
            None
        };
        let post = post.unwrap_or_else(|| self.source.home().to_owned());
        center::adopt_browser_download(self.source, &self.game_id, &post, download).unwrap_or_else(|error| {
            log::warn!("a download of {} was not taken over: {error:#}", self.source.id());
            let error = Some(t!("backend.siteSessions.createDownloadFailed"));
            SITE_CHANGED.emit(SiteChanged { source: self.source, error });
            false
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market::sites::browser::{BrowserCookie, BrowserSession, VisitEnd};

    /// Shows the pages it is given, one after another, and then closes the window.
    struct Script(Vec<PageState>);

    impl SiteBrowser for Script {
        fn open(&self, _: &OpenRequest, visit: Arc<dyn Visit>, cancel: &task::CancelToken) -> Result<VisitEnd> {
            let cookie = BrowserCookie { name: "a".into(), value: "b".into(), domain: ".gamebanana.com".into(), ..Default::default() };
            let session = Some(BrowserSession { user_agent: "Browser/1".into(), cookies: vec![cookie] });
            if self.0.is_empty() {
                // The user leaves the window open.
                while cancel.sleep(Duration::from_secs(1)) {}
                return Ok(VisitEnd::default());
            }
            let finished = self.0.iter().any(|page| visit.page(page) == Step::Finish);
            Ok(VisitEnd { finished, session })
        }
    }

    fn sessions(folder: &Path, pages: Vec<PageState>) -> Sessions {
        Sessions::open(folder.to_owned(), Box::leak(Box::new(Script(pages))))
    }

    fn shown(status: u16, confirmed: bool) -> PageState {
        PageState { url: SECTION.into(), status, ready: true, confirmed, ..Default::default() }
    }

    fn request(target: &str, reason: VisitReason) -> VisitRequest {
        VisitRequest { source: Source::Gamebanana, game_id: "endfield".into(), target: target.into(), reason }
    }

    const SECTION: &str = "https://gamebanana.com/mods/games/21842";

    #[test]
    fn sections_are_checked_kept_and_restored() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("mod-site-sections.json");
        fs::write(&file, r#"{"gamebanana":{"zzz":"https://gamebanana.com/mods/games/7"},"later":{"x":1}}"#).unwrap();
        let sessions = sessions(folder.path(), Vec::new());
        assert_eq!(sessions.describe(Source::Gamebanana, "zzz").unwrap().site.url, "https://gamebanana.com/mods/games/7");
        for url in ["http://gamebanana.com/mods/games/8", "https://evil.test/", "javascript:1"] {
            assert!(sessions.configure(Source::Gamebanana, "zzz", url).is_err());
        }
        assert!(sessions.configure(Source::Gamebanana, "__proto__", "https://gamebanana.com/mods/games/8").is_err());
        assert!(sessions.configure(Source::Kemono, "zzz", "").is_err());
        assert!(sessions.configure(Source::Gamebanana, "zzz", " ").unwrap().site.url.ends_with("/19567"));
        assert_eq!(fs::read_to_string(&file).unwrap(), r#"{"gamebanana":{},"later":{"x":1}}"#);
        fs::write(&file, "broken").unwrap();
        let sessions = Sessions::open(folder.path().to_owned(), sessions.browser);
        assert!(sessions.describe(Source::Gamebanana, "zzz").unwrap().warning.is_some());
        assert!(sessions.configure(Source::Gamebanana, "zzz", "https://gamebanana.com/mods/games/8").is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "broken");
    }

    #[test]
    fn a_visit_ends_by_itself_only_after_a_verification_was_passed() {
        let folder = tempfile::tempdir().unwrap();
        let cancel = task::CancelToken::new();
        let visit = |pages: &[PageState], reason| {
            let sessions = sessions(folder.path(), pages.to_vec());
            (sessions.visit(&request("", reason), &cancel).unwrap(), sessions)
        };
        let gate = PageState { challenge: true, ..shown(200, false) };
        let (open, done) = (shown(200, false), shown(200, true));
        let passed = [gate.clone(), open.clone()];
        assert_eq!(visit(&passed, VisitReason::Verify).0, VisitOutcome::Finished);
        assert_eq!(visit(&passed, VisitReason::Browse).0, VisitOutcome::Canceled);
        assert_eq!(visit(std::slice::from_ref(&open), VisitReason::Verify).0, VisitOutcome::Canceled);
        assert_eq!(visit(&[shown(403, true)], VisitReason::Browse).0, VisitOutcome::Canceled);

        let (outcome, sessions) = visit(&[gate, done], VisitReason::Browse);
        assert_eq!(outcome, VisitOutcome::Finished);
        assert!(sessions.describe(Source::Gamebanana, "endfield").unwrap().has_session);
        assert!(!sessions.clear(Source::Gamebanana, "endfield").unwrap().has_session);
        assert!(!folder.path().join("site-profiles/gamebanana").exists());
    }

    #[test]
    fn only_known_links_open_and_requests_wait_for_the_user() {
        let folder = tempfile::tempdir().unwrap();
        let sessions = sessions(folder.path(), Vec::new());
        let share = "https://pan.quark.cn/s/fixture";
        let cancel = task::CancelToken::new();
        assert!(sessions.visit(&request(share, VisitReason::Browse), &cancel).is_err());
        assert!(sessions.visit(&request("post-link:unknown", VisitReason::Browse), &cancel).is_err());
        sessions.remember_links(Source::Gamebanana, "endfield", [share.to_owned(), "http://plain.test/".to_owned()]);
        assert!(sessions.is_remembered(Source::Gamebanana, "endfield", share));
        assert!(!sessions.is_remembered(Source::Gamebanana, "zzz", share));
        assert!(!sessions.is_remembered(Source::Gamebanana, "endfield", "http://plain.test/"));
        std::thread::scope(|scope| {
            let visit = scope.spawn(|| sessions.visit(&request(share, VisitReason::Browse), &cancel).unwrap());
            let session = sessions.session(Source::Gamebanana).unwrap();
            while lock(&session.visit).is_none() {
                std::thread::yield_now();
            }
            let error = sessions.client(Source::Gamebanana, SECTION).unwrap_err();
            assert_eq!(super::super::verification::verify_url(&error), Some(SECTION));
            // A second window takes the place of the first.
            let second = task::CancelToken::new();
            let (sessions, stop) = (&sessions, second.clone());
            let next = scope.spawn(move || sessions.visit(&request("", VisitReason::Browse), &second).unwrap());
            assert_eq!(visit.join().unwrap(), VisitOutcome::Canceled);
            assert!(sessions.client(Source::Gamebanana, SECTION).is_err());
            stop.cancel();
            assert_eq!(next.join().unwrap(), VisitOutcome::Canceled);
        });
        assert!(sessions.client(Source::Gamebanana, SECTION).is_ok());
    }
}
