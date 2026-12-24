//! Downloads the user starts on a page. The manager says where they go.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::Path,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

use qaqr_core::market::sites::browser::{BrowserDownloadState, DownloadReport, Event, Order};
use webview2_com::{
    BytesReceivedChangedEventHandler, Microsoft::Web::WebView2::Win32::*, StateChangedEventHandler,
};
use windows::core::{BOOL, HSTRING, Result};

use crate::{tell, view::text};

/// How often a running download is reported.
const REPORTS: Duration = Duration::from_millis(200);

struct Download {
    operation: ICoreWebView2DownloadOperation,
    /// Until the manager answered the browser waits.
    question: Option<(ICoreWebView2DownloadStartingEventArgs, ICoreWebView2Deferral)>,
    reported: Instant,
}

/// The downloads that have not ended.
pub struct Downloads {
    running: RefCell<HashMap<u32, Download>>,
    next: Cell<u32>,
    ended: Box<dyn Fn()>,
}

impl Downloads {
    /// `ended` is called after each download that ends.
    pub fn new(ended: impl Fn() + 'static) -> Rc<Self> {
        Rc::new(Self { running: RefCell::default(), next: Cell::new(1), ended: Box::new(ended) })
    }

    pub fn is_empty(&self) -> bool {
        self.running.borrow().is_empty()
    }

    pub fn start(self: &Rc<Self>, args: ICoreWebView2DownloadStartingEventArgs, page_url: String) -> Result<()> {
        let id = self.next.replace(self.next.get() + 1);
        // SAFETY: calls of the page's own objects on its thread.
        unsafe {
            args.SetHandled(true)?;
            let operation = args.DownloadOperation()?;
            let suggested = text(|value| args.ResultFilePath(value));
            let name = Path::new(&suggested).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let mime = text(|value| operation.MimeType(value));
            let mut token = 0;
            operation.add_BytesReceivedChanged(&BytesReceivedChangedEventHandler::create(self.changed(id, false)), &mut token)?;
            operation.add_StateChanged(&StateChangedEventHandler::create(self.changed(id, true)), &mut token)?;
            let report = report(&operation);
            let question = Some((args.clone(), args.GetDeferral()?));
            self.running.borrow_mut().insert(id, Download { operation, question, reported: Instant::now() });
            tell(&Event::Download { id, name, mime, page_url, report });
        }
        Ok(())
    }

    fn changed<T, U>(self: &Rc<Self>, id: u32, at_once: bool) -> Box<dyn FnMut(T, U) -> Result<()>> {
        let downloads: Weak<Self> = Rc::downgrade(self);
        Box::new(move |_, _| {
            if let Some(downloads) = downloads.upgrade() {
                downloads.report(id, at_once);
            }
            Ok(())
        })
    }

    fn report(&self, id: u32, at_once: bool) {
        let operation = {
            let mut running = self.running.borrow_mut();
            let Some(download) = running.get_mut(&id) else { return };
            if !at_once && download.reported.elapsed() < REPORTS {
                return;
            }
            download.reported = Instant::now();
            download.operation.clone()
        };
        let report = report(&operation);
        if report.done {
            self.running.borrow_mut().remove(&id);
        }
        tell(&Event::Progress { id, report });
        if report.done {
            (self.ended)();
        }
    }

    /// Ends a download that never began.
    fn end(&self, id: u32, state: BrowserDownloadState) {
        self.running.borrow_mut().remove(&id);
        tell(&Event::Progress { id, report: DownloadReport { state, done: true, ..Default::default() } });
        (self.ended)();
    }

    pub fn follow(&self, order: &Order) {
        let id = match order {
            Order::Step { .. } => return,
            Order::Save { id, .. } | Order::Refuse { id } | Order::Pause { id } | Order::Resume { id } | Order::Cancel { id } => *id,
        };
        let (operation, question) = {
            let mut running = self.running.borrow_mut();
            let Some(download) = running.get_mut(&id) else { return };
            let answers = matches!(order, Order::Save { .. } | Order::Refuse { .. } | Order::Cancel { .. });
            (download.operation.clone(), if answers { download.question.take() } else { None })
        };
        // SAFETY: calls of the page's own objects on its thread.
        let result = unsafe {
            match (order, question) {
                (Order::Save { path, .. }, Some((args, deferral))) => {
                    let accepted = args.SetResultFilePath(&HSTRING::from(path.as_path()));
                    if accepted.is_err() {
                        // The browser would wait for a better answer forever.
                        let _ = args.SetCancel(true);
                        self.end(id, BrowserDownloadState::Interrupted);
                    }
                    accepted.and(deferral.Complete())
                }
                (Order::Refuse { .. } | Order::Cancel { .. }, Some((args, deferral))) => {
                    let result = args.SetCancel(true).and_then(|()| deferral.Complete());
                    self.end(id, BrowserDownloadState::Canceled);
                    result
                }
                (Order::Pause { .. }, _) => operation.Pause(),
                (Order::Resume { .. }, _) => operation.Resume(),
                (Order::Cancel { .. }, None) => operation.Cancel(),
                _ => Ok(()),
            }
        };
        if let Err(error) = result {
            log::warn!("download {id}: {error}");
        }
        self.report(id, true);
    }
}

fn report(operation: &ICoreWebView2DownloadOperation) -> DownloadReport {
    let (mut state, mut reason) = (COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS, COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE);
    let (mut received, mut total, mut can_resume) = (0_i64, 0_i64, BOOL::default());
    // SAFETY: the values outlive the calls. One that cannot be read keeps its default.
    unsafe {
        let _ = operation.State(&mut state);
        let _ = operation.InterruptReason(&mut reason);
        let _ = operation.BytesReceived(&mut received);
        let _ = operation.TotalBytesToReceive(&mut total);
        let _ = operation.CanResume(&mut can_resume);
    }
    let can_resume = can_resume.as_bool();
    let paused = reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED;
    let ended_by_user = [COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED, COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_SHUTDOWN];
    let (state, done) = match state {
        COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => (BrowserDownloadState::Completed, true),
        COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED if paused => (BrowserDownloadState::Progressing, false),
        COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED if ended_by_user.contains(&reason) => (BrowserDownloadState::Canceled, true),
        COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => (BrowserDownloadState::Interrupted, !can_resume),
        _ => (BrowserDownloadState::Progressing, false),
    };
    DownloadReport {
        state,
        received: received.try_into().unwrap_or_default(),
        total: total.try_into().unwrap_or_default(),
        paused,
        can_resume,
        done,
    }
}
