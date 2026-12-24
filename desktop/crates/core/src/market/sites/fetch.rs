//! One answer of a site, read whole.

use crate::{
    net::{self, DownloadOptions, errors},
    prelude::*,
};

/// Larger answers are not posts.
const MAX_BODY: u64 = 64 << 20;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    pub status: u16,
    /// Where the answer came from after redirects.
    pub url: String,
    /// In lower case.
    pub content_type: String,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn is_ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn is_json(&self) -> bool {
        self.content_type.contains("json")
    }

    pub fn json(&self) -> Result<Value> {
        Ok(serde_json::from_slice(&self.body)?)
    }
}

/// How a service reaches its site. Tests answer from fixtures.
pub type Ask = Box<dyn Fn(&str) -> Result<Reply> + Send + Sync>;

/// Sends a request and reads the answer whatever its status is.
pub fn read(request: net::Fetch, limit: Option<u64>) -> Result<Reply> {
    let response = request.send()?;
    let content_type = response.headers().get("content-type").and_then(|value| value.to_str().ok()).unwrap_or_default();
    let mut reply = Reply {
        status: response.status().as_u16(),
        url: response.url().to_string(),
        content_type: content_type.to_ascii_lowercase(),
        body: Vec::new(),
    };
    let options = DownloadOptions::default().limit(limit.unwrap_or(MAX_BODY));
    net::save_body(response, &mut reply.body, &options, |_, _| {}, &task::CancelToken::new())?;
    Ok(reply)
}

/// True when the site did not answer in time.
pub fn is_timeout(error: &Error) -> bool {
    matches!(error_code(error), Some(errors::TIMED_OUT | errors::STALLED))
}
