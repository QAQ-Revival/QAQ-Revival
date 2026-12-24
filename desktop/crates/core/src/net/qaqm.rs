//! The QAQM server, with its replacement when it cannot be reached.

use std::{sync::LazyLock, time::Duration};

use anyhow::Result;
use regex::Regex;
use reqwest::{Method, Url};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub use super::session::{AuthSession, auth_session, auth_session_for, client_id};
use crate::support::{
    config::{self, Fields},
    error::Context,
    task::CancelToken,
};

pub const DEFAULT_SERVER_URL: &str = "https://qaqm.top";
/// Without a certificate: bodies are encrypted and requests signed, and it never gets a token.
pub const BARE_FALLBACK_SERVER_URL: &str = "http://129.211.14.231:18080";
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
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn json<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.body).with_context(|| self.server_url.clone())
    }
}

/// Asks `server` and then the others until one answers. A status below 500 is an answer.
pub fn send(_server: &str, _request: &Request, _cancel: &CancelToken) -> Result<Answer> {
    todo!()
}

/// The servers to try for a configured address, in order.
pub fn server_candidates(_server: &str, _secure_only: bool) -> Vec<String> {
    todo!()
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
