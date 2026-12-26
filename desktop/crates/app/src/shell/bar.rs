//! The bar at the top: which game this is and how it stands, what is going on, and starting it.

use std::time::Duration;

use gpui_kit::Entity;
use qaqr_core::{api::games, task};
use qaqr_ui::{label::tooltip, prelude::*};
use qaqr_ui_downloads::market::DeveloperMenu;

use super::{badge, controls, launch::Launch, tasks::Tasks, versions};

pub const HEIGHT: Pixels = px(60.);
/// How often the bar looks whether the game runs.
const LOOK_EVERY: Duration = Duration::from_secs(4);

pub struct Bar {
    launch: Entity<Launch>,
    tasks: Entity<Tasks>,
    running: bool,
    /// The list of tasks is to open by itself.
    show_tasks: bool,
}

impl Bar {
    pub fn new(tasks: Entity<Tasks>, cx: &mut Context<Self>) -> Self {
        cx.observe(&cx.session(), |_, _, cx| cx.notify()).detach();
        cx.observe(&cx.updates(), |_, _, cx| cx.notify()).detach();
        cx.observe(&tasks, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&cx.session(), |bar: &mut Self, _, event, cx| match event {
            SessionEvent::ShowDownloads => {
                bar.show_tasks = true;
                cx.notify();
            }
            SessionEvent::GameSwitched => bar.set_running(false, cx),
            _ => {}
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(game) = this.update(cx, |_, cx| cx.session().read(cx).game_id().map(str::to_owned)) else { break };
                let id = game.clone();
                let running = task::attempt(move || Ok(id.is_some_and(|id| games::game_is_running(&id)))).await;
                let _ = this.update(cx, |bar, cx| {
                    if cx.session().read(cx).game_id() == game.as_deref() {
                        bar.set_running(running.unwrap_or(false), cx);
                    }
                });
                cx.background_executor().timer(LOOK_EVERY).await;
            }
        })
        .detach();
        Self { launch: cx.new(Launch::new), tasks, running: false, show_tasks: false }
    }

    fn set_running(&mut self, running: bool, cx: &mut Context<Self>) {
        if self.running != running {
            self.running = running;
            cx.notify();
        }
    }

    fn render_game(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let session = cx.session();
        let session = session.read(cx);
        let game = session.game();
        let name = match (session.switching(), game) {
            (Some(_), _) => t!("navigation.switchingGame"),
            (None, Some(game)) => game.name.clone(),
            (None, None) if session.is_loaded() => t!("navigation.chooseGame"),
            _ => String::new(),
        };
        let loaders = game.filter(|game| session.switching().is_none() && !game.mod_loaders.is_empty()).map(|game| {
            // A loader without a switch is always on.
            let on = game.mod_loaders.iter().filter(|loader| loader.enabled || !loader.switchable);
            let on: Vec<&str> = on.map(|loader| loader.label.as_str()).collect();
            let label = if on.is_empty() { t!("desktop.bar.noLoader") } else { on.join(&t!("common.listSeparator")) };
            (label, on.is_empty())
        });
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .gap(px(10.))
            .window_control_area(WindowControlArea::Drag)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(theme::FONT_DISPLAY)
                    .text_size(text::TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .children(loaders.filter(|(label, _)| !label.is_empty()).map(|(label, none)| {
                let hint = if none { t!("games.launch.plainHint") } else { t!("desktop.bar.loader", loader = label) };
                div()
                    .id("loader")
                    .occlude()
                    .flex_none()
                    .cursor_pointer()
                    .hover(|style| style.opacity(0.8))
                    .child(Badge::new(label).icon(Lucide::Box))
                    .tooltip(tooltip(hint))
                    .on_click(|_, _, cx| session::open(Route::GameSettings(Some("loader-components".into())), cx))
            }))
            .when(self.running, |line| {
                line.child(Badge::new(t!("desktop.bar.running")).tone(Tone::Success).icon(Lucide::Gamepad2))
            })
            .text_color(tokens.fg)
    }

    fn render_tasks(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let tasks = self.tasks.clone();
        let (running, fraction) = self.tasks.update(cx, |tasks, cx| (tasks.running(cx), tasks.fraction(cx)));
        let show = std::mem::take(&mut self.show_tasks);
        let button = IconButton::new("tasks", Lucide::ListChecks, t!("downloads.center.title"))
            .popover(move |_, _| tasks.clone())
            .align_end()
            .request_open(show)
            .when(running > 0, |button| button.badge(badge(running, cx)));
        // Below the button, so that its number stays readable.
        let ring = fraction.map(|fraction| ProgressRing::new(fraction).size(height::CONTROL));
        div().relative().children(ring.map(|ring| div().absolute().inset_0().child(ring))).child(button)
    }
}

impl Render for Bar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(6.))
            .pr(px(6.))
            .child(self.render_game(cx))
            .child(DeveloperMenu)
            .child(self.render_tasks(cx))
            .child(versions::button(cx))
            .child(
                IconButton::new("overlay", Lucide::PictureInPicture2, t!("desktop.bar.overlay"))
                    .on_click(|_, _, cx| crate::window::toggle_overlay(cx)),
            )
            .child(div().ml(px(6.)).mr(px(6.)).child(self.launch.clone()))
            .child(controls::window_buttons(window, cx))
    }
}
