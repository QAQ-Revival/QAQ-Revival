//! The main window as a whole: where it opens, how it closes, its zoom, and what reaches it from outside.

use std::time::Duration;

use async_channel::Receiver;
use gpui_kit::{AnyWindowHandle, AsyncApp, ExternalPaths, FileDropEvent, Global, PlatformInput, QuitMode};
use qaqr_core::{
    api::{
        desktop::{self as settings, CloseBehavior},
        overlay::{ManagerTarget, OPEN_MANAGER_TARGET},
    },
    config::{self, CONFIG_CHANGED},
    desktop::{
        tray::{Glyph, Tray, TrayEntry, TrayOptions},
        window_state::{Tracker, WindowState},
    },
    games::path_warning,
    runtime::single_instance::{Lock, SECOND_START},
    system::windows::is_process_elevated,
    task,
};
use qaqr_ui::{prelude::*, session as pages};
use qaqr_ui_overlay::OverlayWindow;

use crate::{
    native::{self, Native, NativeEvent},
    route, services,
    shell::Shell,
    start::Started,
};

const WARN_AFTER: Duration = Duration::from_secs(1);
const ICON: &[u8] = include_bytes!("../../../assets/icon/icon.ico");

/// What the icon in the taskbar asks for.
#[derive(Clone, Copy)]
enum TrayCall {
    Show,
    Quit,
}

/// The window and what lives as long as it.
struct Main {
    window: AnyWindowHandle,
    shell: Entity<Shell>,
    native: Option<Native>,
    tracker: Tracker,
    /// The system's part of the program: hotkeys, the icon beside the clock, the in-game window. Not there while a
    /// script drives the program, so a trial leaves no trace on the desktop.
    outside: Option<Outside>,
    zoom: f32,
    asking: bool,
    _lock: Lock,
}

struct Outside {
    tray: Option<Tray>,
    hide_when_ready: bool,
    overlay: Entity<OverlayWindow>,
}

impl Global for Main {}

/// A script clicks through the program, see `desktop/ARCHITECTURE.md`.
pub fn is_driven() -> bool {
    cfg!(feature = "driver") && std::env::var_os("GPUI_KIT_DRIVER").is_some()
}

pub fn open(started: Started, saved: WindowState, cx: &mut App) {
    // Closing the window may only hide it.
    cx.set_quit_mode(QuitMode::Explicit);
    if let Some(route) = std::env::var("QAQR_OPEN").ok().as_deref().and_then(route::parse) {
        pages::open(route, cx);
    }
    let title: SharedString = started.title.clone().into();
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions { title: Some(title), appears_transparent: true, ..Default::default() }),
        // GPUI scales it with the screen and the zoom; `native` keeps it within the screen.
        window_min_size: Some(least()),
        ..place(saved, cx)
    };
    let opened = gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| Shell::new(window, cx)));
    cx.spawn(async move |cx| match opened.await {
        Ok((window, shell)) => cx.update(|cx| set_up(window, shell, started, cx)),
        Err(error) => {
            log::error!("the main window: {error:#}");
            cx.update(|cx| quit(cx));
        }
    })
    .detach();
}

/// The smallest size, before screen scaling and zoom.
fn least() -> Size<Pixels> {
    size(px(theme::MIN_WINDOW.0), px(theme::MIN_WINDOW.1))
}

/// Where the window was, if that place is still on a screen.
fn place(saved: WindowState, cx: &App) -> WindowOptions {
    let Some((display, scale, area)) = native::screen_at(saved.x.zip(saved.y)) else {
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        return WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
    };
    // GPUI counts places on a screen in that screen's scaling.
    let logical = |length: i32| length as f32 / scale;
    let (left, top) = (logical(area.left), logical(area.top));
    let (width, height) = (logical(area.right - area.left), logical(area.bottom - area.top));
    // A size remembered from before there was a smallest one is raised to it.
    let (least_w, least_h) = theme::MIN_WINDOW;
    let (w, h) = ((saved.width as f32).max(least_w).min(width), (saved.height as f32).max(least_h).min(height));
    let origin = match (saved.x, saved.y) {
        (Some(x), Some(y)) => (logical(x).clamp(left, left + width - w), logical(y).clamp(top, top + height - h)),
        _ => (left + (width - w) / 2., top + (height - h) / 2.),
    };
    let bounds = Bounds { origin: point(px(origin.0), px(origin.1)), size: size(px(w), px(h)) };
    let bounds = if saved.maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) };
    WindowOptions { window_bounds: Some(bounds), display_id: Some(display.into()), ..Default::default() }
}

fn set_up(window: AnyWindowHandle, shell: Entity<Shell>, started: Started, cx: &mut App) {
    let (events, native_events) = async_channel::unbounded();
    let native = window
        .update(cx, |_, window, cx| {
            window.on_window_should_close(cx, |_, cx| {
                cx.defer(close);
                false
            });
            native::handle(window)
        })
        .ok()
        .flatten();
    if let Some(native) = native {
        native.attach(events, is_process_elevated(), || services::stop(!is_driven()));
    }
    let (tray_calls, from_tray) = async_channel::unbounded();
    let outside = (!is_driven()).then(|| {
        start_tray(tray_calls, cx);
        services::start_overlay();
        Outside { tray: None, hide_when_ready: false, overlay: OverlayWindow::start(cx) }
    });
    cx.set_global(Main { window, shell, native, tracker: Tracker::default(), outside, zoom: 1., asking: false, _lock: started.lock });
    apply_zoom(cx);
    cx.on_app_quit(|cx| {
        finish(cx);
        async {}
    })
    .detach();
    listen(native_events, on_native, cx);
    listen(
        from_tray,
        |call, cx| match call {
            TrayCall::Show => show(cx),
            TrayCall::Quit => quit(cx),
        },
        cx,
    );
    cx.spawn(async move |cx| {
        let mut starts = SECOND_START.stream();
        while starts.next().await.is_some() {
            cx.update(show);
        }
    })
    .detach();
    follow_settings(cx);
    cx.spawn(async move |cx| {
        let mut targets = OPEN_MANAGER_TARGET.stream();
        while let Some(target) = targets.next().await {
            cx.update(|cx| open_target(target, cx));
        }
    })
    .detach();
    services::start();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(WARN_AFTER).await;
        qaqr_core::task::detach("path warning", || {
            path_warning::warn_at_start();
        });
    })
    .detach();
}

/// The tray helper can take several seconds to answer. Keep the main window responsive meanwhile.
fn start_tray(calls: async_channel::Sender<TrayCall>, cx: &mut App) {
    let dark = cx.tokens().dark;
    cx.spawn(async move |cx| {
        let tray = match task::attempt(move || make_tray(calls, dark)).await {
            Ok(tray) => tray,
            Err(error) => {
                log::warn!("no icon in the taskbar: {error:#}");
                return;
            }
        };
        cx.update(|cx| {
            let dark = cx.tokens().dark;
            let main = cx.global_mut::<Main>();
            // Quitting drops the tray even if it only just became ready.
            let Some(outside) = main.outside.as_mut() else { return };
            tray.set_dark(dark);
            outside.tray = Some(tray);
            if outside.hide_when_ready && let Some(native) = main.native {
                natively(cx, move || {
                    if native.is_minimized() {
                        native.hide();
                    }
                });
            }
        });
    })
    .detach();
}

fn make_tray(calls: async_channel::Sender<TrayCall>, dark: bool) -> qaqr_core::error::Result<Tray> {
    let call = |call: TrayCall| {
        let calls = calls.clone();
        move || {
            let _ = calls.try_send(call);
        }
    };
    let options = TrayOptions {
        tooltip: qaqr_core::APP_NAME.into(),
        icon: ICON.to_vec(),
        entries: vec![
            TrayEntry::item(t!("backend.desktop.windows.showWindow"), Glyph::Window, call(TrayCall::Show)),
            TrayEntry::Separator,
            TrayEntry::item(t!("backend.desktop.windows.quitApplication"), Glyph::Power, call(TrayCall::Quit)),
        ],
        dark,
        on_open: std::sync::Arc::new(call(TrayCall::Show)),
    };
    Tray::start(options)
}

/// The menus of the system follow the theme of the window.
pub fn theme_changed(dark: bool, cx: &App) {
    native::set_dark_menus(dark);
    if let Some(tray) = cx.try_global::<Main>().and_then(|main| main.outside.as_ref()?.tray.as_ref()) {
        tray.set_dark(dark);
    }
}

fn listen<T: 'static>(events: Receiver<T>, act: impl Fn(T, &mut App) + 'static, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Ok(event) = events.recv().await {
            cx.update(|cx| act(event, cx));
        }
    })
    .detach();
}

/// Takes over what the settings page changes: zoom and effects.
fn follow_settings(cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut changes = CONFIG_CHANGED.stream();
        let mut level = config::compatibility_level();
        while changes.latest().await.is_some() {
            cx.update(|cx| {
                apply_zoom(cx);
                let now = config::compatibility_level();
                if std::mem::replace(&mut level, now) != now {
                    theme::apply(cx.appearance().clone(), cx);
                    let shell = cx.global::<Main>().shell.clone();
                    shell.update(cx, |shell, cx| shell.level_changed(cx));
                }
            });
        }
    })
    .detach();
}

/// Runs something that Windows answers with messages to our window before it returns. GPUI cannot take them while the
/// app is being changed, so it has to happen after that.
fn natively(cx: &App, act: impl FnOnce() + 'static) {
    cx.spawn(async move |_| act()).detach();
}

fn apply_zoom(cx: &mut App) {
    let zoom = settings::get_config().ui_zoom as f32;
    let main = cx.global_mut::<Main>();
    if std::mem::replace(&mut main.zoom, zoom) != zoom
        && let Some(native) = main.native
    {
        natively(cx, move || native.set_zoom(zoom, least()));
    }
}

/// Notes size, place and game. They are written a moment later.
pub fn remember(window: &Window, cx: &App) {
    let Some(main) = cx.try_global::<Main>() else { return };
    let bounds = window.window_bounds().get_bounds();
    // `scale_factor` has the zoom in it, and so do the lengths.
    let physical = |length: Pixels| (f32::from(length) * window.scale_factor()).round() as i32;
    let plain = |length: Pixels| (f32::from(length) * main.zoom).round().max(0.) as u32;
    main.tracker.update(WindowState {
        width: plain(bounds.size.width),
        height: plain(bounds.size.height),
        x: Some(physical(bounds.origin.x)),
        y: Some(physical(bounds.origin.y)),
        maximized: main.native.map_or(window.is_maximized(), Native::is_maximized),
        game_id: cx.session().read(cx).game_id().map(str::to_owned),
    });
}

/// Brings the window to the front, from the tray, from below others or from being minimized.
pub fn show(cx: &mut App) {
    let main = cx.global::<Main>();
    if let Some(native) = main.native {
        natively(cx, move || native.show());
    }
}

/// Opens or closes the window over the game.
pub fn toggle_overlay(cx: &mut App) {
    let main = cx.global::<Main>();
    if let Some(outside) = &main.outside {
        let (overlay, window) = (outside.overlay.clone(), main.window);
        // The game takes the screen when the manager is out of the way.
        let _ = window.update(cx, |_, window, _| window.minimize_window());
        overlay.update(cx, |overlay, _| overlay.toggle());
    }
}

fn open_target(target: ManagerTarget, cx: &mut App) {
    pages::open(
        Route::Library(session::LibraryTarget {
            character: Some(target.character_name.into()),
            game_mod: target.mod_name.map(Into::into),
            resource: None,
        }),
        cx,
    );
    show(cx);
}

fn on_native(event: NativeEvent, cx: &mut App) {
    let main = cx.global::<Main>();
    let (window, shell) = (main.window, main.shell.clone());
    match event {
        NativeEvent::Hovering(over) => shell.update(cx, |shell, cx| shell.files_over(over, cx)),
        NativeEvent::Dropped { paths, position } => {
            shell.update(cx, |shell, cx| shell.files_over(false, cx));
            // The same events GPUI makes of a drop it receives itself. What lies under the pointer gets its places to
            // drop on only in the frame after the files came in.
            let _ = window.update(cx, |_, window, cx| {
                let paths = ExternalPaths(paths.into_iter().collect());
                window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Entered { position, paths }), cx);
                window.refresh();
                window.on_next_frame(move |window, _| {
                    window.refresh();
                    window.on_next_frame(move |window, cx| {
                        window.dispatch_event(PlatformInput::FileDrop(FileDropEvent::Submit { position }), cx);
                    });
                });
            });
        }
    }
}

/// The close button: hides the window, quits, or asks which of the two.
fn close(cx: &mut App) {
    let main = cx.global_mut::<Main>();
    main.tracker.flush();
    let (window, driven) = (main.window, main.outside.is_none());
    match settings::get_config().close_behavior {
        CloseBehavior::Quit => quit(cx),
        CloseBehavior::Minimize if !driven => hide(cx),
        _ => {
            if std::mem::replace(&mut main.asking, true) {
                return;
            }
            let asked = window.update(cx, |_, window, cx| {
                Question::new(t!("desktop.close.title"))
                    .detail(t!("desktop.close.detail"))
                    .icon(Lucide::LogOut, Tone::Accent)
                    .button(t!("desktop.close.quit"))
                    .action(t!("backend.desktop.windows.minimizeToTray"))
                    .check(t!("backend.desktop.windows.rememberCloseChoice"))
                    .ask(window, cx)
            });
            cx.spawn(async move |cx| {
                let answer = match asked {
                    Ok(asked) => Some(asked.await),
                    Err(_) => None,
                };
                cx.update(|cx| {
                    cx.global_mut::<Main>().asking = false;
                    let Some(answer) = answer else { return };
                    let behavior = match answer.button {
                        1 => CloseBehavior::Quit,
                        2 => CloseBehavior::Minimize,
                        _ => return,
                    };
                    if answer.checked
                        && let Err(error) = settings::set_close_behavior(behavior)
                    {
                        log::error!("the choice was not saved: {error:#}");
                    }
                    if behavior == CloseBehavior::Quit { quit(cx) } else { hide(cx) }
                });
            })
            .detach();
        }
    }
}

fn hide(cx: &mut App) {
    let main = cx.global_mut::<Main>();
    if let Some(outside) = main.outside.as_mut().filter(|outside| outside.tray.is_none()) {
        // Until the icon is usable, keep a way back through the taskbar. If startup fails it stays there.
        outside.hide_when_ready = true;
        let window = main.window;
        let _ = window.update(cx, |_, window, _| window.minimize_window());
    } else if let Some(native) = main.native {
        natively(cx, move || native.hide());
    }
}

/// Ends the program. A page may as well call `cx.quit()`: what has to be done is done in both cases.
pub fn quit(cx: &mut App) {
    if cx.has_global::<Main>() {
        // Takes the icon away and closes the in-game window at once.
        cx.global_mut::<Main>().outside = None;
    }
    cx.quit();
}

fn finish(cx: &mut App) {
    if let Some(main) = cx.try_global::<Main>() {
        main.tracker.flush();
    }
    services::stop(!is_driven());
}
