//! The browser window in which the user signs in to a site or passes its verification.
//!
//! This module only says what is needed. The window is a program of its own, see
//! `browser_process` and the crate `qaqr-site-browser`.

use std::sync::{Arc, OnceLock};

use super::definitions::Source;
use crate::prelude::*;

/// A page to show.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenRequest {
    pub source: Source,
    pub title: String,
    pub url: String,
    /// Holds the site's cookies and storage. Each site has its own.
    pub profile: PathBuf,
    /// Loads the page without showing a window, for markup that a script completes.
    pub hidden: bool,
}

/// What the browser shows now. Reported after every load, and when the user says he is done.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PageState {
    pub url: String,
    pub title: String,
    pub status: u16,
    /// The document is parsed.
    pub ready: bool,
    /// A verification stands before the page.
    pub challenge: bool,
    /// Empty while there is a challenge.
    pub html: String,
    /// The user pressed the button that ends the visit.
    pub confirmed: bool,
}

/// What happens after a [`PageState`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "step", content = "message", rename_all = "camelCase")]
pub enum Step {
    /// The user goes on browsing.
    Continue,
    /// The same, with a message for him.
    Explain(String),
    /// This was the page we waited for. The window closes.
    Finish,
}

/// Decides what a visit is waiting for.
pub trait Visit: Send + Sync {
    fn page(&self, page: &PageState) -> Step;

    /// The user started a download on `page_url`. True when it was given a place to go.
    fn download(&self, _page_url: &str, _download: Arc<dyn BrowserDownload>) -> bool {
        false
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BrowserCookie {
    pub name: String,
    pub value: String,
    /// With a leading dot when subdomains get it too.
    pub domain: String,
    pub path: String,
    /// Seconds since 1970. Nothing for a cookie of the session.
    pub expires: Option<i64>,
    pub secure: bool,
    pub http_only: bool,
}

/// What the visit leaves for the requests that follow.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BrowserSession {
    pub user_agent: String,
    pub cookies: Vec<BrowserCookie>,
}

pub trait SiteBrowser: Send + Sync {
    /// Shows the page until `visit` finishes it. Nothing when the user closed the window.
    fn open(
        &self,
        request: &OpenRequest,
        visit: Arc<dyn Visit>,
        cancel: &task::CancelToken,
    ) -> Result<Option<BrowserSession>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BrowserDownloadState {
    /// Running or paused, see [`BrowserDownload::is_paused`].
    Progressing,
    /// Stopped by an error, see [`BrowserDownload::can_resume`].
    Interrupted,
    Completed,
    Canceled,
}

/// A download that runs inside the browser. It goes on after the window was closed.
pub trait BrowserDownload: Send + Sync {
    fn file_name(&self) -> String;
    fn mime_type(&self) -> String;
    /// 0 when the server does not tell.
    fn total_bytes(&self) -> u64;
    fn received_bytes(&self) -> u64;
    fn is_paused(&self) -> bool;
    fn can_resume(&self) -> bool;
    /// Nothing is written before this.
    fn set_save_path(&self, path: &Path);
    fn pause(&self);
    fn resume(&self);
    fn cancel(&self);
    /// Called while it runs. Set once.
    fn on_update(&self, listener: Box<dyn Fn(BrowserDownloadState) + Send + Sync>);
    /// Called once, at the end. Set once.
    fn on_done(&self, listener: Box<dyn Fn(BrowserDownloadState) + Send + Sync>);
}

static BROWSER: OnceLock<Box<dyn SiteBrowser>> = OnceLock::new();

/// Replaces the browser program, for tests.
pub fn set_browser(browser: impl SiteBrowser + 'static) {
    let _ = BROWSER.set(Box::new(browser));
}

pub(super) fn browser() -> &'static dyn SiteBrowser {
    BROWSER.get_or_init(|| Box::new(super::browser_process::BrowserProcess)).as_ref()
}
