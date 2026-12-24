//! All games in one list, for those that find no room in the rail and those that are hidden.

use gpui_kit::base::TestSupportExt as _;
use qaqr_core::{
    api::games::{self, GameInfo},
    task,
};
use qaqr_ui::prelude::*;

use super::order::{self, Dragged, Sorting};

const WIDTH: Pixels = px(300.);
const LIST: &str = "all-games";
const STEP: Pixels = px(48.);

pub struct GameList {
    sorting: Sorting,
    /// A game that is being hidden or shown.
    changing: Option<String>,
}

impl GameList {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&cx.session(), |_, _, cx| cx.notify()).detach();
        Self { sorting: Sorting::default(), changing: None }
    }

    fn row(&self, game: &GameInfo, only: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let session = cx.session();
        let session = session.read(cx);
        let active = session.is_game(&game.id);
        let busy = session.switching() == Some(game.id.as_str()) || self.changing.as_ref() == Some(&game.id);
        let id: SharedString = game.id.clone().into();
        let state = match (game.hidden, game.mod_folder_path.is_empty()) {
            (true, _) => t!("desktop.games.hidden"),
            (false, true) => t!("navigation.independentGameSettings"),
            (false, false) => t!("navigation.modsConfigured"),
        };
        let (open, toggle, hidden) = (game.id.clone(), game.id.clone(), game.hidden);
        let picture = game.clone();
        div()
            .id(id.clone())
            .test_support()
            .group("game")
            .role(Role::MenuItemRadio)
            .aria_label(game.name.clone())
            .w_full()
            .h(STEP - px(2.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(radius::CONTROL)
            .cursor_pointer()
            .when(active, |row| row.bg(tokens.accent_soft))
            .when(!active, |row| row.hover(|style| style.bg(tokens.hover)))
            .when(self.sorting.is_dragged(&id), |row| row.opacity(0.35))
            .child(div().size(px(32.)).flex_none().when(hidden, |tile| tile.opacity(0.5)).child(GameIcon::new(game).rounded(px(8.))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .when(active, |name| name.font_weight(FontWeight::SEMIBOLD).text_color(tokens.accent_text))
                            .child(game.name.clone()),
                    )
                    .child(div().truncate().text_size(text::TINY).text_color(tokens.fg3).child(state)),
            )
            .child(match (hidden, only) {
                (true, _) => IconButton::new("show", Lucide::Eye, t!("desktop.games.show")),
                (false, only) => IconButton::new("hide", Lucide::EyeOff, t!("desktop.games.hide")).disabled(only),
            }.small().loading(busy).on_click(cx.listener(move |list, _, _, cx| {
                list.set_hidden(toggle.clone(), !hidden, cx);
            })))
            .on_click(move |_, window, cx| {
                if !hidden {
                    close_popup(window, cx);
                    super::switch(open.clone(), cx);
                }
            })
            .when(!hidden && !only, |row| {
                row.on_drag(Dragged { list: LIST, id }, move |_, _, _, cx| {
                    let game = picture.clone();
                    cx.new(|_| super::rail::game_picture(game))
                })
            })
    }

    fn set_hidden(&mut self, id: String, hidden: bool, cx: &mut Context<Self>) {
        if self.changing.is_some() {
            return;
        }
        self.changing = Some(id.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = set_hidden(id, hidden).await;
            let _ = this.update(cx, |list, cx| {
                list.changing = None;
                if let Err(error) = result {
                    Toast::error(&error).show(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// The next game becomes current when the current one is hidden.
pub async fn set_hidden(id: String, hidden: bool) -> qaqr_core::error::Result<()> {
    task::attempt(move || games::game_set_hidden(&id, hidden, None)).await.map(|_| ())
}

impl Render for GameList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sorting.settle(cx);
        let tokens = cx.tokens().clone();
        let (shown, hidden) = {
            let session = cx.session();
            let session = session.read(cx);
            let (hidden, shown): (Vec<GameInfo>, Vec<GameInfo>) =
                session.all_games().iter().cloned().partition(|game| game.hidden);
            (shown, hidden)
        };
        let ids: Vec<SharedString> = shown.iter().map(|game| game.id.clone().into()).collect();
        let only = shown.len() < 2;
        let rows: Vec<_> = shown
            .iter()
            .zip(&ids)
            .enumerate()
            .map(|(slot, (game, id))| {
                let top = order::glide(LIST, id, slot, STEP, window, cx);
                div().absolute().top(top).left_0().right_0().child(self.row(game, only, cx))
            })
            .collect();
        let hidden: Vec<_> = hidden.iter().map(|game| self.row(game, false, cx)).collect();
        let height = STEP * rows.len() as f32;
        div()
            .w(WIDTH)
            .max_h(window.viewport_size().height - px(48.))
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(16.))
                    .pt(px(14.))
                    .pb(px(8.))
                    .text_size(text::LARGE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!("desktop.rail.allGames")),
            )
            .child(
                ScrollArea::new("all-games").child(
                    div()
                        .px(px(8.))
                        .pb(px(8.))
                        .child(div().relative().h(height).children(rows).on_drag_move(cx.listener(
                            move |list, event: &DragMoveEvent<Dragged>, _, cx| {
                                let dragged = event.drag(cx).clone();
                                if dragged.list != LIST {
                                    return;
                                }
                                let offset = event.event.position.y - event.bounds.top();
                                let moved = list.sorting.moved(&ids, &dragged.id, offset, STEP);
                                super::rail::reorder(|_| moved, cx);
                                cx.notify();
                            },
                        )))
                        .when(!hidden.is_empty(), |list| {
                            let line = div().h(px(1.)).mx(px(8.)).my(px(8.)).bg(tokens.line);
                            list.child(line).children(hidden)
                        }),
                ),
            )
    }
}
