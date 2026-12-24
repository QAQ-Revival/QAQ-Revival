//! The shared HTTP clients and a request that can be stopped.

use std::{
    sync::{OnceLock, mpsc},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use reqwest::{
    Method,
    blocking::{Client, ClientBuilder, Response},
    header::{HeaderMap, HeaderName, HeaderValue},
    redirect::Policy,
};
use serde::{Serialize, de::DeserializeOwned};

use crate::support::{error::canceled, task::CancelToken};

/// How long a silent connection may stay open once nobody waits for it any more.
const ABANDONED: Duration = Duration::from_secs(600);
const CONNECT: Duration = Duration::from_secs(30);
/// How often a waiting request looks at its token.
const POLL: Duration = Duration::from_millis(50);

pub fn user_agent() -> String {
    concat!("QAQ-Revival/", env!("CARGO_PKG_VERSION")).to_owned()
}

fn builder() -> ClientBuilder {
    Client::builder().user_agent(user_agent()).connect_timeout(CONNECT).timeout(ABANDONED).pool_idle_timeout(Duration::from_secs(60))
}

fn build(builder: ClientBuilder) -> Client {
    builder.build().unwrap_or_else(|error| {
        log::error!("HTTP client: {error}");
        Client::new()
    })
}

/// Uses the system's proxy and follows redirects. [`get`] and [`fetch`] add timeouts, stopping
/// and the retry without a proxy; use the client itself only for what they cannot do.
pub fn client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| build(builder()))
}

/// Like [`client`], but a redirect is an answer.
pub fn client_without_redirects() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| build(builder().redirect(Policy::none())))
}

fn direct_client(redirects: bool) -> &'static Client {
    static FOLLOWING: OnceLock<Client> = OnceLock::new();
    static PLAIN: OnceLock<Client> = OnceLock::new();
    if redirects {
        FOLLOWING.get_or_init(|| build(builder().no_proxy()))
    } else {
        PLAIN.get_or_init(|| build(builder().no_proxy().redirect(Policy::none())))
    }
}

/// A request, `fetch(url, { method, headers, body, signal })`.
#[derive(Clone)]
#[must_use = "a request is sent by send, json, text or bytes"]
pub struct Fetch {
    method: Method,
    url: String,
    headers: HeaderMap,
    body: Option<Vec<u8>>,
    timeout: Option<Duration>,
    redirects: bool,
    cancel: Option<CancelToken>,
    client: Option<Client>,
}

pub fn fetch(method: Method, url: impl Into<String>) -> Fetch {
    Fetch {
        method,
        url: url.into(),
        headers: HeaderMap::new(),
        body: None,
        timeout: None,
        redirects: true,
        cancel: None,
        client: None,
    }
}

pub fn get(url: impl Into<String>) -> Fetch {
    fetch(Method::GET, url)
}

pub fn post_json(url: impl Into<String>, body: &impl Serialize) -> Result<Fetch> {
    Ok(fetch(Method::POST, url).header("Content-Type", "application/json").body(serde_json::to_vec(body)?))
}

impl Fetch {
    /// Sets a header, replacing an earlier one of that name. A malformed one is left out.
    pub fn header(mut self, name: &str, value: impl AsRef<str>) -> Self {
        match (HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_bytes(value.as_ref().as_bytes())) {
            (Ok(name), Ok(value)) => {
                self.headers.insert(name, value);
            }
            _ => log::warn!("request header {name} is malformed"),
        }
        self
    }
    pub fn headers(mut self, headers: impl IntoIterator<Item = (String, String)>) -> Self {
        for (name, value) in headers {
            self = self.header(&name, value);
        }
        self
    }
    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = Some(body.into());
        self
    }
    /// The longest wait for the answer to begin. Its body is not covered.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }
    pub fn no_redirects(mut self) -> Self {
        self.redirects = false;
        self
    }
    pub fn cancel(mut self, token: &CancelToken) -> Self {
        self.cancel = Some(token.clone());
        self
    }
    /// Sends through a client of the caller's, for instance one with cookies. There is no retry
    /// without a proxy then.
    pub fn client(mut self, client: &Client) -> Self {
        self.client = Some(client.clone());
        self
    }

    fn send_with(&self, client: &Client) -> Result<Response> {
        let mut request = client.request(self.method.clone(), &self.url).headers(self.headers.clone());
        if let Some(body) = &self.body {
            request = request.body(body.clone());
        }
        let (sender, receiver) = mpsc::sync_channel(1);
        std::thread::Builder::new().name("request".into()).spawn(move || {
            let _ = sender.send(request.send());
        })?;
        let started = Instant::now();
        loop {
            match receiver.recv_timeout(POLL) {
                Ok(answer) => return Ok(answer?),
                Err(mpsc::RecvTimeoutError::Disconnected) => anyhow::bail!("the request ended without an answer"),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if self.cancel.as_ref().is_some_and(CancelToken::is_canceled) {
                return Err(canceled());
            }
            if self.timeout.is_some_and(|timeout| started.elapsed() >= timeout) {
                return Err(super::errors::timed_out());
            }
        }
    }

    /// Waits for the status and the headers. Any status is an answer. When the system's proxy
    /// cannot be reached the request goes out directly.
    pub fn send(&self) -> Result<Response> {
        if let Some(client) = &self.client {
            return self.send_with(client);
        }
        let error = match self.send_with(if self.redirects { client() } else { client_without_redirects() }) {
            Err(error) if error.downcast_ref::<reqwest::Error>().is_some_and(reqwest::Error::is_connect) => error,
            answer => return answer,
        };
        self.send_with(direct_client(self.redirects)).map_err(|_| error)
    }

    /// Sends, and fails on a status other than 2xx.
    pub fn send_ok(&self) -> Result<Response> {
        let response = self.send()?;
        if !response.status().is_success() {
            return Err(super::errors::status(response.status()));
        }
        Ok(response)
    }

    /// The whole body of a 2xx answer, at most `limit` bytes.
    pub fn bytes(&self, limit: u64) -> Result<Vec<u8>> {
        let mut body = Vec::new();
        let options = super::DownloadOptions::default().limit(limit);
        super::save_body(self.send_ok()?, &mut body, &options, |_, _| {}, self.cancel.as_ref().unwrap_or(&CancelToken::new()))?;
        Ok(body)
    }

    pub fn text(&self) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.bytes(64 << 20)?).into_owned())
    }

    pub fn json<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.bytes(256 << 20)?).with_context(|| self.url.clone())
    }
}

/// Reads a short answer that may be of any status.
pub(super) fn read_all(response: Response, cancel: &CancelToken) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    super::save_body(response, &mut body, &super::DownloadOptions::default(), |_, _| {}, cancel)?;
    Ok(body)
}

