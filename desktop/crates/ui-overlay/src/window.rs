//! The two native windows and their life. When, where and how they stand is decided in
//! [`qaqr_core::overlay::window`]; this carries it out.

use std::time::Duration;

use qaqr_core::{
    config,
    overlay::window::{self as rules, PREWARM_DELAY, Pane, Panel, Request},
    task,
};
use qaqr_ui::prelude::*;

use crate::{native, side::SideView, state::OverlayState, view::OverlayView};

/// The in-game window with its side panel. The program keeps one for as long as it runs.
///
/// The windows themselves come and go: they are made ahead and hidden, and made again when the
/// way they are drawn has changed.
pub struct OverlayWindow {
    state: Entity<OverlayState>,
    main: Option<Made<OverlayView>>,
    side: Option<Made<SideView>>,
    _requests: Task<()>,
    _prewarm: Task<()>,
}

/// A native window and what it shows.
struct Made<V: 'static> {
    window: AnyWindowHandle,
    handle: native::Handle,
    view: Entity<V>,
}

impl<V> Clone for Made<V> {
    fn clone(&self) -> Self {
        Self { window: self.window, handle: self.handle, view: self.view.clone() }
    }
}

struct Current(WeakEntity<OverlayWindow>);

impl Global for Current {}

impl OverlayWindow {
    /// Starts listening for the hotkey and makes the hidden window a moment later, so that the
    /// first press shows it at once.
    pub fn start(cx: &mut App) -> Entity<Self> {
        let overlay = cx.new(|cx| {
            let mut requests = rules::REQUESTS.stream();
            Self {
                state: cx.new(OverlayState::new),
                main: None,
                side: None,
                _requests: cx.spawn(async move |this, cx| {
                    while let Some(request) = requests.next().await {
                        if let Err(error) = carry_out(request, &this, cx).await {
                            log::error!("in-game window: {error:#}");
                        }
                    }
                }),
                _prewarm: cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(PREWARM_DELAY).await;
                    if config::compatibility_level() == 0
                        && let Err(error) = main(&this, cx).await
                    {
                        log::error!("in-game window: {error:#}");
                    }
                }),
            }
        });
        let weak = overlay.downgrade();
        cx.set_global(Current(weak));
        overlay
    }

    /// Shows or hides the window, as the hotkey does.
    pub fn toggle(&self) {
        rules::toggle();
    }

    pub fn open(&self) {
        if !rules::is_visible() {
            rules::toggle();
        }
    }

    /// Hides the window and gives the keyboard back to the game.
    pub fn hide(&self) {
        rules::hide();
    }

    pub fn is_open(&self) -> bool {
        rules::is_visible()
    }

    /// Does all that comes before the window is shown, for looking at the hidden window itself.
    #[cfg(feature = "driver")]
    pub fn rehearse(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Err(error) = prepare(&this, cx).await {
                log::error!("in-game window: {error:#}");
            }
        })
        .detach();
    }

    /// Changes the size of the window with everything in it.
    pub fn set_scale(&self, scale: f64) {
        task::detach("overlay scale", move || {
            if let Err(error) = rules::set_scale(scale) {
                log::error!("in-game window: {error:#}");
            }
        });
    }
}

/// Shows the side panel beside the window with what `fill` puts into it.
pub(crate) fn show_side(
    panel: Panel,
    fill: impl FnOnce(&mut SideView, &mut Window, &mut Context<SideView>) + 'static,
    cx: &mut App,
) {
    #[cfg(feature = "driver")]
    if let Some(stage) = cx.try_global::<crate::stage::Current>() {
        let (window, side) = (stage.window, stage.side.clone());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| side.update(cx, |view, cx| fill(view, window, cx)));
        });
        return;
    }
    let Some(overlay) = cx.try_global::<Current>().map(|current| current.0.clone()) else { return };
    cx.spawn(async move |cx| {
        let shown = async {
            let side = side(&overlay, cx).await?;
            side.window.update(cx, |_, window, cx| side.view.update(cx, |view, cx| fill(view, window, cx)))?;
            native::place(side.handle, rules::scale(), rules::side_bounds(panel));
            native::paint(side.handle);
            rules::present_side(panel);
            anyhow::Ok(())
        };
        if let Err(error) = shown.await {
            log::error!("side panel: {error:#}");
        }
    })
    .detach();
}

async fn carry_out(request: Request, this: &WeakEntity<OverlayWindow>, cx: &mut AsyncApp) -> anyhow::Result<()> {
    match request {
        Request::Show(_) => {
            prepare(this, cx).await?;
            rules::present();
        }
        Request::Hide { return_focus } => {
            let (made, side) = this.update(cx, |this, _| (this.main.clone(), this.side.clone()))?;
            if let Some(made) = &made {
                let was_full = made.window.update(cx, |_, window, _| {
                    let is_full = window.is_fullscreen();
                    if is_full {
                        window.toggle_fullscreen();
                    }
                    is_full
                })?;
                if was_full {
                    // The window leaves full screen in a task of its own.
                    cx.background_executor().timer(Duration::from_millis(1)).await;
                }
            }
            rules::withdraw(return_focus);
            if let Some(made) = made {
                made.window.update(cx, |_, window, cx| made.view.update(cx, |view, cx| view.hidden(window, cx)))?;
            }
            if let Some(side) = side {
                side.view.update(cx, |view, cx| view.hidden(cx));
            }
        }
        Request::HideSide => {
            rules::withdraw_side();
            if let Some(side) = this.update(cx, |this, _| this.side.clone())? {
                side.view.update(cx, |view, cx| view.hidden(cx));
            }
        }
        Request::Place => {
            let (made, side) = this.update(cx, |this, _| (this.main.clone(), this.side.clone()))?;
            if let Some(made) = made {
                native::place(made.handle, rules::scale(), rules::bounds());
            }
            if let Some(side) = side {
                let panel = side.view.read_with(cx, |view, _| view.panel());
                native::place(side.handle, rules::scale(), rules::side_bounds(panel));
            }
        }
        Request::PlaceSide => rules::place_side(),
        Request::Close => {
            let (made, side) = this.update(cx, |this, _| (this.main.take(), this.side.take()))?;
            let made = made.map(|made| (made.window, made.handle));
            let side = side.map(|side| (side.window, side.handle));
            for (window, handle) in made.into_iter().chain(side) {
                window.update(cx, |_, window, _| window.remove_window())?;
                rules::closed(handle);
            }
        }
    }
    Ok(())
}

/// Fills the window and draws it at its place while it is still hidden.
async fn prepare(this: &WeakEntity<OverlayWindow>, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let made = main(this, cx).await?;
    made.window.update(cx, |_, window, cx| made.view.update(cx, |view, cx| view.shown(window, cx)))?;
    native::place(made.handle, rules::scale(), rules::bounds());
    native::paint(made.handle);
    Ok(())
}

/// The main window, made when there is none.
async fn main(this: &WeakEntity<OverlayWindow>, cx: &mut AsyncApp) -> anyhow::Result<Made<OverlayView>> {
    if let Some(made) = this.read_with(cx, |this, _| this.main.clone())? {
        return Ok(made);
    }
    let state = this.read_with(cx, |this, _| this.state.clone())?;
    let made = make(move |window, cx| OverlayView::new(state, window, cx), cx).await?;
    rules::opened(made.handle);
    this.update(cx, |this, _| this.main = Some(made.clone()))?;
    native::place(made.handle, rules::scale(), rules::bounds());
    // Also takes it from above the other windows, where GPUI puts it.
    rules::withdraw(false);
    Ok(made)
}

async fn side(this: &WeakEntity<OverlayWindow>, cx: &mut AsyncApp) -> anyhow::Result<Made<SideView>> {
    if let Some(made) = this.read_with(cx, |this, _| this.side.clone())? {
        return Ok(made);
    }
    let state = this.read_with(cx, |this, _| this.state.clone())?;
    let made = make(move |window, cx| SideView::new(state, window, cx), cx).await?;
    rules::side_opened(made.handle);
    this.update(cx, |this, _| this.side = Some(made.clone()))?;
    rules::withdraw_side();
    Ok(made)
}

/// Makes a hidden window through which the game shows, blurred.
async fn make<V: Render>(
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
    cx: &mut AsyncApp,
) -> anyhow::Result<Made<V>> {
    let opening = cx.update(|cx| {
        let background = if rules::is_opaque() {
            WindowBackgroundAppearance::Opaque
        } else if cx.tokens().effects {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Transparent
        };
        let options = WindowOptions {
            titlebar: None,
            kind: WindowKind::PopUp,
            show: false,
            focus: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: background,
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| build(window, cx)))
    });
    let (window, view) = opening.await?;
    let handle = window.update(cx, |_, window, cx| {
        base::Root::update(window, cx, |root, _, cx| {
            root.style().background = Some(transparent_black().into());
            cx.notify();
        });
        native::handle_of(window)
    })?;
    let handle = handle.ok_or_else(|| anyhow::anyhow!("the window has no handle"))?;
    native::dress(handle);
    Ok(Made { window, handle, view })
}

/// Tells core when the user goes to another window. For the constructors of the two views.
pub(crate) fn watch_activation<V: 'static>(pane: Pane, window: &mut Window, cx: &mut Context<V>) {
    cx.observe_window_activation(window, move |_, window, _| {
        if !window.is_window_active() {
            rules::deactivated(pane);
        }
    })
    .detach();
}
