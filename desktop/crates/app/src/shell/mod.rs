//! The main window: the rail on the left, the bar on top, the page in between.

mod bar;
mod controls;
mod games;
mod launch;
mod notices;
mod order;
mod rail;
mod scenery;
mod stage;
mod tasks;
mod versions;

use gpui_kit::{AnyView, Entity};
use qaqr_ui::{prelude::*, session as pages};
use qaqr_ui_library::imports::{self, ImportTarget};

use bar::Bar;
use rail::Rail;
use scenery::Scenery;
use stage::Stage;
use tasks::Tasks;

pub struct Shell {
    scenery: Entity<Scenery>,
    rail: Entity<Rail>,
    bar: Entity<Bar>,
    stage: Entity<Stage>,
    /// Files are held over an elevated window. What they are shows only when they are dropped.
    files_over: bool,
    /// The theme the system's menus were told of.
    dark: Option<bool>,
    /// Has the keyboard while no control of a page does, so shortcuts work.
    focus: FocusHandle,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_activation(window, |shell, _, cx| shell.bar.update(cx, |_, cx| cx.notify())).detach();
        cx.observe_window_appearance(window, |_, window, cx| theme::system_changed(window, cx)).detach();
        cx.observe_window_bounds(window, |shell, window, cx| {
            shell.bar.update(cx, |_, cx| cx.notify());
            crate::window::remember(window, cx);
        })
        .detach();
        cx.subscribe_in(&cx.session(), window, |shell, _, event: &SessionEvent, window, cx| match event {
            SessionEvent::GameSwitched => {
                crate::window::remember(window, cx);
                crate::services::game_switched();
            }
            SessionEvent::RouteChanged => {
                // A field of the page that is left must not keep the keyboard. The rail may.
                if !shell.rail.read(cx).focus.contains_focused(window, cx) {
                    window.focus(&shell.focus, cx);
                }
            }
            SessionEvent::ImportDownload { task_id, loader, character } => {
                imports::start_download(task_id.clone(), loader.clone(), character.clone(), window, cx);
            }
            _ => {}
        })
        .detach();
        notices::follow(cx);
        qaqr_ui_arknights::host_reviews(window, cx);
        let tasks = cx.new(Tasks::new);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            scenery: cx.new(Scenery::new),
            rail: cx.new(Rail::new),
            bar: cx.new(|cx| Bar::new(tasks, cx)),
            stage: cx.new(Stage::new),
            files_over: false,
            dark: None,
            focus,
        }
    }

    /// The user wants more or fewer effects.
    pub fn level_changed(&mut self, cx: &mut Context<Self>) {
        self.scenery.update(cx, |scenery, cx| scenery.update(cx));
    }

    pub fn files_over(&mut self, over: bool, cx: &mut Context<Self>) {
        self.files_over = over;
        cx.notify();
    }

    /// Pages of the library know better what to do with files, so they have a place of their own to drop them on.
    fn render_drop(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let library = matches!(cx.session().read(cx).route(), Route::Library(_));
        (!library).then(|| {
            FileDrop::new("files").target(
                |paths, cx| Some(imports::drop_plan(paths, None, cx)),
                |paths, window, cx| imports::start(paths.to_vec(), ImportTarget::default(), window, cx),
            )
        })
    }

    fn render_hovering(&self, cx: &App) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        div().absolute().inset(px(8.)).p(px(16.)).rounded(radius::ISLAND).bg(tokens.scrim).child(
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .rounded(radius::CARD)
                .border_2()
                .border_dashed()
                .border_color(tokens.accent.opacity(0.6))
                .bg(tokens.accent_soft)
                .text_size(text::LARGE)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.fg)
                .child(icon(Lucide::Download, px(28.), tokens.accent_text))
                .child(t!("characters.import.globalDropHint")),
        )
    }
}

/// How many things wait, over the corner of a button.
fn badge(count: usize, cx: &App) -> impl IntoElement + use<> {
    let tokens = cx.tokens();
    let label = if count > 99 { "99+".to_owned() } else { count.to_string() };
    div()
        .min_w(px(16.))
        .h(px(16.))
        .px(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(tokens.accent)
        .text_color(tokens.accent_fg)
        .text_size(px(10.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
}

/// Makes a game current; the library opens for it unless the open page is there for every game.
fn switch(game_id: String, cx: &mut App) {
    let stays = !matches!(cx.session().read(cx).route(), Route::Library(_) | Route::Presets | Route::Gacha);
    let route = if stays { cx.session().read(cx).route().clone() } else { Route::default() };
    switch_and_open(game_id, route, cx);
}

/// Makes a game current and opens a page for it.
fn switch_and_open(game_id: String, route: Route, cx: &mut App) {
    cx.spawn(async move |cx| {
        let result = pages::switch_game(game_id, cx).await;
        cx.update(|cx| match result {
            Ok(()) => pages::open(route, cx),
            Err(error) => Toast::error(&error.context(t!("navigation.switchGameRetry"))).show(cx),
        });
    })
    .detach();
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = cx.tokens().dark;
        if self.dark.replace(dark) != Some(dark) {
            cx.defer(move |cx| crate::window::theme_changed(dark, cx));
        }
        let tokens = cx.tokens();
        let rail = StyleRefinement::default().w(rail::WIDTH).h_full().flex_none();
        let bar = StyleRefinement::default().w_full().h(bar::HEIGHT).flex_none();
        div()
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .font_family(theme::FONT)
            .text_size(text::BODY)
            .text_color(tokens.fg)
            .child(self.scenery.read(cx).ambient())
            .child(
                div().absolute().inset_0().flex().child(AnyView::from(self.rail.clone()).cached(rail)).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(AnyView::from(self.bar.clone()).cached(bar))
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .pr(px(8.))
                                .pb(px(8.))
                                .child(self.stage.clone())
                                .children(self.render_drop(cx)),
                        ),
                ),
            )
            .when(self.files_over, |window| window.child(self.render_hovering(cx)))
    }
}
