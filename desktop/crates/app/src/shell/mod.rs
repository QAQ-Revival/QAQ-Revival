//! The main window: the rail on the left, the bar on top, the page in between.

mod bar;
mod controls;
mod order;
mod rail;
mod scenery;
mod stage;

use gpui_kit::{AnyView, Entity};
use qaqr_ui::{prelude::*, session as pages};

use bar::Bar;
use rail::Rail;
use scenery::Scenery;
use stage::Stage;

pub struct Shell {
    scenery: Entity<Scenery>,
    rail: Entity<Rail>,
    bar: Entity<Bar>,
    stage: Entity<Stage>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_activation(window, |shell, _, cx| shell.bar.update(cx, |_, cx| cx.notify())).detach();
        cx.observe_window_appearance(window, |_, window, cx| theme::system_changed(window, cx)).detach();
        Self {
            scenery: cx.new(Scenery::new),
            rail: cx.new(Rail::new),
            bar: cx.new(Bar::new),
            stage: cx.new(Stage::new),
        }
    }
}

/// Makes a game current; the library opens for it unless the open page is there for every game.
fn switch(game_id: String, cx: &mut App) {
    cx.spawn(async move |cx| {
        let result = pages::switch_game(game_id, cx).await;
        cx.update(|cx| match result {
            Ok(()) => {
                if matches!(cx.session().read(cx).route(), Route::Library(_) | Route::Presets | Route::Gacha) {
                    pages::open(Route::default(), cx);
                }
            }
            Err(error) => log::error!("switching the game: {error:#}"),
        });
    })
    .detach();
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens();
        let rail = StyleRefinement::default().w(rail::WIDTH).h_full().flex_none();
        let bar = StyleRefinement::default().w_full().h(bar::HEIGHT).flex_none();
        div()
            .size_full()
            .relative()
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
                        .child(div().flex_1().min_h_0().pr(px(8.)).pb(px(8.)).child(self.stage.clone())),
                ),
            )
    }
}
