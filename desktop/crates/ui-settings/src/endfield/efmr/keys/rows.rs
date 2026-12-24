//! One key: what it does, how it stands in the game, and the key itself.

use std::sync::Arc;

use qaqr_core::{
    api::endfield::{KeyRow, KeySubject},
    view::efmr_keys::{KeyList, chord_name},
};
use qaqr_ui::{label::Key, prelude::*};

use super::{KeysPage, text};

/// The chords of a key as caps, those of a controller after its name.
fn caps(row: &KeyRow, cx: &App) -> Div {
    let tokens = cx.tokens();
    let families = KeyList::controllers(row).map(|(family, keys)| {
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(text::TINY)
            .text_color(tokens.fg3)
            .child(family)
            .child(Key::new(keys))
    });
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap(px(8.))
        .children(row.layout.keyboard.iter().map(|chord| Key::new(chord_name(chord))))
        .children(families)
}

impl KeysPage {
    pub(super) fn row(&self, list: &Arc<KeyList>, index: usize, cx: &mut Context<Self>) -> SettingRow {
        let row = &list.keys.rows[index];
        let words = list.describe(row);
        let mut lines: Vec<String> = std::iter::once(words.hint).filter(|hint| !hint.is_empty()).collect();
        lines.extend(words.state);
        let mut element = SettingRow::new(SharedString::from(row.id.clone()), list.title(row).into_owned())
            .disabled(row.inactive.is_some() && row.edit.is_none());
        if let KeySubject::Mod { file: Some(file), .. } = &row.subject {
            lines.push(file.clone());
        }
        if !lines.is_empty() {
            element = element.description(lines.join(" · "));
        }
        let mut attention = words.attention;
        if attention.is_empty() && list.is_in_conflict(row) {
            attention.push(text("inConflict"));
        }
        if !attention.is_empty() {
            element = element.note(Tone::Warning, attention.join(" "));
        }
        match self.editor(list, row, cx) {
            Some(editor) => element.control(editor),
            None => element.control(caps(row, cx)),
        }
    }
}
