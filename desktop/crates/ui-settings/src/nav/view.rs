use qaqr_ui::{label::tooltip, prelude::*};

use super::{
    Hit,
    modules::{LoaderState, Module, Page},
};
use crate::{Scope, SettingsPage};

impl SettingsPage {
    pub(crate) fn navigation(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let searching = !self.query.is_empty();
        let game_name = cx.session().read(cx).game().map(|game| SharedString::from(&game.name));
        let list = div()
            .id("settings-nav")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|page, event: &KeyDownEvent, _, cx| {
                let down = match event.keystroke.key.as_str() {
                    "up" => false,
                    "down" => true,
                    _ => return,
                };
                cx.stop_propagation();
                page.turn(down, cx);
            }))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.nav_scroll)
            .px(px(8.))
            .pb(px(10.));
        let list = if searching {
            list.child(self.hits(&tokens, cx))
        } else {
            // The groups are direct children, so that the page can scroll to one of them.
            let (game, general) = (self.game_modules.clone(), self.general_modules.clone());
            list.when_some(game_name.filter(|_| !game.is_empty()), |list, name| {
                list.child(heading(&tokens, name))
                    .children(game.iter().map(|module| self.module(Scope::Game, module, &tokens, cx)))
                    .child(div().h(px(1.)).mx(px(10.)).mt(px(12.)).mb(px(6.)).flex_none().bg(tokens.line))
            })
            .children(general.iter().map(|module| self.module(Scope::General, module, &tokens, cx)))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px(px(8.))
                    .pt(px(13.))
                    .pb(px(6.))
                    .child(SearchField::of(&self.search).placeholder(t!("desktop.settings.search"))),
            )
            .child(list)
    }

    /// One group of pages under a quiet label. A loader's label says whether it is in use and folds
    /// its pages; the group with the open page cannot be folded.
    fn module(
        &self,
        scope: Scope,
        module: &Module,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let current = (scope == self.scope).then(|| self.page(scope));
        let holds_current = module.pages.iter().any(|page| Some(page.id) == current);
        let state = LoaderState::of(cx.session().read(cx).game(), module);
        let open = self.is_open(module, state) || holds_current;
        let id = module.id;
        let count: usize = module.pages.iter().map(|page| cx.updates().read(cx).count(page.id)).sum();
        let head = div()
            .id(ElementId::Name(format!("module-{id}").into()))
            .h(px(30.))
            .mt(px(6.))
            .px(px(10.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .rounded(radius::CONTROL)
            .text_size(text::SMALL)
            .text_color(tokens.fg3)
            .child(div().truncate().child(module.label.clone()))
            .when_some(state, |head, state| {
                let folds = !holds_current;
                head.child(div().flex_1())
                    .when(!open && count > 0, |head| head.child(counter(tokens, count)))
                    .child(
                        div()
                            .flex_none()
                            .text_size(text::TINY)
                            .when(state == LoaderState::Enabled, |label| label.text_color(tokens.accent_text))
                            .child(state.label()),
                    )
                    .child(icon(
                        if open { Lucide::ChevronDown } else { Lucide::ChevronRight },
                        px(13.),
                        tokens.fg3.opacity(if folds { 1. } else { 0.4 }),
                    ))
                    .when(folds, |head| {
                        head.cursor_pointer().hover(|style| style.bg(tokens.hover).text_color(tokens.fg2)).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.folds.insert(id, (state, !open));
                                cx.notify();
                            }),
                        )
                    })
            });
        div().flex_none().flex().flex_col().child(head).when(open, |group| {
            group.child(div().flex().flex_col().gap(px(1.)).children(
                module.pages.iter().map(|page| self.entry(scope, page, Some(page.id) == current, tokens, cx)),
            ))
        })
    }

    fn entry(
        &self,
        scope: Scope,
        page: &Page,
        active: bool,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = page.id;
        let color = if active { tokens.accent_text } else { tokens.fg2 };
        let count = cx.updates().read(cx).count(id);
        div()
            .id(id)
            .h(px(32.))
            .px(px(10.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .rounded(radius::CONTROL)
            .cursor_pointer()
            .map(|row| {
                if active {
                    row.bg(tokens.accent_soft).font_weight(FontWeight::SEMIBOLD).text_color(tokens.accent_text)
                } else {
                    row.text_color(tokens.fg).hover(|style| style.bg(tokens.hover))
                }
            })
            .child(icon(page.icon, px(16.), color))
            .child(div().flex_1().min_w_0().truncate().child(page.label.clone()))
            .when(count > 0 && scope == Scope::Game, |row| {
                row.child(counter(tokens, count)).tooltip(tooltip(t!("games.updates.availableCount", count = count)))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.clicked = true;
                this.choose(scope, id, "", cx);
            }))
    }

    fn hits(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let none = self.hits.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(1.))
            .when(none, |list| {
                list.child(
                    div()
                        .px(px(10.))
                        .py(px(8.))
                        .text_size(text::SMALL)
                        .text_color(tokens.fg3)
                        .child(t!("desktop.settings.nothingFound")),
                )
            })
            .children(self.hits.iter().enumerate().map(|(index, hit)| {
                let selected = index == self.selected_hit;
                let Hit { icon: name, title, place, .. } = hit.clone();
                div()
                    .id(("hit", index))
                    .h(px(46.))
                    .px(px(10.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.))
                    .rounded(radius::CONTROL)
                    .cursor_pointer()
                    .when(selected, |row| row.bg(tokens.control))
                    .hover(|style| style.bg(tokens.hover))
                    .child(icon(name, px(16.), tokens.fg2))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(div().truncate().text_color(tokens.fg).child(title))
                            .child(div().truncate().text_size(text::TINY).text_color(tokens.fg3).child(place)),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.take(index, window, cx)))
            }))
    }
}

fn heading(tokens: &Tokens, name: SharedString) -> impl IntoElement {
    div()
        .flex_none()
        .px(px(10.))
        .pt(px(6.))
        .text_size(text::LARGE)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tokens.fg)
        .truncate()
        .child(name)
}

/// How many updates wait on a page.
fn counter(tokens: &Tokens, count: usize) -> impl IntoElement {
    div()
        .h(px(16.))
        .min_w(px(16.))
        .px(px(5.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(tokens.info_soft)
        .text_size(px(10.))
        .text_color(tokens.info)
        .child(count.to_string())
}
