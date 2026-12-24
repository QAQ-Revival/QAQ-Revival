//! The cookies a site's requests are sent with, kept on disk for this Windows user only.

use std::sync::{Mutex, MutexGuard, PoisonError};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use chrono::DateTime;
use cookie_store::{CookieDomain, CookieExpiration, CookieStore, RawCookie};
use reqwest::header::HeaderValue;
use url::Url;
use windows::Win32::{
    Foundation::{HLOCAL, LocalFree},
    Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
};

use super::browser::{BrowserCookie, BrowserSession};
use crate::{json_store, prelude::*};

/// `session.json` of a site.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Saved {
    user_agent: String,
    /// Encrypted by Windows.
    cookies: String,
}

struct State {
    store: CookieStore,
    /// Of the browser the cookies come from. Sites tie some of them to it.
    user_agent: String,
    /// What is on disk.
    saved: Vec<BrowserCookie>,
    /// The user signed out; a request that is still running must not bring the file back.
    closed: bool,
}

/// One site's cookies. Those without an end last as long as the program runs.
pub(super) struct Jar {
    file: PathBuf,
    state: Mutex<State>,
}

impl Jar {
    pub fn open(file: PathBuf) -> Self {
        let saved = if file.exists() {
            read(&file).unwrap_or_else(|error| {
                log::warn!("the session of a site could not be read: {error:#}");
                Default::default()
            })
        } else {
            Default::default()
        };
        let mut store = CookieStore::default();
        for cookie in &saved.cookies {
            insert(&mut store, cookie);
        }
        Self { file, state: Mutex::new(State { store, user_agent: saved.user_agent, saved: saved.cookies, closed: false }) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_empty(&self) -> bool {
        self.state().store.iter_unexpired().next().is_none()
    }

    /// Nothing until the user visited the site.
    pub fn user_agent(&self) -> Option<String> {
        Some(self.state().user_agent.clone()).filter(|agent| !agent.is_empty())
    }

    /// Takes over what a visit left. The browser's cookies replace all others.
    pub fn replace(&self, session: &BrowserSession) {
        let mut state = self.state();
        state.store.clear();
        for cookie in &session.cookies {
            insert(&mut state.store, cookie);
        }
        state.user_agent = session.user_agent.clone();
        // The user agent may have changed alone.
        state.saved.clear();
        self.save(&mut state);
    }

    /// Nothing is saved any more.
    pub fn close(&self) {
        self.state().closed = true;
    }

    fn save(&self, state: &mut State) {
        let cookies = persistent(&state.store);
        if state.closed || cookies == state.saved && self.file.exists() {
            return;
        }
        match write(&self.file, &state.user_agent, &cookies) {
            Ok(()) => state.saved = cookies,
            Err(error) => log::warn!("the session of a site could not be saved: {error:#}"),
        }
    }
}

impl reqwest::cookie::CookieStore for Jar {
    fn set_cookies(&self, headers: &mut dyn Iterator<Item = &HeaderValue>, url: &Url) {
        let cookies = headers
            .filter_map(|header| header.to_str().ok())
            .filter_map(|header| RawCookie::parse(header.to_owned()).ok())
            .map(RawCookie::into_owned);
        let mut state = self.state();
        state.store.store_response_cookies(cookies, url);
        self.save(&mut state);
    }

    fn cookies(&self, url: &Url) -> Option<HeaderValue> {
        let state = self.state();
        let pairs: Vec<String> = state.store.get_request_values(url).map(|(name, value)| format!("{name}={value}")).collect();
        if pairs.is_empty() { None } else { HeaderValue::from_str(&pairs.join("; ")).ok() }
    }
}

/// Adds a cookie the way the site itself would have set it.
fn insert(store: &mut CookieStore, cookie: &BrowserCookie) {
    let host = cookie.domain.trim_start_matches('.');
    let Ok(url) = Url::parse(&format!("https://{host}/")) else { return };
    let mut header = format!("{}={}; Path={}", cookie.name, cookie.value, if cookie.path.is_empty() { "/" } else { &cookie.path });
    if cookie.domain.starts_with('.') {
        header += &format!("; Domain={host}");
    }
    if let Some(time) = cookie.expires.and_then(|seconds| DateTime::from_timestamp(seconds, 0)) {
        header += &format!("; Expires={}", time.format("%a, %d %b %Y %H:%M:%S GMT"));
    }
    if cookie.secure {
        header += "; Secure";
    }
    if cookie.http_only {
        header += "; HttpOnly";
    }
    if let Err(error) = store.parse(&header, &url) {
        log::debug!("cookie {} of {host}: {error}", cookie.name);
    }
}

/// The cookies that outlive the program, in a fixed order.
fn persistent(store: &CookieStore) -> Vec<BrowserCookie> {
    let mut cookies: Vec<BrowserCookie> = store
        .iter_unexpired()
        .filter_map(|cookie| {
            let CookieExpiration::AtUtc(expires) = &cookie.expires else { return None };
            let domain = match &cookie.domain {
                CookieDomain::Suffix(domain) => format!(".{domain}"),
                CookieDomain::HostOnly(host) => host.clone(),
                CookieDomain::NotPresent | CookieDomain::Empty => return None,
            };
            Some(BrowserCookie {
                name: cookie.name().into(),
                value: cookie.value().into(),
                domain,
                path: cookie.path.as_ref().into(),
                expires: Some(expires.unix_timestamp()),
                secure: cookie.secure().unwrap_or_default(),
                http_only: cookie.http_only().unwrap_or_default(),
            })
        })
        .collect();
    cookies.sort_by(|a, b| (&a.domain, &a.path, &a.name).cmp(&(&b.domain, &b.path, &b.name)));
    cookies
}

fn read(file: &Path) -> Result<BrowserSession> {
    let saved: Saved = json_store::read(file)?;
    let text = protect(&BASE64_STANDARD.decode(saved.cookies)?, Direction::Decrypt)?;
    Ok(BrowserSession { user_agent: saved.user_agent, cookies: serde_json::from_slice(&text)? })
}

fn write(file: &Path, user_agent: &str, cookies: &[BrowserCookie]) -> Result<()> {
    let cookies = protect(&serde_json::to_vec(cookies)?, Direction::Encrypt)?;
    json_store::write(file, &Saved { user_agent: user_agent.into(), cookies: BASE64_STANDARD.encode(cookies) })
}

#[derive(Clone, Copy)]
enum Direction {
    Encrypt,
    Decrypt,
}

/// Encrypts for the current Windows user, or takes that back.
fn protect(bytes: &[u8], direction: Direction) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: u32::try_from(bytes.len())?, pbData: bytes.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: Windows only reads the input, and allocates the output, which is copied and freed here.
    unsafe {
        match direction {
            Direction::Encrypt => CryptProtectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)?,
            Direction::Decrypt => CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)?,
        }
        let copy = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::cookie::CookieStore as _;

    fn cookie(name: &str, domain: &str, expires: Option<i64>) -> BrowserCookie {
        BrowserCookie { name: name.into(), value: "v".into(), domain: domain.into(), path: "/".into(), expires, secure: true, http_only: true }
    }

    fn sent(jar: &Jar, url: &str) -> String {
        let header = jar.cookies(&Url::parse(url).unwrap());
        header.map(|value| value.to_str().unwrap().to_owned()).unwrap_or_default()
    }

    #[test]
    fn a_visit_is_kept_encrypted_and_goes_only_to_its_site() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("site/session.json");
        let later = chrono::Utc::now().timestamp() + 3600;
        let jar = Jar::open(file.clone());
        assert!(jar.is_empty());
        jar.replace(&BrowserSession {
            user_agent: "Browser/1".into(),
            cookies: vec![
                cookie("cf_clearance", ".loverslab.com", Some(later)),
                cookie("host", "www.loverslab.com", Some(later)),
                cookie("passing", ".loverslab.com", None),
                cookie("old", ".loverslab.com", Some(5)),
            ],
        });
        assert_eq!(sent(&jar, "https://files.loverslab.com/a").split("; ").count(), 2);
        assert_eq!(sent(&jar, "https://www.loverslab.com/a").split("; ").count(), 3);
        assert_eq!(sent(&jar, "https://loverslab.com.evil.test/"), "");
        assert_eq!(sent(&jar, "http://www.loverslab.com/"), "");
        assert!(!std::fs::read_to_string(&file).unwrap().contains("cf_clearance"));

        let again = Jar::open(file);
        assert_eq!(again.user_agent().as_deref(), Some("Browser/1"));
        assert_eq!(sent(&again, "https://files.loverslab.com/a"), "cf_clearance=v");

        let url = Url::parse("https://www.loverslab.com/").unwrap();
        let header = HeaderValue::from_static("cf_clearance=new; Domain=loverslab.com; Path=/; Max-Age=600; Secure");
        again.set_cookies(&mut [&header].into_iter(), &url);
        assert_eq!(sent(&again, "https://files.loverslab.com/a"), "cf_clearance=new");
    }
}
