//! New versions of the manager: when to look, what was found, and installing it on exit.
//!
//! `software-updates.json` in the profile keeps the choices and the last answer.

use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, Weak},
    time::{Duration, Instant},
};

use chrono::{DateTime, Datelike, Local, Utc};
use reqwest::{Url, header::HeaderMap};

use super::software_update::{
    download::{self, GithubRelease, Latest, Lookup, REPOSITORY, Transport, latest_release, portable_assets},
    service::{Environment, Installer, Offer},
    worker,
};
use crate::{json_store, net, prelude::*, task::CancelToken};

pub use super::software_update::{
    InstallAction, InstallPhase, InstallProblem, InstallResult, InstallStatus, InstallerState, LocalSummary, UpdateSummary,
};

/// Sent with the new state whenever it changes, also while downloading.
pub static SOFTWARE_UPDATE_CHANGED: Topic<UpdateState> = Topic::new();

/// The version of this program.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How often the automatic check looks whether a new day has begun.
const TICK: Duration = Duration::from_secs(60);
const LOOK: Duration = Duration::from_secs(15);

/// A release on GitHub.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub version: String,
    /// It has the archive the manager can install by itself.
    #[serde(default)]
    pub portable: bool,
    pub url: String,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateState {
    /// Nothing when this copy cannot update itself, as from the build folder.
    pub installer: Option<InstallerState>,
    /// Look for updates automatically, every `interval_days` calendar days.
    pub enabled: bool,
    pub interval_days: u32,
    pub current_version: String,
    pub checking: bool,
    /// Milliseconds since 1970, 0 for never.
    pub last_attempt_at: i64,
    pub last_checked_at: i64,
    pub release: Option<Release>,
    /// GitHub has no release at all.
    pub no_release: bool,
    pub update_available: bool,
    /// The version whose notice the user closed.
    pub dismissed_version: String,
    /// Why the last check failed.
    pub error: Option<String>,
    pub retry_after: i64,
}

impl UpdateState {
    /// The version to announce, unless its notice was closed.
    pub fn announced(&self) -> Option<&Release> {
        self.release.as_ref().filter(|release| self.update_available && release.version != self.dismissed_version)
    }
}

/// `software-updates.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Saved {
    enabled: bool,
    interval_days: u32,
    /// The local calendar day of the last look, counted from 1970.
    last_attempt_day: Option<i64>,
    last_attempt_at: i64,
    last_checked_at: i64,
    release: Option<Release>,
    no_release: bool,
    etag: String,
    error: String,
    dismissed_version: String,
    /// When the API may be asked again.
    retry_after: i64,
    /// When the public page was last asked instead of the API.
    web_attempt_at: i64,
    #[serde(flatten)]
    other: Map<String, Value>,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_days: 1,
            last_attempt_day: None,
            last_attempt_at: 0,
            last_checked_at: 0,
            release: None,
            no_release: false,
            etag: String::new(),
            error: String::new(),
            dismissed_version: String::new(),
            retry_after: 0,
            web_attempt_at: 0,
            other: Map::new(),
        }
    }
}

fn is_interval(days: u32) -> bool {
    (1..=365).contains(&days)
}

impl Saved {
    /// A release that did not come from our repository makes the file as a whole untrusted.
    fn load(file: &Path) -> Result<Self> {
        let data: Value = json_store::read(file)?;
        ensure!(data["enabled"].is_boolean() && data["intervalDays"].is_u64(), "invalid update preferences");
        let mut saved = Self::deserialize(&data)?;
        ensure!(is_interval(saved.interval_days), "invalid update preferences");
        if let Some(cached) = saved.release.take() {
            // A cached tag from before the repository move isn't a download authority.
            // Keep preferences but get a fresh release and ETag from the new repository.
            let old = ["QAQ-Revival/QAQ-Revival", "QAQ-Revival/Mira"];
            if parts(&cached.version).is_some() && old.iter().any(|repo| {
                let version = cached.version.trim_start_matches('v');
                cached.url == format!("https://github.com/{repo}/releases/tag/v{version}")
            }) {
                return Ok(Self {
                    enabled: saved.enabled,
                    interval_days: saved.interval_days,
                    dismissed_version: saved.dismissed_version,
                    other: saved.other,
                    ..Self::default()
                });
            }
            let portable = cached.portable;
            let release = GithubRelease {
                tag_name: cached.version,
                html_url: cached.url,
                published_at: cached.published_at,
                body: Some(cached.notes),
                ..Default::default()
            };
            saved.release = Some(Release { portable, ..normalize(&release)? });
            if data["release"]["portable"].is_null() {
                // Saved before the assets were looked at: ask for them again.
                saved.etag.clear();
            }
        }
        Ok(saved)
    }
}

fn parts(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.strip_prefix('v').unwrap_or(version).split('.').map(|part| {
        let canonical = !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) && (part == "0" || !part.starts_with('0'));
        canonical.then(|| part.parse().ok()).flatten()
    });
    let version = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(version)
}

/// Whether `candidate` is a later release than `installed`. Prereleases never are.
pub fn newer_version(candidate: &str, installed: &str) -> bool {
    matches!((parts(candidate), parts(installed)), (Some(candidate), Some(installed)) if candidate > installed)
}

fn normalize(release: &GithubRelease) -> Result<Release> {
    let usable = !release.draft && !release.prerelease && parts(&release.tag_name).is_some();
    ensure!(usable, t!("backend.softwareUpdates.invalidRelease"));
    let version = release.tag_name.trim_start_matches('v').to_owned();
    let url = Url::parse(&release.html_url).map(String::from).unwrap_or_default();
    let ours = ["v", ""].iter().any(|prefix| url == format!("{REPOSITORY}tag/{prefix}{version}"));
    ensure!(ours, t!("backend.softwareUpdates.invalidReleaseUrl"));
    let notes = release.body.as_deref().unwrap_or_default().chars().take(16000).collect();
    Ok(Release { version, portable: portable_assets(release).is_some(), url, published_at: release.published_at.clone(), notes })
}

fn calendar_day(time: i64) -> i64 {
    let time = DateTime::<Utc>::from_timestamp_millis(time).unwrap_or_default();
    i64::from(time.with_timezone(&Local).num_days_from_ce()) - 719_163
}

#[derive(Default)]
struct Inner {
    saved: Saved,
    /// Set when the file cannot be read. Nothing is written over it then.
    unreadable: bool,
    checking: bool,
}

struct Service {
    file: PathBuf,
    version: String,
    now: Box<dyn Fn() -> i64 + Send + Sync>,
    send: Arc<Transport>,
    changed: Box<dyn Fn(UpdateState) + Send + Sync>,
    installer: Option<Installer>,
    inner: Mutex<Inner>,
    settled: Condvar,
}

impl Service {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn load(&self) {
        if self.file.exists() || json_store::read_text(&self.file).is_ok() {
            match Saved::load(&self.file) {
                Ok(saved) => self.lock().saved = saved,
                Err(error) => {
                    warn!("software-updates.json: {error:#}");
                    self.lock().unreadable = true;
                }
            }
        }
    }

    /// Changes what is saved, or nothing when it cannot be written.
    fn update(&self, change: impl FnOnce(&mut Saved)) -> Result<()> {
        let mut inner = self.lock();
        ensure!(!inner.unreadable, t!("backend.softwareUpdates.settingsReadFailed"));
        let mut next = inner.saved.clone();
        change(&mut next);
        json_store::write(&self.file, &next)?;
        inner.saved = next;
        Ok(())
    }

    fn state(&self) -> UpdateState {
        let installer = self.installer.as_ref().map(Installer::state);
        let inner = self.lock();
        let saved = &inner.saved;
        let error = if inner.unreadable { t!("backend.softwareUpdates.settingsReadFailed") } else { saved.error.clone() };
        UpdateState {
            installer,
            enabled: saved.enabled,
            interval_days: saved.interval_days,
            current_version: self.version.clone(),
            checking: inner.checking,
            last_attempt_at: saved.last_attempt_at,
            last_checked_at: saved.last_checked_at,
            update_available: saved.release.as_ref().is_some_and(|release| newer_version(&release.version, &self.version)),
            release: saved.release.clone(),
            no_release: saved.no_release,
            dismissed_version: saved.dismissed_version.clone(),
            error: Some(error).filter(|error| !error.is_empty()),
            retry_after: saved.retry_after,
        }
    }

    fn publish(&self) -> UpdateState {
        let state = self.state();
        (self.changed)(state.clone());
        state
    }

    fn configure(&self, enabled: bool, interval_days: u32) -> Result<UpdateState> {
        ensure!(is_interval(interval_days), t!("backend.softwareUpdates.invalidCheckInterval"));
        self.update(|saved| (saved.enabled, saved.interval_days) = (enabled, interval_days))?;
        Ok(self.publish())
    }

    fn dismiss(&self, version: &str) -> Result<UpdateState> {
        let current = self.lock().saved.release.as_ref().is_some_and(|release| release.version == version);
        ensure!(current, t!("backend.softwareUpdates.releaseChanged"));
        self.update(|saved| saved.dismissed_version = version.to_owned())?;
        Ok(self.publish())
    }

    fn lookup(&self, etag: &str, cancel: &CancelToken) -> Result<Latest> {
        let skip_api = self.lock().saved.retry_after > (self.now)();
        let limited = |headers: &HeaderMap| {
            let number = |name: &str| headers.get(name).and_then(|value| value.to_str().ok()?.trim().parse::<i64>().ok());
            let wait = number("retry-after").filter(|seconds| *seconds > 0).unwrap_or(60);
            let reset = number("x-ratelimit-reset").unwrap_or(0).saturating_mul(1000);
            let retry_after = (self.now)().saturating_add(wait.saturating_mul(1000)).max(reset);
            if let Err(error) = self.update(|saved| saved.retry_after = retry_after) {
                warn!("software-updates.json: {error:#}");
            }
        };
        latest_release(&*self.send, &Lookup { etag, skip_api, limited: &limited, time: LOOK }, cancel)
    }

    fn look(&self) -> Result<()> {
        let started = Instant::now();
        let etag = self.lock().saved.etag.clone();
        let found = self.lookup(&etag, &CancelToken::new()).and_then(|latest| self.record(latest));
        if let Err(error) = found {
            let message = if started.elapsed() >= LOOK {
                t!("backend.softwareUpdates.checkTimedOut")
            } else if net::errors::is_network_failure(&error) {
                t!("backend.softwareUpdates.connectionFailed")
            } else {
                error.to_string()
            };
            let now = (self.now)();
            self.update(|saved| {
                saved.web_attempt_at = if saved.retry_after != 0 { now } else { 0 };
                saved.error = message;
            })?;
        }
        Ok(())
    }

    fn record(&self, latest: Latest) -> Result<()> {
        let now = (self.now)();
        match (latest.status, latest.release) {
            (304, _) => {
                let known = {
                    let inner = self.lock();
                    inner.saved.release.is_some() || inner.saved.no_release
                };
                if !known {
                    self.update(|saved| saved.etag.clear())?;
                    bail!(t!("backend.softwareUpdates.invalidUpdateCache"));
                }
                self.update(|saved| (saved.last_checked_at, saved.retry_after) = (now, 0))
            }
            (404, _) => self.update(|saved| {
                (saved.release, saved.no_release, saved.last_checked_at, saved.retry_after) = (None, true, now, 0);
                saved.etag.clear();
            }),
            (200, Some(release)) => {
                let mut release = normalize(&release)?;
                self.update(|saved| {
                    if let Some(before) = saved.release.take().filter(|before| latest.web && before.version == release.version) {
                        (release.notes, release.published_at) = (before.notes, before.published_at);
                    }
                    (saved.release, saved.no_release, saved.last_checked_at, saved.etag) = (Some(release), false, now, latest.etag);
                    (saved.web_attempt_at, saved.retry_after) = if latest.web { (now, saved.retry_after) } else { (0, 0) };
                })
            }
            (403 | 429, _) => bail!(t!("backend.softwareUpdates.rateLimited")),
            (status, _) => bail!(t!("backend.softwareUpdates.checkFailed", status = status)),
        }
    }

    fn check(&self, manual: bool) -> Result<UpdateState> {
        let now = (self.now)();
        {
            let mut inner = self.lock();
            if inner.checking {
                while inner.checking {
                    inner = self.settled.wait(inner).unwrap_or_else(PoisonError::into_inner);
                }
                drop(inner);
                return Ok(self.state());
            }
            ensure!(!inner.unreadable, t!("backend.softwareUpdates.settingsReadFailed"));
            let saved = &inner.saved;
            let today = calendar_day(now);
            let due = saved.enabled
                && saved.last_attempt_day.is_none_or(|day| today < day || today - day >= i64::from(saved.interval_days));
            // Older versions could only save that the API had refused. Their first check after an
            // update goes through the public page even on the same day.
            let recover = saved.enabled && saved.retry_after != 0 && !saved.error.is_empty() && saved.web_attempt_at == 0;
            let just_asked = saved.retry_after > now && saved.web_attempt_at != 0 && now - saved.web_attempt_at < 60_000;
            if !manual && !due && !recover || just_asked {
                drop(inner);
                return Ok(self.state());
            }
            // The day is used up before the request, so a failed one is not repeated all day.
            let mut next = saved.clone();
            (next.last_attempt_day, next.last_attempt_at) = (Some(today), now);
            next.error.clear();
            json_store::write(&self.file, &next)?;
            inner.saved = next;
            inner.checking = true;
        }
        self.publish();
        let looked = self.look();
        self.lock().checking = false;
        self.settled.notify_all();
        let state = self.publish();
        looked.map(|()| state)
    }

    fn action(&self, action: &InstallAction) -> Result<UpdateState> {
        let Some(installer) = &self.installer else { bail!(t!("backend.softwareUpdates.releaseUnavailable")) };
        let state = self.state();
        let version = state.release.as_ref().filter(|_| state.update_available).map(|release| release.version.as_str());
        installer.action(action, &Offer { version, lookup: &|cancel| self.lookup("", cancel) })?;
        Ok(self.state())
    }
}

fn service() -> &'static Service {
    static SERVICE: OnceLock<Arc<Service>> = OnceLock::new();
    SERVICE.get_or_init(|| {
        let service = Arc::new_cyclic(|own: &Weak<Service>| {
            // From the build folder there is nothing to replace.
            let installer = paths::repository().is_none().then(|| {
                let own = own.clone();
                let environment = Environment {
                    send: Box::new(download::send),
                    extract: Box::new(download::unpack),
                    launch: Box::new(worker::launch),
                    changed: Box::new(move || {
                        if let Some(service) = own.upgrade() {
                            service.publish();
                        }
                    }),
                    arguments: std::env::args().skip(1).collect(),
                };
                Installer::new(paths::install_dir().to_path_buf(), VERSION.into(), environment)
            });
            Service {
                file: paths::profile_dir().join("software-updates.json"),
                version: VERSION.into(),
                now: Box::new(|| Utc::now().timestamp_millis()),
                send: Arc::new(download::send),
                changed: Box::new(|state| SOFTWARE_UPDATE_CHANGED.emit(state)),
                installer,
                inner: Mutex::default(),
                settled: Condvar::new(),
            }
        });
        service.load();
        service
    })
}

/// The state as pages show it. The first call after an update also confirms that the new version
/// started, so only the main window may ask.
pub fn state() -> UpdateState {
    let service = service();
    if let Some(installer) = &service.installer {
        installer.acknowledge();
    }
    service.state()
}

pub fn configure(enabled: bool, interval_days: u32) -> Result<UpdateState> {
    service().configure(enabled, interval_days)
}

/// Looks for a release now. A failed look is in the state, not an error.
pub fn check() -> Result<UpdateState> {
    service().check(true)
}

/// Downloads, previews, schedules, cancels or restores. Returns when that step is done; `Cancel`
/// may be called meanwhile. What went wrong is in the installer state.
pub fn action(action: InstallAction) -> Result<UpdateState> {
    service().action(&action)
}

pub fn dismiss(version: &str) -> Result<UpdateState> {
    service().dismiss(version)
}

/// The page of the release found.
pub fn release_url() -> Result<String> {
    let release = service().state().release;
    release.map(|release| release.url).with_context(|| t!("backend.softwareUpdates.releaseUnavailable"))
}

/// Starts the automatic checks. Call it once at the start of the program.
pub fn start() {
    let tick = || {
        if let Err(error) = service().check(false) {
            debug!("software update check: {error:#}");
        }
    };
    task::detach("software-update", tick);
    // A computer that wakes up on a new day is noticed by the next tick.
    task::Timer::every("software-updates", TICK, tick).forget();
}

/// Starts the scheduled installation. Call it last, when the program exits.
pub fn on_quit() {
    if let Some(installer) = &service().installer {
        installer.on_quit();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

    use chrono::TimeZone;

    use super::*;
    use crate::{
        net::{Method, Response},
        runtime::software_update::{download::Request, tests::respond},
    };

    type Responder = dyn Fn(&Request) -> Result<Response> + Send + Sync;

    struct Fixture {
        folder: tempfile::TempDir,
        clock: Arc<AtomicI64>,
        api: Arc<AtomicUsize>,
        requests: Arc<AtomicUsize>,
        responder: Arc<Mutex<Arc<Responder>>>,
    }

    fn at(day: u32, hour: u32, minute: u32) -> i64 {
        Local.with_ymd_and_hms(2026, 10, day, hour, minute, 0).unwrap().timestamp_millis()
    }

    fn release(version: &str) -> String {
        json!({ "tag_name": format!("v{version}"), "html_url": format!("{REPOSITORY}tag/v{version}"), "published_at": "2026-10-06T00:00:00Z", "body": "修复说明" })
            .to_string()
    }

    impl Fixture {
        fn new() -> Self {
            let fixture = Self {
                folder: tempfile::tempdir().unwrap(),
                clock: Arc::new(AtomicI64::new(at(6, 23, 59))),
                api: Arc::default(),
                requests: Arc::default(),
                responder: Arc::new(Mutex::new(Arc::new(|_: &Request| Ok(respond(404, &[], ""))))),
            };
            fixture.respond(|_| Ok(respond(200, &[("etag", "\"one\"")], release("1.0.2"))));
            fixture
        }

        fn respond(&self, responder: impl Fn(&Request) -> Result<Response> + Send + Sync + 'static) {
            *self.responder.lock().unwrap() = Arc::new(responder);
        }

        fn file(&self) -> PathBuf {
            self.folder.path().join("software-updates.json")
        }

        fn service(&self) -> Service {
            let (clock, api, requests, responder) =
                (self.clock.clone(), self.api.clone(), self.requests.clone(), self.responder.clone());
            let service = Service {
                file: self.file(),
                version: "1.0.1".into(),
                now: Box::new(move || clock.load(Ordering::SeqCst)),
                send: Arc::new(move |request: &Request, _: &CancelToken| {
                    requests.fetch_add(1, Ordering::SeqCst);
                    if request.url.starts_with("https://api.github.com/") {
                        api.fetch_add(1, Ordering::SeqCst);
                    }
                    let responder = responder.lock().unwrap().clone();
                    responder(request)
                }),
                changed: Box::new(|_| {}),
                installer: None,
                inner: Mutex::default(),
                settled: Condvar::new(),
            };
            service.load();
            service
        }

        fn asked(&self) -> usize {
            self.api.load(Ordering::SeqCst)
        }
    }

    #[test]
    fn a_calendar_day_has_one_look_also_across_a_restart() {
        let fixture = Fixture::new();
        let service = fixture.service();
        let state = service.check(false).unwrap();
        assert!(state.update_available && state.error.is_none());
        assert_eq!(state.announced().unwrap().notes, "修复说明");
        service.check(false).unwrap();
        fixture.service().check(false).unwrap();
        assert_eq!(fixture.asked(), 1);
        fixture.clock.store(at(7, 0, 1), Ordering::SeqCst);
        fixture.service().check(false).unwrap();
        assert_eq!(fixture.asked(), 2);

        service.configure(false, 7).unwrap();
        fixture.clock.store(at(20, 0, 1), Ordering::SeqCst);
        service.check(false).unwrap();
        assert_eq!(fixture.asked(), 2);
        service.check(true).unwrap();
        service.configure(true, 7).unwrap();
        fixture.clock.store(at(26, 23, 0), Ordering::SeqCst);
        service.check(false).unwrap();
        assert_eq!(fixture.asked(), 3);
        fixture.clock.store(at(27, 0, 1), Ordering::SeqCst);
        service.check(false).unwrap();
        assert_eq!(fixture.asked(), 4);
        assert!(service.configure(true, 0).is_err() && service.configure(true, 366).is_err());
        assert_eq!(fixture.service().state().interval_days, 7);
    }

    #[test]
    fn an_unchanged_answer_keeps_the_release_and_a_closed_notice_stays_closed() {
        let fixture = Fixture::new();
        let service = fixture.service();
        service.check(false).unwrap();
        service.dismiss("1.0.2").unwrap();
        assert!(service.dismiss("1.0.3").is_err());
        fixture.respond(|request| {
            assert!(request.headers.contains(&("If-None-Match", "\"one\"".into())));
            Ok(respond(304, &[], ""))
        });
        let state = service.check(true).unwrap();
        assert_eq!(state.release.as_ref().unwrap().version, "1.0.2");
        assert!(state.update_available && state.announced().is_none());
        assert!(fixture.service().state().announced().is_none());
    }

    #[test]
    fn no_release_a_refusal_and_a_foreign_address_end_differently() {
        let fixture = Fixture::new();
        let service = fixture.service();
        fixture.respond(|_| Ok(respond(404, &[], "{}")));
        assert!(service.check(false).unwrap().no_release);
        fixture.respond(|_| Ok(respond(429, &[("retry-after", "60")], "{}")));
        assert_eq!(service.check(true).unwrap().error, Some(t!("backend.softwareUpdates.rateLimited")));
        let before = fixture.requests.load(Ordering::SeqCst);
        service.check(true).unwrap();
        assert_eq!(fixture.requests.load(Ordering::SeqCst), before, "not asked again within a minute");
        fixture.clock.store(at(7, 1, 0), Ordering::SeqCst);
        fixture.respond(|_| Ok(respond(200, &[], release("1.0.2").replace("github.com", "evil.test"))));
        let state = service.check(true).unwrap();
        assert_eq!((state.error, state.release), (Some(t!("backend.softwareUpdates.invalidReleaseUrl")), None));
    }

    #[test]
    fn while_the_api_refuses_the_public_page_answers() {
        let fixture = Fixture::new();
        fixture.respond(|request| {
            if request.method == Method::GET {
                return Ok(respond(403, &[("retry-after", "3600")], ""));
            }
            let file = request.url.rsplit('/').next().unwrap_or_default();
            Ok(match &request.url {
                url if *url == format!("{REPOSITORY}latest") => respond(302, &[("location", &format!("{REPOSITORY}tag/v1.1.0"))], ""),
                url if url.starts_with(REPOSITORY) && file.starts_with("Mira-") => respond(404, &[], ""),
                url if url.starts_with(REPOSITORY) => {
                    respond(302, &[("location", &format!("https://release-assets.githubusercontent.com/x/{file}"))], "")
                }
                _ => respond(200, &[("content-length", if file.ends_with(".sha256") { "102" } else { "123456" })], ""),
            })
        });
        let state = fixture.service().check(false).unwrap();
        assert_eq!(state.error, None);
        assert!(state.update_available && state.release.unwrap().portable);
        fixture.clock.fetch_add(75_000, Ordering::SeqCst);
        assert_eq!(fixture.service().check(true).unwrap().release.unwrap().version, "1.1.0");
        assert_eq!(fixture.asked(), 1, "the API said when to come back");
        assert!(!std::fs::read_to_string(fixture.file()).unwrap().contains("githubusercontent"));

        fixture.clock.fetch_add(75_000, Ordering::SeqCst);
        fixture.respond(|_| Ok(respond(302, &[("location", "https://example.invalid/releases/tag/v9.0.0")], "")));
        let state = fixture.service().check(true).unwrap();
        assert!(state.error.is_some());
        assert_eq!(state.release.unwrap().version, "1.1.0");
    }

    #[test]
    fn the_repository_move_does_not_disable_updates_or_change_preferences() {
        let fixture = Fixture::new();
        let cached = json!({ "enabled": false, "intervalDays": 7, "etag": "stale",
            "release": { "version": "1.0.0", "portable": true, "url": "https://github.com/QAQ-Revival/QAQ-Revival/releases/tag/v1.0.0" } });
        std::fs::write(fixture.file(), cached.to_string()).unwrap();
        let service = fixture.service();
        let state = service.state();
        assert!(!state.enabled && state.interval_days == 7 && state.error.is_none() && state.release.is_none());
        assert!(service.check(true).unwrap().update_available);
    }

    #[test]
    fn a_damaged_or_foreign_file_is_kept_and_nothing_is_asked() {
        let fixture = Fixture::new();
        let foreign = json!({ "enabled": true, "intervalDays": 1, "release": { "version": "1.1.0", "portable": true,
            "url": "https://github.com/another/repository/releases/tag/v1.1.0" } });
        for text in ["broken".to_owned(), foreign.to_string()] {
            std::fs::write(fixture.file(), &text).unwrap();
            let service = fixture.service();
            assert_eq!(service.state().error, Some(t!("backend.softwareUpdates.settingsReadFailed")));
            assert!(service.check(true).is_err() && service.state().release.is_none());
            assert_eq!(std::fs::read_to_string(fixture.file()).unwrap(), text);
        }
        assert_eq!(fixture.asked(), 0);
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(newer_version("1.10.0", "1.9.9") && newer_version("v2.0.0", "1.0.1"));
        assert!(!newer_version("1.0.0", "1.0.1") && !newer_version("1.0.2-rc1", "1.0.1") && !newer_version("1.0.1", "1.0.1"));
    }
}
