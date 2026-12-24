//! The QAQM server, with its replacement when it cannot be reached.

use std::time::Duration;

use anyhow::Result;
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde_json::Value;

pub use super::session::{AuthSession, auth_session, auth_session_for, client_id};
use crate::support::{error::Context, task::CancelToken};

pub const DEFAULT_SERVER_URL: &str = "https://qaqm.top";
/// Without a certificate: bodies are encrypted and requests signed, and it never gets a token.
pub const BARE_FALLBACK_SERVER_URL: &str = "http://129.211.14.231:18080";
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
pub fn normalize_server_url(_value: &str) -> String {
    todo!()
}

/// Like [`normalize_server_url`] for the saved address: retired direct addresses become
/// [`DEFAULT_SERVER_URL`]. Empty when there is none.
pub fn normalize_persisted_server_url(_value: &str) -> String {
    todo!()
}

/// The address in the configuration, or [`DEFAULT_SERVER_URL`].
pub fn server_url() -> String {
    todo!()
}

pub fn client() -> &'static reqwest::blocking::Client {
    super::client()
}
