//! The remembered variables of one script.

use qaqr_core::{api::presets::SavedState, view::dates};
use qaqr_ui::{label::tooltip, prelude::*};

/// Paths with more characters may not fit into the details of a Mod.
const LONG: usize = 28;

/// Names and values in two columns.
fn table(state: &SavedState, tokens: &Tokens) -> impl IntoElement + use<> {
    let line = || div().min_h(px(30.)).py(px(5.)).flex().items_start().gap(px(16.)).text_size(text::SMALL);
    let head = line()
        .text_color(tokens.fg3)
        .child(div().flex_1().min_w_0().child(t!("settings.persist.variable")))
        .child(div().flex_1().min_w_0().child(t!("settings.persist.savedValue")));
    let rows: Vec<_> = state
        .variables
        .iter()
        .map(|variable| {
            let value = match &variable.shared {
                Some(shared) => t!("settings.persist.layerValues", shared = shared, native = variable.value),
                None => variable.value.clone(),
            };
            line()
                .border_t_1()
                .border_color(tokens.line)
                .child(div().flex_1().min_w_0().text_color(tokens.fg2).child(variable.name.clone()))
                .child(div().flex_1().min_w_0().font_family(theme::FONT_MONO).child(value))
        })
        .collect();
    div().flex().flex_col().child(head).children(rows)
}

/// A line for a script that opens to its variables. A single one is open from the start.
pub(super) fn script(state: &SavedState, open: bool, trailing: Option<AnyElement>, tokens: &Tokens) -> impl IntoElement + use<> {
    let title = if state.ini_path.is_empty() { state.title.clone() } else { state.ini_path.clone() };
    let id = SharedString::from(state.id.clone());
    let changed = state.modified_at.map(|time| {
        let text = t!("settings.persist.updatedAt", value = dates::from_millis(time));
        div().pb(px(4.)).text_size(text::SMALL).text_color(tokens.fg3).child(text)
    });
    let mut line = Disclosure::new(id, title.clone())
        .detail(t!("settings.persist.variableCountSuffix", variablesCount = state.variables.len()));
    if open {
        line = line.initially_open();
    }
    if let Some(trailing) = trailing {
        line = line.trailing(trailing);
    }
    let body = div().pl(px(23.)).pb(px(10.)).flex().flex_col().children(changed).child(table(state, tokens));
    div()
        .id(SharedString::from(format!("script-{}", state.id)))
        .when(title.chars().count() > LONG, |script| script.tooltip(tooltip(title)))
        .child(line.child(body))
}
