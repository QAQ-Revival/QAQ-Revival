//! The characters the user hid, to bring them back.

use qaqr_core::{
    api::characters::{self, NamedCover},
    error::Result,
    task,
};
use qaqr_ui::prelude::*;

use crate::{characters::Cover, library::LibraryExt as _};

struct HiddenCharacters {
    game: String,
    /// Nothing while they are read.
    found: Option<Result<Vec<NamedCover>, SharedString>>,
    query: SharedString,
    /// The one that is being brought back.
    restoring: Option<String>,
}

impl HiddenCharacters {
    fn new(game: String, cx: &mut Context<Self>) -> Self {
        let mut this = Self { game, found: None, query: SharedString::default(), restoring: None };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.found = None;
        cx.notify();
        let game = self.game.clone();
        cx.spawn(async move |this, cx| {
            let found = task::attempt(move || characters::get_hidden_characters(Some(&game))).await;
            let _ = this.update(cx, |this, cx| {
                this.found = Some(found.map_err(|error| error.to_string().into()));
                cx.notify();
            });
        })
        .detach();
    }

    fn restore(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.restoring.is_some() {
            return;
        }
        self.restoring = Some(name.clone());
        cx.notify();
        let game = self.game.clone();
        cx.spawn_in(window, async move |this, cx| {
            let restored = name.clone();
            let result = task::attempt(move || characters::set_character_hidden(&restored, false, Some(&game))).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.restoring = None;
                match result {
                    Ok(_) => {
                        if let Some(Ok(found)) = &mut this.found {
                            found.retain(|character| character.name != name);
                        }
                        Toast::new(t!("characters.hide.restored", name = name)).success().show_in(window, cx);
                    }
                    Err(error) => Toast::error(&error).show_in(window, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for HiddenCharacters {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let list = div().flex().flex_col().gap(px(2.));
        let content = match &self.found {
            None => list
                .children((0..6).map(|_| div().h(px(48.)).child(Skeleton::new().height(px(38.)))))
                .into_any_element(),
            Some(Err(error)) => InlineError::new(error.clone())
                .on_retry({
                    let this = cx.weak_entity();
                    move |_, cx| {
                        let _ = this.update(cx, |this, cx| this.load(cx));
                    }
                })
                .into_any_element(),
            Some(Ok(found)) if found.is_empty() => {
                EmptyState::new(Lucide::Eye, t!("characters.hide.empty")).into_any_element()
            }
            Some(Ok(found)) => {
                let query = self.query.trim().to_lowercase();
                let named = |character: &&NamedCover| {
                    let mut names = std::iter::once(&character.name).chain(&character.aliases);
                    query.is_empty() || names.any(|name| name.to_lowercase().contains(&query))
                };
                let rows: Vec<_> = found.iter().filter(named).cloned().collect();
                if rows.is_empty() {
                    div().py(px(24.)).text_center().text_color(tokens.fg3).child(t!("characters.hide.noMatches")).into_any_element()
                } else {
                    list.children(rows.into_iter().map(|character| {
                        let name = character.name.clone();
                        let busy = self.restoring.as_ref() == Some(&name);
                        div()
                            .h(px(48.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .size(px(38.))
                                    .flex_none()
                                    .child(Cover::new(&name, character.cover.as_ref()).rounded(px(10.))),
                            )
                            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                            .child(
                                Button::new(SharedString::from(name.clone()), t!("characters.hide.restore"))
                                    .small()
                                    .loading(busy)
                                    .disabled(self.restoring.is_some())
                                    .on_click(
                                        cx.listener(move |this, _, window, cx| this.restore(name.clone(), window, cx)),
                                    ),
                            )
                    }))
                    .into_any_element()
                }
            }
        };
        let search = matches!(&self.found, Some(Ok(found)) if found.len() > 8);
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .when(search, |page| {
                page.child(
                    SearchField::new("hidden-search", self.query.clone())
                        .placeholder(t!("characters.hide.searchPlaceholder"))
                        .on_change(cx.listener(|this, query: &SharedString, _, cx| {
                            this.query = query.clone();
                            cx.notify();
                        })),
                )
            })
            .child(content)
    }
}

pub(super) fn open(window: &mut Window, cx: &mut App) {
    let library = cx.library();
    let (id, name) = library.read(cx).game().map(|game| (game.id.clone(), game.name.clone())).unwrap_or_default();
    let hidden = cx.new(|cx| HiddenCharacters::new(id, cx));
    Sheet::new(t!("characters.actions.hide"))
        .subtitle(t!("characters.hide.description", gameName = name))
        .width(px(420.))
        .body(hidden)
        .open(window, cx);
}
