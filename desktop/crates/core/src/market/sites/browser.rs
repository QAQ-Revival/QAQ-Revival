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

/// How a visit ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VisitEnd {
    /// [`Visit::page`] finished it. Otherwise the user closed the window.
    pub finished: bool,
    /// Nothing when the browser ended before it could tell.
    pub session: Option<BrowserSession>,
}

pub trait SiteBrowser: Send + Sync {
    /// Shows the page until `visit` finishes it or the user closes the window. `cancel` closes it
    /// too, and later still stops the downloads that go on after it.
    fn open(&self, request: &OpenRequest, visit: Arc<dyn Visit>, cancel: &task::CancelToken) -> Result<VisitEnd>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BrowserDownloadState {
    /// Running or paused, see [`BrowserDownload::is_paused`].
    #[default]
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

/// How far a download of the browser is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DownloadReport {
    pub state: BrowserDownloadState,
    pub received: u64,
    /// 0 when the server does not tell.
    pub total: u64,
    pub paused: bool,
    pub can_resume: bool,
    /// Nothing follows.
    pub done: bool,
}

/// What the browser program says, a line of JSON each. The first line it reads is the
/// [`OpenRequest`], the others are [`Order`]s. It ends when nobody can give orders any more.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Event {
    /// Waits for [`Order::Step`].
    Page { page: PageState },
    /// Waits for [`Order::Save`] or [`Order::Refuse`].
    Download { id: u32, name: String, mime: String, page_url: String, report: DownloadReport },
    Progress { id: u32, report: DownloadReport },
    /// The window is gone. The program goes on while downloads run.
    Closed { finished: bool, session: BrowserSession },
    /// There is no browser to show the page with.
    Failed { message: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "order", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Order {
    Step { step: Step },
    Save { id: u32, path: PathBuf },
    Refuse { id: u32 },
    Pause { id: u32 },
    Resume { id: u32 },
    Cancel { id: u32 },
}

/// The name of the browser program for `--helper`.
pub const HELPER: &str = "site-browser";

static BROWSER: OnceLock<Box<dyn SiteBrowser>> = OnceLock::new();

/// Replaces the browser program, for tests.
pub fn set_browser(browser: impl SiteBrowser + 'static) {
    let _ = BROWSER.set(Box::new(browser));
}

pub(super) fn browser() -> &'static dyn SiteBrowser {
    BROWSER.get_or_init(|| Box::new(super::browser_process::BrowserProcess)).as_ref()
}
