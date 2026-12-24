//! The QAQM server, with its replacement when it cannot be reached.

use std::{sync::LazyLock, time::Duration};

use aes_gcm::{Aes256Gcm, KeyInit, aead::Aead};
use anyhow::{Result, anyhow};
use base64::{Engine, prelude::BASE64_STANDARD as BASE64, prelude::BASE64_URL_SAFE_NO_PAD as BASE64_URL};
use chrono::Utc;
use hmac::{Hmac, Mac};
use regex::Regex;
use reqwest::{Method, StatusCode, Url};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub use super::session::{AuthSession, auth_session, auth_session_for, client_id};
use crate::{
    market::access,
    support::{
        config::{self, Fields},
        error::{Context, is_canceled},
        hash, js,
        task::CancelToken,
    },
};

pub const DEFAULT_SERVER_URL: &str = "https://qaqm.top";
/// Without a certificate: bodies are encrypted and requests signed, and it never gets a token.
pub const BARE_FALLBACK_SERVER_URL: &str = "http://129.211.14.231:18080";
/// Known to everyone who has the program: it keeps noise out, not secrets in.
const FALLBACK_SECRET: &str = "qaqm-fallback-129.211.14.231-18080-v1";
const RETIRED_HOST: &str = "direct.qaqm.top";
const DIRECT_HOST: &str = "129.211.14.231";
/// How long one server may take to begin its answer before the next one is asked.
pub const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(8);

/// A request to a server of QAQM. Start from [`Request::get`] or [`Request::post`].
#[derive(Clone, Debug)]
pub struct Request {
    pub method: Method,
    /// Begins with a slash and may have a query.
    pub path: String,
    /// Sent as JSON.
    pub body: Option<Value>,
    /// The account to act as. Servers of another service are left out then.
    pub auth: Option<AuthSession>,
    pub headers: Vec<(String, String)>,
    /// An answer that is not JSON counts as a failure of that server.
    pub expect_json: bool,
    pub secure_only: bool,
    /// For each server, until its answer begins. Zero waits forever.
    pub timeout: Duration,
}

impl Request {
    pub fn new(method: Method, path: impl Into<String>) -> Self {
        Self {
            method,
            path: path.into(),
            body: None,
            auth: None,
            headers: Vec::new(),
            expect_json: true,
            secure_only: false,
            timeout: ATTEMPT_TIMEOUT,
        }
    }
    pub fn get(path: impl Into<String>) -> Self {
        Self::new(Method::GET, path)
    }
    pub fn post(path: impl Into<String>, body: Value) -> Self {
        Self { body: Some(body), ..Self::new(Method::POST, path) }
    }
}

#[derive(Clone, Debug)]
pub struct Answer {
    pub status: u16,
    pub headers: reqwest::header::HeaderMap,
    pub body: Vec<u8>,
    /// The server that answered.
    pub server_url: String,
    pub used_fallback: bool,
}

impl Answer {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
    fn is_json(&self) -> bool {
        let kind = self.headers.get("content-type").and_then(|kind| kind.to_str().ok()).unwrap_or_default().to_lowercase();
        kind.contains("application/json") || kind.contains("+json")
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn json<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.body).with_context(|| self.server_url.clone())
    }
}

/// Asks `server` and then the others until one answers. A status below 500 is an answer.
pub fn send(server: &str, request: &Request, cancel: &CancelToken) -> Result<Answer> {
    let is_auth = request.path.get(..9).is_some_and(|path| path.eq_ignore_ascii_case("/api/auth"))
        && matches!(request.path.as_bytes().get(9), None | Some(b'/'));
    let has_token = request.auth.is_some() || request.headers.iter().any(|header| header.0.eq_ignore_ascii_case("authorization"));
    let is_bound = is_auth || has_token;
    // A token belongs to the server that gave it.
    let owner = request.auth.as_ref().map_or(server, |session| &session.server_url);
    let mut candidates = server_candidates(server, request.secure_only || is_bound);
    candidates.retain(|candidate| !is_bound || access::same_auth_service(owner, candidate));
    let mut failure = None;
    for (index, candidate) in candidates.iter().enumerate() {
        cancel.check()?;
        let is_last_resort = candidate == BARE_FALLBACK_SERVER_URL;
        let answer = match ask(candidate, request, cancel) {
            Ok(answer) => answer,
            Err(error) if is_canceled(&error) => return Err(error),
            Err(error) => {
                log::warn!("[QAQM] {candidate}: {error:#}");
                failure = Some(error);
                continue;
            }
        };
        if !is_last_resort && answer.status >= 500 {
            log::warn!("[QAQM] {candidate} answered {}", answer.status);
            failure = Some(super::errors::status(StatusCode::from_u16(answer.status)?));
            continue;
        }
        if !is_last_resort && request.expect_json && !answer.is_json() {
            log::warn!("[QAQM] {candidate} did not answer with JSON ({})", answer.status);
            failure = Some(anyhow!(crate::t!("backend.net.qaqm.nonJsonResponse", status = answer.status)));
            continue;
        }
        return Ok(Answer { used_fallback: index > 0, ..answer });
    }
    Err(failure.unwrap_or_else(|| anyhow!(crate::t!("backend.market.install.allServersUnavailable"))))
}

fn ask(server: &str, request: &Request, cancel: &CancelToken) -> Result<Answer> {
    let mut fetch = super::fetch(request.method.clone(), format!("{server}{}", request.path)).cancel(cancel);
    if !request.timeout.is_zero() {
        fetch = fetch.timeout(request.timeout);
    }
    if request.expect_json {
        fetch = fetch.header("Accept", "application/json");
    }
    fetch = fetch.headers(request.headers.iter().cloned());
    if let Some(session) = &request.auth {
        fetch = fetch.header("Authorization", format!("Bearer {}", session.token));
    }
    // Developers reach their own server through a tunnel that shows a page to browsers first.
    if ["ngrok-free.dev", "ngrok.io"].iter().any(|tunnel| server.contains(tunnel)) {
        fetch = fetch.header("ngrok-skip-browser-warning", "true");
    }
    let mut body = request.body.as_ref().map(js::stringify);
    if server == BARE_FALLBACK_SERVER_URL {
        let mut payload = String::new();
        if let Some(text) = &mut body {
            let encrypted = encrypt(text.as_bytes())?;
            (*text, payload) = (encrypted.body, encrypted.data);
        }
        fetch = fetch.headers(sign(&request.method, &request.path, &payload)?);
    }
    if let Some(body) = body {
        fetch = fetch.header("Content-Type", "application/json").body(body);
    }
    let response = fetch.send()?;
    Ok(Answer {
        status: response.status().as_u16(),
        headers: response.headers().clone(),
        server_url: server.to_owned(),
        used_fallback: false,
        body: super::client::read_all(response, cancel)?,
    })
}

fn fallback_key() -> [u8; 32] {
    Sha256::digest(FALLBACK_SECRET).into()
}

/// The body for the server without a certificate, and the part of it that is signed.
fn encrypt(body: &[u8]) -> Result<Encrypted> {
    let nonce: [u8; 12] = rand::random();
    let cipher = Aes256Gcm::new(&fallback_key().into());
    // The tag follows the text, as WebCrypto and the server expect it.
    let data = cipher.encrypt(&nonce.into(), body).map_err(|_| anyhow!("AES-GCM"))?;
    let data = BASE64.encode(data);
    let body = json!({ "_qaqmFallback": { "v": 1, "iv": BASE64.encode(nonce), "data": data } });
    Ok(Encrypted { body: body.to_string(), data })
}

struct Encrypted {
    body: String,
    data: String,
}

fn sign(method: &Method, path: &str, data: &str) -> Result<Vec<(String, String)>> {
    let time = Utc::now().timestamp_millis().to_string();
    let nonce = BASE64_URL.encode(rand::random::<[u8; 16]>());
    let signature = signature(&time, &nonce, method, path, data)?;
    let header = |name: &str, value: String| (format!("x-qaqm-fallback-{name}"), value);
    Ok(vec![header("ts", time), header("nonce", nonce), header("signature", signature)])
}

fn signature(time: &str, nonce: &str, method: &Method, path: &str, data: &str) -> Result<String> {
    let path = path.split('?').next().unwrap_or_default();
    let mut mac = Hmac::<Sha256>::new_from_slice(FALLBACK_SECRET.as_bytes())?;
    mac.update(format!("{time}.{nonce}.{method}.{path}.{data}").as_bytes());
    Ok(hash::hex(mac.finalize().into_bytes()))
}

/// The servers to try for a configured address, in order.
pub fn server_candidates(server: &str, secure_only: bool) -> Vec<String> {
    let mut candidates: Vec<String> = Vec::new();
    for address in [server, DEFAULT_SERVER_URL, BARE_FALLBACK_SERVER_URL] {
        let address = address.trim().trim_end_matches('/');
        let is_retired = Url::parse(address).is_ok_and(|url| url.host_str() == Some(RETIRED_HOST));
        let address = if is_retired { DEFAULT_SERVER_URL } else { address };
        let is_usable = !address.is_empty() && (!secure_only || access::is_secure_auth_url(address));
        if is_usable && !candidates.iter().any(|known| known == address) {
            candidates.push(address.to_owned());
        }
    }
    candidates
}

/// An address as the user may write it. QAQM's own names become [`DEFAULT_SERVER_URL`].
pub fn normalize_server_url(value: &str) -> String {
    static SCHEME: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)^[a-z][a-z0-9+.-]*://").unwrap());
    let raw = value.trim();
    if raw.is_empty() {
        return String::new();
    }
    let address = if SCHEME.is_match(raw) { raw.to_owned() } else { format!("https://{raw}") };
    let Some(url) = Url::parse(&address).ok().filter(Url::has_host) else {
        return raw.trim_end_matches('/').to_owned();
    };
    if matches!(url.host_str(), Some("qaqm.top" | "www.qaqm.top")) {
        return DEFAULT_SERVER_URL.to_owned();
    }
    format!("{}{}", origin(&url), url.path()).trim_end_matches('/').to_owned()
}

/// `https://host:port`, without the port when it is the usual one.
fn origin(url: &Url) -> String {
    let port = url.port().map(|port| format!(":{port}")).unwrap_or_default();
    format!("{}://{}{port}", url.scheme(), url.host_str().unwrap_or_default())
}

/// Like [`normalize_server_url`] for the saved address: retired direct addresses become
/// [`DEFAULT_SERVER_URL`]. Empty when there is none.
pub fn normalize_persisted_server_url(value: &str) -> String {
    let normalized = normalize_server_url(value);
    match Url::parse(&normalized).ok().as_ref().and_then(Url::host_str) {
        Some(RETIRED_HOST | DIRECT_HOST) => DEFAULT_SERVER_URL.to_owned(),
        _ => normalized,
    }
}

/// The address in the configuration, or [`DEFAULT_SERVER_URL`].
pub fn server_url() -> String {
    let saved = config::read(|config| config.text("serverUrl"));
    if saved.trim().is_empty() { DEFAULT_SERVER_URL.to_owned() } else { saved }
}

pub fn client() -> &'static reqwest::blocking::Client {
    super::client()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::testing::TestServer;

    #[test]
    fn a_request_goes_to_the_next_server_until_one_answers_and_a_token_stays_home() {
        assert_eq!(server_candidates("https://direct.qaqm.top/", false), [DEFAULT_SERVER_URL, BARE_FALLBACK_SERVER_URL]);
        assert_eq!(server_candidates("https://a.test/", false), ["https://a.test", DEFAULT_SERVER_URL, BARE_FALLBACK_SERVER_URL]);
        assert_eq!(server_candidates("http://a.test", true), [DEFAULT_SERVER_URL]);

        let server = TestServer::start(|request| {
            assert!(request.starts_with("POST /api/x?y=1 HTTP/1.1\r\n"), "{request}");
            assert!(request.contains("accept: application/json") && request.ends_with("{\"a\":1}"), "{request}");
            "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: 11\r\n\r\n{\"error\":1}"
        });
        let request = Request::post("/api/x?y=1", json!({ "a": 1 }));
        let answer = send(&server.address, &request, &CancelToken::new()).unwrap();
        assert_eq!((answer.status, answer.is_success(), answer.used_fallback), (404, false, false));
        assert_eq!(answer.json::<Value>().unwrap(), json!({ "error": 1 }));

        let session = AuthSession { token: "t".into(), server_url: "https://other.test".into(), user_name: String::new() };
        let request = Request { auth: Some(session), ..Request::get("/api/x") };
        let error = send(&server.address, &request, &CancelToken::new()).unwrap_err();
        assert_eq!(error.to_string(), crate::t!("backend.market.install.allServersUnavailable"));
    }

    #[test]
    fn the_server_without_a_certificate_can_read_and_verify_a_request() {
        let encrypted = encrypt("{\"名\":1}".as_bytes()).unwrap();
        let body: Value = serde_json::from_str(&encrypted.body).unwrap();
        let part = |name: &str| BASE64.decode(body["_qaqmFallback"][name].as_str().unwrap()).unwrap();
        let nonce: [u8; 12] = part("iv").try_into().unwrap();
        let cipher = Aes256Gcm::new(&fallback_key().into());
        assert_eq!(cipher.decrypt(&nonce.into(), part("data").as_slice()).unwrap(), "{\"名\":1}".as_bytes());
        assert_eq!(body["_qaqmFallback"]["data"], json!(encrypted.data));
        // Computed with another implementation.
        let expected = "1a56256b8633e11ab536d145bf699228a4ea758593ad34be54ffc6e1fe6dcc5a";
        assert_eq!(signature("1700000000000", "AAAA", &Method::GET, "/api/mods?x=1", "").unwrap(), expected);
    }

    #[test]
    fn addresses_are_completed_and_retired_ones_replaced() {
        for (written, normal, saved) in [
            ("", "", ""),
            ("WWW.qaqm.top/market/", DEFAULT_SERVER_URL, DEFAULT_SERVER_URL),
            ("http://127.0.0.1:3000/api//", "http://127.0.0.1:3000/api", "http://127.0.0.1:3000/api"),
            ("example.com:443", "https://example.com", "https://example.com"),
            ("http://129.211.14.231:3000", "http://129.211.14.231:3000", DEFAULT_SERVER_URL),
            ("https://direct.qaqm.top", "https://direct.qaqm.top", DEFAULT_SERVER_URL),
        ] {
            assert_eq!(normalize_server_url(written), normal, "{written}");
            assert_eq!(normalize_persisted_server_url(written), saved, "{written}");
        }
    }
}
