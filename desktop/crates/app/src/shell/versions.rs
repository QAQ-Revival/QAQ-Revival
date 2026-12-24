//! What of the current game can be updated: a panel under the button in the bar.

use qaqr_core::api::install::{UpdateItem, UpdateSource, Variant};
use qaqr_ui::{label::tooltip, prelude::*};

use super::badge;

const WIDTH: Pixels = px(400.);

pub fn button(cx: &App) -> impl IntoElement {
    let updates = cx.updates();
    let updates = updates.read(cx);
    let count = updates.items().len();
    let checking = updates.is_checking();
    let label = match (count, checking) {
        (0, true) => t!("games.updates.checking"),
        (0, false) => t!("games.updates.check"),
        _ => t!("games.updates.availableCount", count = count),
    };
    IconButton::new("updates", Lucide::RefreshCw, label)
        .loading(checking && count == 0)
        .disabled(cx.session().read(cx).game().is_none())
        .popover(panel)
        .align_end()
        .when(count > 0, |button| button.badge(badge(count, cx)))
}

/// Looks for updates when nothing was ever checked. Call it when the panel opens.
fn check_first(cx: &mut App) {
    let updates = cx.updates();
    let state = updates.read(cx);
    if state.record().is_some_and(|record| record.last_checked_at.is_none()) && !state.is_busy() {
        updates::check(cx);
    }
}

fn panel(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let opened = window.use_keyed_state("updates-opened", cx, |_, _| false);
    if !*opened.read(cx) {
        opened.update(cx, |opened, _| *opened = true);
        cx.defer(check_first);
    }
    let tokens = cx.tokens().clone();
    let state = cx.updates();
    let state = state.read(cx);
    let game = cx.session().read(cx).game().map(|game| game.name.clone()).unwrap_or_default();
    let (busy, checking) = (state.is_busy(), state.is_checking());
    let known = state.record().is_some();
    let checked = state.record().is_some_and(|record| record.last_checked_at.is_some());
    let all: Vec<String> = state
        .items()
        .iter()
        .filter(|item| item.source != UpdateSource::Client && item.updatable)
        .map(|item| item.id.clone())
        .collect();
    let warning = match (state.error(), state.is_partial()) {
        (Some(error), _) => Some(error.clone()),
        (None, true) => Some(t!("games.updates.partial").into()),
        _ => None,
    };
    let empty = match (known && !checking, checked) {
        (false, _) => (Tone::Neutral, Lucide::LoaderCircle, t!("games.updates.checking")),
        (true, false) => (Tone::Neutral, Lucide::CircleQuestionMark, t!("games.updates.states.unchecked")),
        (true, true) => (Tone::Success, Lucide::CircleCheck, t!("games.updates.empty")),
    };
    let rows: Vec<_> = state
        .items()
        .iter()
        .map(|item| {
            let failure = state.failure(&item.id).cloned();
            row(item, busy, state.working() == Some(item.id.as_str()), failure, &tokens)
        })
        .collect();
    let completed = state.completed();
    div()
        .w(WIDTH)
        .flex()
        .flex_col()
        .child(
            div()
                .h(px(52.))
                .pl(px(18.))
                .pr(px(12.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().text_size(text::LARGE).font_weight(FontWeight::SEMIBOLD).child(t!("games.updates.panel")))
                .child(div().flex_1().min_w_0().truncate().text_size(text::SMALL).text_color(tokens.fg3).child(game))
                .child(
                    Button::new("check", t!("settings.mi.check"))
                        .ghost()
                        .small()
                        .icon(Lucide::RefreshCw)
                        .loading(checking)
                        .disabled(busy || !known)
                        .on_click(|_, _, cx| updates::check(cx)),
                ),
        )
        .when(rows.is_empty(), |panel| {
            let (tone, name, text) = empty;
            panel.child(div().px(px(18.)).pb(px(14.)).flex().items_center().gap(px(10.)).text_color(tokens.fg2).map(|line| {
                let mark = match name {
                    Lucide::LoaderCircle => Spinner::new().color(tokens.fg3).into_any_element(),
                    name => icon(name, px(16.), tone.color(&tokens)).into_any_element(),
                };
                line.child(mark).child(text)
            }))
        })
        .child(div().flex().flex_col().px(px(8.)).children(rows))
        .when(completed > 0, |panel| {
            let done = t!("games.updates.completed", count = completed);
            panel.child(div().px(px(18.)).py(px(6.)).text_size(text::SMALL).text_color(tokens.success).child(done))
        })
        .when_some(warning.filter(|_| !checking), |panel, warning| {
            panel.child(div().px(px(18.)).py(px(6.)).text_size(text::SMALL).text_color(tokens.warning).child(warning))
        })
        .child(
            div()
                .mt(px(4.))
                .p(px(10.))
                .flex()
                .items_center()
                .border_t_1()
                .border_color(tokens.line)
                .child(
                    Button::new("page", t!("settings.game.pathAndUpdate")).ghost().small().trailing(Lucide::ChevronRight).on_click(
                        |_, window, cx| {
                            close_popup(window, cx);
                            updates::open_details(None, cx);
                        },
                    ),
                )
                .child(div().flex_1())
                .when(!all.is_empty(), |foot| {
                    let label = t!("games.updates.updateAll", count = all.len());
                    foot.child(
                        Button::new("all", label).primary().small().disabled(busy).on_click(move |_, _, cx| updates::update(all.clone(), cx)),
                    )
                }),
        )
}

fn row(item: &UpdateItem, busy: bool, working: bool, failure: Option<SharedString>, tokens: &Tokens) -> impl IntoElement + use<> {
    let variant = item.variant.map(|variant| match variant {
        Variant::Official => t!("settings.mi.fork.kinds.official"),
        Variant::Fork => t!("settings.mi.fork.kinds.fork"),
    });
    let label: Vec<String> =
        [Some(item.name.clone()), item.backend.map(str::to_owned), variant].into_iter().flatten().collect();
    let label = label.join(" · ");
    let version = |version: &Option<String>| version.clone().filter(|text| !text.is_empty()).unwrap_or_else(|| "—".into());
    let (id, details) = (item.id.clone(), item.id.clone());
    let action = match item.source {
        UpdateSource::Client => t!("games.updates.openOfficial"),
        _ => t!("settings.mi.update"),
    };
    let updatable = item.updatable || item.source == UpdateSource::Client;
    div()
        .id(SharedString::from(item.id.clone()))
        .group("update")
        .flex()
        .flex_col()
        .px(px(10.))
        .py(px(8.))
        .rounded(radius::CARD)
        .cursor_pointer()
        .hover(|style| style.bg(tokens.hover))
        .tooltip(tooltip(t!("games.updates.details", name = label)))
        .on_click(move |_, window, cx| {
            close_popup(window, cx);
            updates::open_details(Some(&details), cx);
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().truncate().child(label))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(text::SMALL)
                                .text_color(tokens.fg3)
                                .child(version(&item.installed))
                                .child(icon(Lucide::ArrowRight, px(12.), tokens.fg3))
                                .child(div().text_color(tokens.info).child(version(&item.latest))),
                        ),
                )
                .when(updatable, |line| {
                    line.child(Button::new("update", action).small().loading(working).disabled(busy).on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        updates::update(vec![id.clone()], cx);
                    }))
                }),
        )
        .children(failure.map(|failure| div().pt(px(4.)).text_size(text::SMALL).text_color(tokens.danger).child(failure)))
}
