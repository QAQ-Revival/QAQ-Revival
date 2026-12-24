//! Under which name and for which character each Mod is filed.

use gpui_kit::component::input::InputEvent;
use qaqr_core::api::imports::ImportMode;
use qaqr_ui::{label::tooltip, menu::close_popup, prelude::*};

use super::{
    flow::{Row, Section},
    sheet::{INSET, ImportSheet},
};
use crate::characters::{CharacterPick, CharacterPicker, Cover};

/// The name that is being typed.
pub(super) struct Naming {
    row: usize,
    text: Entity<InputState>,
    _events: Subscription,
}

const ROW: Pixels = px(54.);
/// The controls that say where a Mod goes stand below each other.
const PLACE: Pixels = px(188.);

impl ImportSheet {
    /// The rows by what they need: a character, nothing, or they cannot be imported.
    fn groups(&self, cx: &App) -> [usize; 3] {
        let mut groups = [0; 3];
        for row in &self.flow.read(cx).rows {
            groups[row.group] += 1;
        }
        groups
    }

    pub(super) fn confirm(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let groups = self.groups(cx);
        let count = self.flow.read(cx).rows.len();
        let headings = groups.iter().filter(|count| **count > 0).count() > 1;
        let sections: Vec<usize> = groups.into_iter().filter(|count| *count > 0).collect();
        VirtualList::new("rows", &self.list, count, cx.processor(Self::row))
            .item_height(ROW)
            .gap(px(2.))
            .padding(INSET)
            .when(headings, |list| {
                list.sections(sections, px(34.), move |section, _, cx| {
                    let filled = (0..3).filter(|group| groups[*group] > 0).nth(section).unwrap_or(0);
                    let text = [
                        t!("desktop.import.needsCharacter"),
                        t!("desktop.import.hasCharacter"),
                        t!("desktop.import.cannotImport"),
                    ];
                    let color = [cx.tokens().warning, cx.tokens().fg2, cx.tokens().danger];
                    div()
                        .h_full()
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .text_size(text::SMALL)
                        .text_color(color[filled])
                        .child(format!("{} · {}", text[filled], groups[filled]))
                })
            })
            .into_any_element()
    }

    fn change_row(&mut self, index: usize, change: impl FnOnce(&mut Row), cx: &mut Context<Self>) {
        self.flow.update(cx, |flow, cx| flow.change_row(index, change, cx));
    }

    fn row(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let flow = self.flow.read(cx);
        let Some(row) = flow.rows.get(index) else { return div().into_any_element() };
        let together = flow.together;
        let base = div().id("row").size_full().px(px(12.)).flex().items_center().gap(px(10.)).rounded(radius::CONTROL);
        if !row.is_ready() {
            let error = row.item.prepared.error.clone().unwrap_or_else(|| t!("common.errors.unknown"));
            return base
                .child(icon(Lucide::CircleX, px(16.), tokens.danger))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(row.item.name.clone()))
                        .child(div().truncate().text_size(text::TINY).text_color(tokens.danger).child(error.clone())),
                )
                .tooltip(tooltip(error))
                .into_any_element();
        }
        let selected = row.item.selected;
        let place = if row.is_managed() {
            let managed = row.item.prepared.managed.clone().unwrap_or_default();
            let (text, color) = match managed.error {
                Some(error) => (error, tokens.danger),
                None if managed.label.is_empty() => (t!("characters.import.recheckTarget"), tokens.fg2),
                None => (managed.label, tokens.fg2),
            };
            Some(note(text, color).into_any_element())
        } else if row.item.mode == ImportMode::Integrated {
            Some(note(t!("characters.import.overwriteCurrentMods"), tokens.warning).into_any_element())
        } else if together {
            None
        } else {
            Some(self.place(Some(index), cx).into_any_element())
        };
        let mode = self.mode_button(index, cx);
        base.group("row")
            .hover(|style| style.bg(tokens.hover))
            .context_menu(view_menu(cx, move |this, _, cx| this.row_menu(index, cx)))
            .child(Checkbox::new("check", selected).on_change(cx.listener(move |this, checked: &bool, _, cx| {
                let checked = *checked;
                this.change_row(index, |row| row.item.selected = checked, cx);
            })))
            .child(self.name(index, cx))
            .children(mode)
            .children(place)
            .into_any_element()
    }

    /// The name a Mod will have. A click edits it.
    fn name(&mut self, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let flow = self.flow.read(cx);
        let row = &flow.rows[index];
        let name = SharedString::from(row.item.mod_name.clone());
        let source = row.item.display_path.clone();
        let taken = row.free_name.clone();
        let fixed = row.is_managed() || row.item.mode != ImportMode::Single;
        let faded = !row.item.selected;
        let field = self.naming.as_ref().filter(|naming| naming.row == index && !fixed).map(|naming| naming.text.clone());
        let editing = field.is_some();
        div()
            .flex_1()
            .min_w_0()
            .when(faded, |name| name.opacity(0.5))
            .child(if let Some(field) = field {
                TextField::of(&field).small().into_any_element()
            } else {
                div()
                    .id("name")
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .when(!fixed, |line| {
                        line.cursor_text()
                            .tooltip(tooltip(t!("common.actions.rename")))
                            .on_click(cx.listener(move |this, _, window, cx| this.edit_name(index, window, cx)))
                    })
                    .child(div().min_w_0().truncate().child(name.clone()))
                    .when(!fixed, |line| {
                        line.child(
                            div()
                                .flex_none()
                                .opacity(0.)
                                .group_hover("row", |style| style.opacity(1.))
                                .child(icon(Lucide::Pencil, px(12.), tokens.fg3)),
                        )
                    })
                    .into_any_element()
            })
            .map(|label| {
                let line = div().truncate().text_size(text::TINY);
                match taken {
                    Some(free) => {
                        label.child(line.text_color(tokens.warning).child(t!("desktop.import.nameTaken", name = free)))
                    }
                    None if !editing && !source.is_empty() && source != name.as_ref() => {
                        label.child(line.text_color(tokens.fg3).child(source))
                    }
                    None => label,
                }
            })
    }

    fn edit_name(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.flow.read(cx).rows.get(row).map(|row| row.item.single_name.clone()) else { return };
        let text = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let events = cx.subscribe(&text, move |this, text, event: &InputEvent, cx| match event {
            InputEvent::Change => {
                let name = text.read(cx).value().to_string();
                this.change_row(
                    row,
                    |row| {
                        row.item.single_name.clone_from(&name);
                        row.item.mod_name = name;
                    },
                    cx,
                );
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => {
                this.naming = None;
                cx.notify();
            }
            InputEvent::Focus => {}
        });
        text.update(cx, |text, cx| text.focus(window, cx));
        self.naming = Some(Naming { row, text, _events: events });
        cx.notify();
    }

    /// How a source is installed, when what is in it leaves a choice.
    fn mode_button(&self, index: usize, cx: &mut Context<Self>) -> Option<Button> {
        let row = &self.flow.read(cx).rows[index];
        let open = !row.item.prepared.multi_mods.is_empty() || row.item.prepared.integrated.is_some();
        if row.is_managed() || !(open || row.item.mode != ImportMode::Single) {
            return None;
        }
        let label = match row.item.mode {
            ImportMode::Single => t!("desktop.import.oneMod"),
            ImportMode::Multiple => t!("characters.import.multipleMods"),
            ImportMode::Integrated => t!("characters.import.integratedPackage"),
        };
        Some(Button::new("mode", label).small().ghost().menu(view_menu(cx, move |this, _, cx| this.modes(index, cx))))
    }

    fn modes(&mut self, index: usize, cx: &mut Context<Self>) -> Menu {
        let Some(row) = self.flow.read(cx).rows.get(index) else { return Menu::new() };
        let current = row.item.mode;
        let count = row.item.prepared.multi_mods.len();
        let several = if count > 0 {
            t!("desktop.import.severalMods", count = count)
        } else {
            t!("characters.import.tryMultiple")
        };
        let names = row.item.prepared.multi_mods.iter().take(6).cloned().collect::<Vec<_>>();
        Menu::new().items(
            [
                (ImportMode::Single, t!("desktop.import.oneMod"), String::new()),
                (ImportMode::Multiple, several, names.join(&t!("common.listSeparator"))),
                (
                    ImportMode::Integrated,
                    t!("characters.import.integratedPackage"),
                    t!("characters.import.overwriteCurrentMods"),
                ),
            ]
            .map(|(mode, label, description)| {
                let item = MenuItem::choice(label, mode == current).on_click(cx.listener(move |this, _, _, cx| {
                    this.naming = None;
                    this.change_row(index, |row| row.item.set_mode(mode), cx);
                }));
                if description.is_empty() { item } else { item.description(description) }
            }),
        )
    }

    fn row_menu(&mut self, index: usize, cx: &mut Context<Self>) -> Menu {
        let Some(row) = self.flow.read(cx).rows.get(index) else { return Menu::new() };
        if row.is_managed() {
            return Menu::new();
        }
        let single = row.item.mode == ImportMode::Single;
        Menu::new()
            .item(MenuItem::new(t!("common.actions.rename")).icon(Lucide::Pencil).disabled(!single).on_click(cx.listener(
                move |this, _, window, cx| this.edit_name(index, window, cx),
            )))
            .item(MenuItem::new(t!("characters.import.installMode")).icon(Lucide::Layers).submenu({
                let build = view_menu(cx, move |this: &mut Self, _, cx| this.modes(index, cx));
                move |window, cx| build(window, cx)
            }))
    }

    /// The character and the outfit of one row, or of all of them.
    fn place(&mut self, index: Option<usize>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let flow = self.flow.read(cx);
        let row = match index {
            Some(index) => flow.rows.get(index),
            None => flow.rows.iter().find(|row| row.has_character()),
        };
        let Some(row) = row else { return div() };
        let name = row.item.character_name.clone();
        let unmatched = row.is_unmatched();
        let section = row.section.clone();
        let outfits = flow.sections.get(&name).cloned().unwrap_or_default();
        let library = self.library.read(cx);
        let character = library.character(&name);
        let cover = character.and_then(|character| character.cover.clone());
        let symbol = character.and_then(|character| library.symbol(character));
        let label = if unmatched { t!("characters.import.unmatchedGroup") } else { name.clone() };
        let choose = self.choose_character(index, cx);
        let id = |part: &'static str| ElementId::from((part, index.map_or(0, |index| index + 1)));
        div()
            .when(index.is_some(), |place| place.w(PLACE).flex_col().items_stretch())
            .when(index.is_none(), |place| place.items_center())
            .flex()
            .flex_none()
            .gap(px(2.))
            .child(
                Button::new(id("character"), label)
                    .small()
                    .when(index.is_some(), Button::wide)
                    .when(unmatched, |button| button.icon(Lucide::CircleQuestionMark).tone(Tone::Warning))
                    .when(!unmatched, |button| {
                        let portrait = Cover::new(&name, cover.as_ref()).symbol(symbol).rounded(px(6.)).letter(text::TINY);
                        button.picture(div().size(px(20.)).child(portrait))
                    })
                    .popover(choose),
            )
            .when(!outfits.is_empty(), |place| {
                let label = match &section {
                    Some(section) => section.name.to_string(),
                    None => t!("desktop.import.outfitByName"),
                };
                place.child(
                    Button::new(id("outfit"), label)
                        .small()
                        .ghost()
                        .when(index.is_some(), Button::wide)
                            .menu(view_menu(cx, move |this, _, cx| this.outfits(index, cx))),
                )
            })
    }

    /// The list of characters for a row, or for all chosen ones. Made when it is opened.
    fn picker(&mut self, index: Option<usize>, cx: &mut Context<Self>) -> Entity<CharacterPicker> {
        if let Some((_, picker)) = self.picker.as_ref().filter(|(row, _)| *row == index) {
            return picker.clone();
        }
        let sheet = cx.weak_entity();
        let options = CharacterPick { any_name: true, ..Default::default() };
        let on_pick = move |name: &SharedString, window: &mut Window, cx: &mut App| {
            close_popup(window, cx);
            let _ = sheet.update(cx, |sheet, cx| {
                sheet.picker = None;
                sheet.flow.update(cx, |flow, cx| flow.assign(index, name, cx));
            });
        };
        let picker = cx.new(|cx| CharacterPicker::new(options, on_pick, cx));
        self.picker = Some((index, picker.clone()));
        picker
    }

    /// Opens the list of characters below a button.
    fn choose_character(
        &self,
        index: Option<usize>,
        cx: &Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) -> Div + 'static {
        let sheet = cx.weak_entity();
        move |_, cx| {
            let picker = sheet.update(cx, |sheet, cx| sheet.picker(index, cx)).ok();
            div().w(px(280.)).h(px(380.)).children(picker)
        }
    }

    fn outfits(&mut self, index: Option<usize>, cx: &mut Context<Self>) -> Menu {
        let flow = self.flow.read(cx);
        let row = match index {
            Some(index) => flow.rows.get(index),
            None => flow.rows.iter().find(|row| row.has_character()),
        };
        let Some(row) = row else { return Menu::new() };
        let chosen = row.section.clone();
        let outfits = flow.sections.get(&row.item.character_name).cloned().unwrap_or_default();
        let entry = |label: SharedString, section: Option<Section>, cx: &mut Context<Self>| {
            MenuItem::choice(label, section == chosen).on_click(cx.listener(move |this, _, _, cx| {
                let section = section.clone();
                this.flow.update(cx, |flow, cx| flow.assign_section(index, section, cx));
            }))
        };
        let mut menu = Menu::new()
            .item(entry(t!("desktop.import.outfitByName").into(), None, cx).description(t!("desktop.import.outfitByNameHint")))
            .separator();
        for outfit in outfits.iter() {
            menu = menu.item(entry(outfit.name.clone(), Some(outfit.clone()), cx));
        }
        menu
    }

    /// One character for everything, or one for each. Stands over the rows.
    pub(super) fn target_bar(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let tokens = cx.tokens().clone();
        let flow = self.flow.read(cx);
        let together = flow.together;
        let filed = flow.rows.iter().filter(|row| row.has_character() && row.is_ready()).count();
        if filed == 0 || (!together && filed < 2) {
            return None;
        }
        let several = filed > 1;
        let place = together.then(|| self.place(None, cx).into_any_element());
        let choose = self.choose_character(None, cx);
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .when_some(place, |bar, place| {
                    bar.child(div().text_color(tokens.fg2).child(t!("desktop.import.putInto"))).child(place)
                })
                .when(!together, |bar| {
                    bar.child(Button::new("assign-all", t!("desktop.import.putChosenInto")).small().popover(choose))
                })
                .when(together && several, |bar| {
                    bar.child(
                        Button::new("separately", t!("desktop.import.separately")).small().ghost().on_click(cx.listener(
                            |this, _, _, cx| {
                                this.flow.update(cx, |flow, cx| {
                                    flow.together = false;
                                    cx.notify();
                                });
                            },
                        )),
                    )
                }),
        )
    }

    /// Those that will be filed under "other".
    pub(super) fn unmatched(&self, cx: &App) -> usize {
        self.flow.read(cx).chosen_rows().filter(|row| row.is_unmatched()).count()
    }
}

fn note(text: String, color: Hsla) -> impl IntoElement {
    div()
        .id("place")
        .w(PLACE)
        .flex_none()
        .truncate()
        .text_size(text::SMALL)
        .text_color(color)
        .child(text.clone())
        .tooltip(tooltip(text))
}
