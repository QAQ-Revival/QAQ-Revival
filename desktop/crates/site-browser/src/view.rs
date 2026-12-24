//! The site's page with a bar above it.

use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
    sync::mpsc,
};

use qaqr_core::{
    market::sites::{
        browser::{BrowserCookie, BrowserSession, Event, OpenRequest, Order, PageState, Step},
        definitions::safe_web_url,
    },
    prelude::*,
};
use webview2_com::{
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler, DownloadStartingEventHandler,
    ExecuteScriptCompletedHandler, GetCookiesCompletedHandler, Microsoft::Web::WebView2::Win32::*,
    NavigationCompletedEventHandler, NavigationStartingEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, SourceChangedEventHandler, WebMessageReceivedEventHandler, take_pwstr,
};
use windows::{
    Win32::{
        Foundation::{E_POINTER, HWND, RECT},
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
        UI::{
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{DispatchMessageW, GetMessageW, MSG, PostQuitMessage, TranslateMessage},
        },
    },
    core::{BOOL, HSTRING, Interface as _, PCWSTR, PWSTR},
};

use crate::{
    downloads::Downloads,
    tell,
    window::{Notice, Window},
};

/// The height of the bar at 100 %.
const BAR: i32 = 48;

/// Reads only what is visible of the document; it neither answers nor changes a challenge.
const INSPECT: &str = r#"(() => {
  const title = document.title || '';
  const challenge = /just a moment|attention required|checking your browser|security verification/i.test(title) ||
    !!document.querySelector('#challenge-running, #challenge-stage, #cf-challenge-running, #challenge-form');
  return { title, challenge, ready: document.readyState !== 'loading' };
})()"#;

/// A text a WebView2 getter allocates. Empty when it fails.
pub fn text(get: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> String {
    let mut value = PWSTR::null();
    if get(&mut value).is_err() { String::new() } else { take_pwstr(value) }
}

fn from_webview(error: webview2_com::Error) -> Error {
    match error {
        webview2_com::Error::WindowsError(error) => error.into(),
        error => anyhow::anyhow!("{error}"),
    }
}

fn environment(profile: &Path) -> Result<ICoreWebView2Environment> {
    std::fs::create_dir_all(profile)?;
    let (sender, receiver) = mpsc::channel();
    let folder = HSTRING::from(profile);
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        // SAFETY: the folder outlives the call.
        Box::new(move |handler| unsafe {
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, None::<&ICoreWebView2EnvironmentOptions>, &handler)
                .map_err(Into::into)
        }),
        Box::new(move |result, environment| {
            let _ = sender.send(result.and_then(|()| environment.ok_or_else(|| E_POINTER.into())));
            Ok(())
        }),
    )
    .map_err(from_webview)
    .and_then(|()| Ok(receiver.recv()??))
    .with_context(|| t!("desktop.sites.browserMissing"))
}

fn controller(environment: &ICoreWebView2Environment, window: HWND) -> Result<ICoreWebView2Controller> {
    let (sender, receiver) = mpsc::channel();
    let environment = environment.clone();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        // SAFETY: the window lives as long as the program.
        Box::new(move |handler| unsafe { environment.CreateCoreWebView2Controller(window, &handler).map_err(Into::into) }),
        Box::new(move |result, controller| {
            let _ = sender.send(result.and_then(|()| controller.ok_or_else(|| E_POINTER.into())));
            Ok(())
        }),
    )
    .map_err(from_webview)?;
    Ok(receiver.recv()??)
}

struct Bar {
    controller: ICoreWebView2Controller,
    page: ICoreWebView2,
}

struct View {
    window: Window,
    controller: ICoreWebView2Controller,
    page: ICoreWebView2,
    bar: Bar,
    /// The answer to the last navigation.
    status: Cell<u16>,
    /// What the manager had to say, until the next page.
    message: RefCell<String>,
    /// The user asked to finish and the manager has not answered.
    busy: Cell<bool>,
    closing: Cell<bool>,
    /// The manager knows that the window is gone.
    closed: Cell<bool>,
    downloads: Rc<Downloads>,
    orders: mpsc::Receiver<Order>,
}

/// Shows the page and returns when the window is closed and nothing is downloaded any more.
pub fn show(request: OpenRequest, orders: impl FnOnce(Box<dyn Fn() + Send>) -> mpsc::Receiver<Order>) -> Result<()> {
    // SAFETY: the thread is this program's only one with windows.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let window = Window::new(&request.title)?;
    let waker = window.waker();
    let orders = orders(Box::new(move || waker.wake()));
    window.show();
    let environment = environment(&request.profile)?;
    let bar = Bar::new(&environment, window.handle)?;
    let controller = controller(&environment, window.handle)?;
    // SAFETY: calls of the page's own objects on its thread.
    let page = unsafe { controller.CoreWebView2()? };
    let view = Rc::new_cyclic(|view: &std::rc::Weak<View>| {
        let view = view.clone();
        View {
            window,
            controller,
            page,
            bar,
            status: Cell::new(0),
            message: RefCell::default(),
            busy: Cell::new(false),
            closing: Cell::new(false),
            closed: Cell::new(false),
            downloads: Downloads::new(move || {
                if let Some(view) = view.upgrade() {
                    view.end_when_idle();
                }
            }),
            orders,
        }
    });
    view.connect()?;
    view.lay_out();
    view.window.listen({
        let view = view.clone();
        move |notice| view.notice(notice)
    });
    // SAFETY: as above.
    unsafe { view.page.Navigate(&HSTRING::from(&request.url))? };
    // Orders that came before anyone listened.
    view.follow_orders();
    let mut message = MSG::default();
    // SAFETY: the usual message loop.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        let _ = view.controller.Close();
        let _ = view.bar.controller.Close();
    }
    Ok(())
}

impl Bar {
    fn new(environment: &ICoreWebView2Environment, window: HWND) -> Result<Self> {
        let controller = controller(environment, window)?;
        let texts = json!({
            "reload": t!("downloads.site.refreshVerification"),
            "finish": t!("downloads.site.finishVerification"),
            "confirming": t!("downloads.site.confirming"),
            "loading": t!("downloads.site.loading"),
            "forbidden": t!("downloads.site.forbiddenHint").trim_start_matches([' ', '·']),
        });
        let html = include_str!("bar.html").replace("/*TEXTS*/ {}", &texts.to_string());
        // SAFETY: calls of the page's own objects on its thread.
        unsafe {
            let page = controller.CoreWebView2()?;
            restrict(&page)?;
            page.Settings()?.SetIsWebMessageEnabled(true)?;
            page.Settings()?.SetAreDefaultContextMenusEnabled(false)?;
            page.Settings()?.SetIsZoomControlEnabled(false)?;
            page.NavigateToString(&HSTRING::from(html))?;
            Ok(Self { controller, page })
        }
    }
}

/// What no page here needs.
unsafe fn restrict(page: &ICoreWebView2) -> windows::core::Result<()> {
    // SAFETY: calls of the page's own objects on its thread.
    unsafe {
        let settings = page.Settings()?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsWebMessageEnabled(false)?;
        // Passwords stay with the user; the profile keeps only the site's session.
        let settings: ICoreWebView2Settings4 = settings.cast()?;
        settings.SetIsPasswordAutosaveEnabled(false)?;
        settings.SetIsGeneralAutofillEnabled(false)
    }
}

impl View {
    fn connect(self: &Rc<Self>) -> Result<()> {
        let mut token = 0;
        // SAFETY: calls of the page's own objects on its thread. The handlers keep the view alive,
        // which lives as long as the program anyway.
        unsafe {
            restrict(&self.page)?;
            self.page.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args
                        && safe_web_url(&text(|value| args.Uri(value))).is_none()
                    {
                        args.SetCancel(true)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            // A site's new window opens here, so that there is always one page to finish on.
            self.page.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(|page, args| {
                    let (Some(page), Some(args)) = (page, args) else { return Ok(()) };
                    args.SetHandled(true)?;
                    match safe_web_url(&text(|value| args.Uri(value))) {
                        Some(url) => page.Navigate(&HSTRING::from(url.as_str())),
                        None => Ok(()),
                    }
                })),
                &mut token,
            )?;
            self.page.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(|_, args| match args {
                    Some(args) => args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY),
                    None => Ok(()),
                })),
                &mut token,
            )?;
            let view = self.clone();
            self.page.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |_, _| {
                    view.show_state();
                    Ok(())
                })),
                &mut token,
            )?;
            let view = self.clone();
            self.page.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        view.navigated(&args);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let view = self.clone();
            self.page.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(move |_, args| match args {
                    Some(args) => view.downloads.start(args, view.address()),
                    None => Ok(()),
                })),
                &mut token,
            )?;
            let view = self.clone();
            self.bar.page.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    match text(|value| args.TryGetWebMessageAsString(value)).as_str() {
                        "reload" => view.page.Reload()?,
                        "finish" => {
                            view.busy.set(true);
                            view.show_state();
                            view.inspect(true);
                        }
                        _ => view.show_state(),
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        Ok(())
    }

    fn address(&self) -> String {
        // SAFETY: a getter of the page's own object on its thread.
        text(|value| unsafe { self.page.Source(value) })
    }

    fn navigated(self: &Rc<Self>, args: &ICoreWebView2NavigationCompletedEventArgs) {
        let (mut success, mut reason, mut status) = (BOOL::default(), COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN, 0);
        // SAFETY: the values outlive the calls. One that cannot be read keeps its default.
        unsafe {
            let _ = args.IsSuccess(&mut success);
            let _ = args.WebErrorStatus(&mut reason);
            if let Ok(args) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                let _ = args.HttpStatusCode(&mut status);
            }
        }
        // A click on a download, or a second click, ends the navigation; the page stays.
        if reason == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
            return;
        }
        self.status.set(status.try_into().unwrap_or_default());
        self.message.borrow_mut().clear();
        if !success.as_bool() && status == 0 {
            *self.message.borrow_mut() = t!("backend.siteSessions.verificationLoadFailed");
            return self.show_state();
        }
        self.show_state();
        self.inspect(false);
    }

    /// Tells the manager what the page shows.
    fn inspect(self: &Rc<Self>, confirmed: bool) {
        let state = PageState { url: self.address(), status: self.status.get(), confirmed, ..Default::default() };
        let failed = state.clone();
        let handler = ExecuteScriptCompletedHandler::create(Box::new(move |result, answer| {
            let seen = result.ok().and_then(|()| serde_json::from_str::<PageState>(&answer).ok()).unwrap_or_default();
            let page = PageState { url: state.url, status: state.status, confirmed: state.confirmed, ..seen };
            tell(&Event::Page { page });
            Ok(())
        }));
        // SAFETY: the script outlives the call.
        if unsafe { self.page.ExecuteScript(&HSTRING::from(INSPECT), &handler) }.is_err() {
            tell(&Event::Page { page: failed });
        }
    }

    fn show_state(&self) {
        let host = safe_web_url(&self.address()).and_then(|url| url.host_str().map(str::to_owned));
        let state =
            json!({ "host": host, "status": self.status.get(), "message": *self.message.borrow(), "busy": self.busy.get() });
        // SAFETY: the text outlives the call.
        let _ = unsafe { self.bar.page.PostWebMessageAsJson(&HSTRING::from(state.to_string())) };
    }

    fn lay_out(&self) {
        let area = self.window.client_area();
        // SAFETY: calls of the page's own objects on its thread.
        unsafe {
            let height = BAR * GetDpiForWindow(self.window.handle) as i32 / 96;
            let _ = self.bar.controller.SetBounds(RECT { bottom: height, ..area });
            let _ = self.controller.SetBounds(RECT { top: height, ..area });
        }
    }

    fn notice(self: &Rc<Self>, notice: Notice) {
        match notice {
            Notice::Resized => self.lay_out(),
            // SAFETY: a call of the page's own object on its thread.
            Notice::Activated => _ = unsafe { self.controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) },
            Notice::CloseRequested => self.close(false),
            Notice::Woken => self.follow_orders(),
        }
    }

    fn follow_orders(self: &Rc<Self>) {
        loop {
            match self.orders.try_recv() {
                Ok(Order::Step { step }) => {
                    self.busy.set(false);
                    match step {
                        Step::Continue => {}
                        Step::Explain(message) => *self.message.borrow_mut() = message,
                        Step::Finish => self.close(true),
                    }
                    self.show_state();
                }
                Ok(order) => self.downloads.follow(&order),
                Err(mpsc::TryRecvError::Empty) => return,
                // The manager is gone.
                // SAFETY: only posts a message.
                Err(mpsc::TryRecvError::Disconnected) => return unsafe { PostQuitMessage(0) },
            }
        }
    }

    /// Hides the window and hands over the cookies.
    fn close(self: &Rc<Self>, finished: bool) {
        if self.closing.replace(true) {
            return;
        }
        self.window.hide();
        let view = self.clone();
        let handler = GetCookiesCompletedHandler::create(Box::new(move |_, list| {
            view.tell_closed(finished, list.map(|list| cookies(&list)).unwrap_or_default());
            Ok(())
        }));
        // SAFETY: calls of the page's own objects on its thread.
        let asked = unsafe {
            let _ = self.controller.SetIsVisible(false);
            self.page
                .cast::<ICoreWebView2_2>()
                .and_then(|page| page.CookieManager())
                .and_then(|manager| manager.GetCookies(PCWSTR::null(), &handler))
        };
        if let Err(error) = asked {
            log::warn!("cookies: {error}");
            self.tell_closed(finished, Vec::new());
        }
    }

    fn tell_closed(&self, finished: bool, cookies: Vec<BrowserCookie>) {
        // SAFETY: a getter of the page's own object on its thread.
        let user_agent = text(|value| unsafe { self.page.Settings()?.cast::<ICoreWebView2Settings2>()?.UserAgent(value) });
        tell(&Event::Closed { finished, session: BrowserSession { user_agent, cookies } });
        self.closed.set(true);
        self.end_when_idle();
    }

    fn end_when_idle(&self) {
        if self.closed.get() && self.downloads.is_empty() {
            // SAFETY: only posts a message.
            unsafe { PostQuitMessage(0) };
        }
    }
}

fn cookies(list: &ICoreWebView2CookieList) -> Vec<BrowserCookie> {
    let mut count = 0;
    // SAFETY: the values outlive the calls. A cookie that cannot be read is left out.
    unsafe {
        let _ = list.Count(&mut count);
        (0..count).filter_map(|index| list.GetValueAtIndex(index).ok()).filter_map(|cookie| read(&cookie).ok()).collect()
    }
}

unsafe fn read(cookie: &ICoreWebView2Cookie) -> windows::core::Result<BrowserCookie> {
    let (mut expires, mut session, mut secure, mut http_only) = (0., BOOL::default(), BOOL::default(), BOOL::default());
    // SAFETY: the values outlive the calls.
    unsafe {
        cookie.Expires(&mut expires)?;
        cookie.IsSession(&mut session)?;
        cookie.IsSecure(&mut secure)?;
        cookie.IsHttpOnly(&mut http_only)?;
        Ok(BrowserCookie {
            name: text(|value| cookie.Name(value)),
            value: text(|value| cookie.Value(value)),
            domain: text(|value| cookie.Domain(value)),
            path: text(|value| cookie.Path(value)),
            expires: (!session.as_bool()).then_some(expires as i64),
            secure: secure.as_bool(),
            http_only: http_only.as_bool(),
        })
    }
}
