//! The list of presets.

use qaqr_core::view::presets as view;
use qaqr_ui::prelude::*;

use super::{
    Load, Preset, character_count, create, mod_count,
    model::entries,
    name,
    page::{PresetsPage, Shown},
};

const ROW: Pixels = px(56.);

/// A row like the others for something that is not in the list.
struct Entry {
    id: &'static str,
    icon: Lucide,
    title: String,
    note: String,
    shown: Shown,
    in_use: bool,
}

impl PresetsPage {
    /// The characters with the most Mods of a preset, half on top of each other.
    fn faces(&self, preset: &Preset, ground: Hsla, cx: &App) -> impl IntoElement + use<> {
        let library = self.library.read(cx);
        let names = view::main_characters(preset, 3);
        let faces: Vec<_> = names
            .iter()
            .map(|name| library.character(name).and_then(|character| character.cover.clone()))
            .collect();
        let step = px(12.);
        div().relative().w(px(26.) + step * 2.).h(px(26.)).flex_none().children(faces.into_iter().enumerate().rev().map(
            move |(index, cover)| {
                let picture = cover.map(|cover| Picture::source(&cover)).unwrap_or_else(|| Picture::maybe(None::<&str>));
                div()
                    .absolute()
                    .left(step * index as f32)
                    .size(px(26.))
                    .p(px(1.5))
                    .rounded_full()
                    .bg(ground)
                    .child(picture.rounded(px(12.)).focus(0.5, 0.1))
            },
        ))
    }

    fn row(&self, preset: &Preset, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let id = SharedString::from(preset.id.clone());
        let shown = Shown::Preset(id.clone());
        let selected = self.shown == shown;
        let presets = self.presets.read(cx);
        let (active, applying) = (presets.active_id() == Some(&preset.id), presets.applying() == Some(&preset.id));
        // Only what differs from the loader in use is worth a mark.
        let loader = presets.primary().and_then(|primary| match &preset.primary_loader {
            Some(loader) if *loader == primary.id => None,
            Some(loader) => Some(Badge::new(loader.to_uppercase()).into_any_element()),
            None => Some(
                div()
                    .id("unbound")
                    .flex_none()
                    .child(icon(Lucide::CircleQuestionMark, px(16.), tokens.warning))
                    .tooltip(qaqr_ui::label::tooltip(t!("mods.presets.chooseLoader")))
                    .into_any_element(),
            ),
        });
        let note = stats(preset);
        let (open, menu_id) = (id.clone(), id.clone());
        div()
            .id(id.clone())
            .size_full()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(11.))
            .cursor_pointer()
            .when(selected, |row| row.bg(tokens.accent_soft))
            .when(!selected, |row| row.hover(|style| style.bg(tokens.hover)))
            .child(self.faces(preset, tokens.raised, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .truncate()
                            .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .text_color(if selected { tokens.accent_text } else { tokens.fg })
                            .child(name(preset)),
                    )
                    .child(div().truncate().text_size(text::SMALL).text_color(tokens.fg3).child(note)),
            )
            .children(loader)
            .when(applying, |row| row.child(Spinner::new().color(tokens.accent_text)))
            .when(active && !applying, |row| row.child(in_use(&tokens)))
            .context_menu(move |_, cx| {
                let apply = menu_id.clone();
                let first = Menu::new().item(
                    MenuItem::new(t!("common.actions.apply"))
                        .icon(Lucide::Check)
                        .on_click(move |_, window, cx| super::apply(&apply, window, cx)),
                );
                entries(first, &menu_id, cx)
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() == 2 {
                    super::apply(&open, window, cx);
                } else {
                    this.show(Shown::Preset(open.clone()), cx);
                }
            }))
    }

    fn entry(&self, entry: Entry, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let selected = self.shown == entry.shown;
        let shown = entry.shown;
        div()
            .id(entry.id)
            .h(ROW)
            .px(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .rounded(px(11.))
            .cursor_pointer()
            .when(selected, |row| row.bg(tokens.accent_soft))
            .when(!selected, |row| row.hover(|style| style.bg(tokens.hover)))
            .child(
                div()
                    .w(px(50.))
                    .flex()
                    .flex_none()
                    .justify_center()
                    .child(icon(entry.icon, px(18.), if selected { tokens.accent_text } else { tokens.fg3 })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .truncate()
                            .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .text_color(if selected { tokens.accent_text } else { tokens.fg })
                            .child(entry.title),
                    )
                    .child(div().truncate().text_size(text::SMALL).text_color(tokens.fg3).child(entry.note)),
            )
            .when(entry.in_use, |row| row.child(in_use(&tokens)))
            .on_click(cx.listener(move |this, _, _, cx| this.show(shown.clone(), cx)))
    }

    pub(super) fn render_list(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let presets = self.presets.read(cx);
        let own: Vec<_> = presets.all().iter().filter(|preset| !preset.is_built_in).map(|preset| preset.id.clone()).collect();
        let built_in = presets.all().iter().find(|preset| preset.is_built_in).cloned();
        let active = built_in.as_ref().is_some_and(|preset| presets.active_id() == Some(&preset.id));
        let state = presets.state().clone();
        let count = own.len();
        let now = self.now().map(|now| stats(now)).unwrap_or_default();
        let position = |shown: &Shown| match shown {
            Shown::Preset(id) => own.iter().position(|own| **own == **id),
            Shown::Current => None,
        };
        let selected = position(&self.shown);
        let current = Entry {
            id: "current",
            icon: Lucide::Activity,
            title: t!("desktop.presets.current"),
            note: now,
            shown: Shown::Current,
            in_use: false,
        };
        let current = self.entry(current, cx).into_any_element();
        let nothing = built_in.map(|preset| {
            let entry = Entry {
                id: "nothing",
                icon: Lucide::Ban,
                title: view::name(&preset),
                note: t!("settings.presets.noModHint"),
                shown: Shown::Preset(preset.id.into()),
                in_use: active,
            };
            self.entry(entry, cx).into_any_element()
        });
        let body = match state {
            Load::Failed(error) => div()
                .flex_1()
                .p(px(12.))
                .child(InlineError::new(error).on_retry(|_, cx| super::reload(cx)))
                .into_any_element(),
            Load::Loading => div()
                .flex_1()
                .px(px(16.))
                .flex()
                .flex_col()
                .gap(px(24.))
                .pt(px(20.))
                .children((0..3).map(|_| Skeleton::new()))
                .into_any_element(),
            Load::Ready if count == 0 => div()
                .flex_1()
                .p(px(16.))
                .child(
                    EmptyState::new(Lucide::Layers, t!("mods.presets.empty")).detail(t!("settings.presets.emptyHint")),
                )
                .into_any_element(),
            Load::Ready => {
                let ids = own.clone();
                let (keys, chosen, opened) = (own.clone(), own.clone(), own.clone());
                let list = VirtualList::new(
                    "presets",
                    &self.list,
                    count,
                    cx.processor(move |this, item: usize, _, cx| {
                        let preset = this.presets.read(cx).get(&ids[item]).cloned();
                        preset.map(|preset| this.row(&preset, cx).into_any_element()).unwrap_or_else(|| div().into_any_element())
                    }),
                )
                .item_height(ROW)
                .key(move |item, _, _| keys[item].clone())
                .current(selected)
                .on_select(cx.listener(move |this, item: &usize, _, cx| {
                    this.show(Shown::Preset(chosen[*item].clone().into()), cx);
                }))
                .on_open(move |item, window, cx| super::apply(&opened[*item], window, cx))
                .draggable(|item, _, _| Lift::one(item))
                .on_move(cx.listener(move |this, moved: &Moved, _, cx| {
                    let mut ids = own.clone();
                    moved.apply(&mut ids);
                    this.presets.update(cx, |presets, cx| presets.reorder(ids, cx));
                }));
                div().flex_1().min_h_0().child(list).into_any_element()
            }
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(56.))
                    .pl(px(16.))
                    .pr(px(10.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(theme::FONT_DISPLAY)
                            .text_size(text::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t!("navigation.presetSettings")),
                    )
                    .child(
                        IconButton::new("create", Lucide::Plus, t!("mods.presets.create"))
                            .on_click(|_, window, cx| create(window, cx)),
                    )
                    .child(
                        IconButton::new("more", Lucide::Ellipsis, t!("common.actions.more")).loading(self.busy).menu(
                            view_menu(cx, |_, _, cx| {
                                Menu::new()
                                    .item(
                                        MenuItem::new(t!("mods.presets.import"))
                                            .icon(Lucide::Download)
                                            .on_click(cx.listener(Self::import)),
                                    )
                                    .item(
                                        MenuItem::new(t!("mods.presets.export"))
                                            .icon(Lucide::Upload)
                                            .on_click(cx.listener(Self::export)),
                                    )
                            }),
                        ),
                    ),
            )
            .child(div().px(px(8.)).pb(px(8.)).flex_none().border_b_1().border_color(tokens.line).child(current))
            .child(body)
            .children(nothing.map(|entry| {
                div().p(px(8.)).flex_none().border_t_1().border_color(tokens.line).child(entry)
            }))
    }
}

fn stats(preset: &Preset) -> String {
    t!("settings.presets.stats", modCount = mod_count(preset), charCount = character_count(preset))
}

fn in_use(tokens: &Tokens) -> impl IntoElement + use<> {
    let color = tokens.accent_text;
    div()
        .id("in-use")
        .flex_none()
        .child(icon(Lucide::Check, px(16.), color))
        .tooltip(qaqr_ui::label::tooltip(t!("settings.presets.active")))
}
