//! Presets: one click switches the whole team.

use qaqr_core::{characters::images::ImageSource, view::presets as view};
use qaqr_ui::prelude::*;
use qaqr_ui_library::{
    library::LibraryExt as _,
    presets::{self, Load, Presets, PresetsEvent},
};

use crate::{
    characters::face,
    chrome::{self, BUTTON, DOCK},
    state::OverlayState,
};

/// Faces shown on a row.
const FACES: usize = 4;

pub struct PresetsPage {
    state: Entity<OverlayState>,
    presets: Entity<Presets>,
}

/// A row, taken out of the shared list.
struct Row {
    id: String,
    name: SharedString,
    note: SharedString,
    faces: Vec<(String, Option<ImageSource>)>,
    is_built_in: bool,
    is_active: bool,
    is_running: bool,
}

impl PresetsPage {
    pub fn new(state: Entity<OverlayState>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let presets = presets::shared(cx);
        cx.observe(&presets, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&presets, |_, _, event: &PresetsEvent, cx| {
            if matches!(event, PresetsEvent::Applied { .. }) {
                cx.library().update(cx, |library, cx| library.reload(cx));
            }
        })
        .detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self { state, presets }
    }

    fn rows(&self, cx: &mut App) -> Vec<Row> {
        let library = cx.library();
        let (presets, library) = (self.presets.read(cx), library.read(cx));
        let row = |preset: &qaqr_core::api::presets::Preset| {
            let names = if preset.is_built_in { Vec::new() } else { view::main_characters(preset, FACES) };
            let covers = names.into_iter().map(|name| {
                let cover = library.character(&name).and_then(|item| item.cover.clone());
                (name, cover)
            });
            let counts = t!(
                "desktop.overlay.presetCounts",
                characters = presets::character_count(preset),
                mods = presets::mod_count(preset)
            );
            Row {
                id: preset.id.clone(),
                name: presets::name(preset),
                note: if preset.is_built_in { t!("desktop.overlay.presetNone") } else { counts }.into(),
                faces: covers.collect(),
                is_built_in: preset.is_built_in,
                is_active: presets.active_id() == Some(&preset.id),
                is_running: presets.applying() == Some(&preset.id),
            }
        };
        presets.all().iter().map(row).collect()
    }

    fn row(&self, row: Row, is_busy: bool, tokens: &Tokens) -> impl IntoElement + use<> {
        let apply = row.id.clone();
        let menu = row.id.clone();
        let mark = match (row.is_active, row.is_built_in) {
            (true, _) => (Lucide::CircleCheck, tokens.accent_text),
            (false, true) => (Lucide::Ban, tokens.fg2),
            (false, false) => (Lucide::Circle, tokens.fg2),
        };
        div()
            .id(ElementId::Name(row.id.clone().into()))
            .h(px(64.))
            .pl(px(12.))
            .pr(px(6.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .rounded(radius::CARD)
            .bg(if row.is_active { tokens.accent_soft2 } else { tokens.control })
            .when(!is_busy, |place| place.cursor_pointer().hover(|style| style.bg(tokens.control_hover)))
            .when(is_busy && !row.is_running, |place| place.opacity(0.6))
            .child(if row.is_running {
                Spinner::new().color(tokens.accent_text).into_any_element()
            } else {
                icon(mark.0, px(20.), mark.1).into_any_element()
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(if row.is_active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .child(row.name.clone()),
                    )
                    .child(div().mt(px(2.)).truncate().text_size(text::SMALL).text_color(tokens.fg2).child(row.note)),
            )
            .child(div().flex().flex_none().children(row.faces.into_iter().enumerate().map(|(index, (name, cover))| {
                face(cover.as_ref(), &name, px(32.), px(16.), tokens)
                    .border_2()
                    .border_color(tokens.surface)
                    .when(index > 0, |face| face.ml(px(-10.)))
            })))
            .when(!row.is_built_in, |place| {
                place.child(
                    IconButton::new(ElementId::Name(format!("more-{}", row.id).into()), Lucide::Ellipsis, t!("common.actions.more"))
                        .size(BUTTON)
                        .menu(move |_, cx| presets::menu(&menu, cx)),
                )
            })
            .when(!is_busy, |place| place.on_click(move |_, window, cx| presets::apply(&apply, window, cx)))
    }
}

impl Render for PresetsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let rows = self.rows(cx);
        let presets = self.presets.read(cx);
        let is_busy = presets.applying().is_some();
        let body = match presets.state() {
            Load::Failed(error) if rows.is_empty() => {
                let presets = self.presets.clone();
                InlineError::new(error.clone())
                    .on_retry(move |_, cx| presets.update(cx, |presets, cx| presets.reload(cx)))
                    .into_any_element()
            }
            Load::Loading if rows.is_empty() => div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .children((0..5).map(|_| Skeleton::new().height(px(64.)).corner(radius::CARD)))
                .into_any_element(),
            _ => div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .children(rows.into_iter().map(|row| self.row(row, is_busy, &tokens)))
                .into_any_element(),
        };
        let mark = icon(Lucide::Layers, px(22.), tokens.accent_text);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(chrome::header(mark, t!("desktop.overlay.pages.presets").into(), "".into(), &self.state, cx))
            .child(
                div().flex_1().min_h_0().child(
                    ScrollArea::new("presets").child(
                        div().px(px(14.)).pt(px(4.)).pb(DOCK + px(14.)).flex().flex_col().gap(px(10.)).child(body).child(
                            Button::new("create", t!("desktop.overlay.presetCreate"))
                                .icon(Lucide::Plus)
                                .large()
                                .wide()
                                .on_click(|_, window, cx| presets::create(window, cx)),
                        ),
                    ),
                ),
            )
    }
}
