//! The outline of the squad: one for all four, or an own one for a place.

use qaqr_core::api::endfield::{NativeOptions, OptionField};
use qaqr_ui::{prelude::*, theme::{parse_hex, to_hex}};

use super::{
    super::{keys_button, state::Efmr, switch_row},
    squad::{Outline, Squad},
};

const COLOR: OptionField = OptionField::OutlineColor;
const WIDTH: OptionField = OptionField::OutlineWidth;
/// The width the game draws in its photo mode.
const GAME_WIDTH: f64 = 0.06;

fn text(key: &str) -> String {
    t!(format!("settings.efmr.options.{key}"))
}

/// The group with the picture. It keeps which place is being set.
pub struct OutlineGroup {
    efmr: Entity<Efmr>,
    /// A place from 1 to 4, or nothing for the whole squad.
    slot: Option<usize>,
    /// The value under the slider while it moves, for the picture.
    moving: Option<f64>,
}

impl OutlineGroup {
    pub fn new(efmr: Entity<Efmr>, cx: &mut Context<Self>) -> Self {
        cx.observe(&efmr, |_, _, cx| cx.notify()).detach();
        Self { efmr, slot: None, moving: None }
    }

    fn set(&mut self, field: OptionField, value: String, cx: &mut Context<Self>) {
        self.moving = None;
        self.efmr.update(cx, |efmr, cx| efmr.set_option(field, value, cx));
        cx.notify();
    }

    /// The field of the place being set, or the one of the squad.
    fn field(&self, base: OptionField) -> OptionField {
        self.slot.and_then(|slot| OptionField::outline_slot(base, slot)).unwrap_or(base)
    }

    fn outline(&self, options: &NativeOptions, slot: usize) -> Option<Outline> {
        let own = |base| {
            OptionField::outline_slot(base, slot).and_then(|field| options.get(field)).filter(|value| *value != "inherit")
        };
        let color = own(COLOR).or_else(|| options.get(COLOR))?;
        let width: f64 = own(WIDTH).or_else(|| options.get(WIDTH))?.parse().ok()?;
        // The slider moves the figures it is about.
        let moved = match self.slot {
            Some(current) => current == slot,
            None => own(WIDTH).is_none(),
        };
        Some(Outline {
            color: parse_hex(&format!("#{color}"))?,
            width: self.moving.filter(|_| moved).unwrap_or(width),
            own: own(COLOR).is_some() || own(WIDTH).is_some(),
        })
    }

    /// Whether a place takes the squad's value or one of its own.
    fn source(&self, base: OptionField, options: &NativeOptions, cx: &mut Context<Self>) -> Option<Segmented<bool>> {
        self.slot?;
        let field = self.field(base);
        let own = options.get(field).is_some_and(|value| value != "inherit");
        let shared = options.get(base).unwrap_or_default().to_owned();
        let choose = move |group: &mut Self, own: &bool, _: &mut Window, cx: &mut Context<Self>| {
            group.set(field, if *own { shared.clone() } else { "inherit".into() }, cx);
        };
        Some(
            Segmented::new(SharedString::from(format!("{}-source", field.name())), own)
                .small()
                .option(false, text("inherit"))
                .option(true, text("slotCustom"))
                .on_change(cx.listener(choose)),
        )
    }

    fn color_row(&self, options: &NativeOptions, cx: &mut Context<Self>) -> Option<SettingRow> {
        let field = self.field(COLOR);
        let shared = options.get(COLOR)?;
        let value = options.get(field).filter(|value| *value != "inherit");
        let color = parse_hex(&format!("#{}", value.unwrap_or(shared)))?;
        let editable = self.slot.is_none() || value.is_some();
        let commit = move |group: &mut Self, color: &Hsla, _: &mut Window, cx: &mut Context<Self>| {
            group.set(field, to_hex(*color).trim_start_matches('#').to_uppercase(), cx);
        };
        Some(
            SettingRow::new(field.name(), text(COLOR.name()))
                .description(text("hints.outline_color"))
                .control(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .children(self.source(COLOR, options, cx))
                        .child(ColorField::new(field.name(), color).disabled(!editable).on_commit(cx.listener(commit))),
                ),
        )
    }

    fn width_row(&self, options: &NativeOptions, cx: &mut Context<Self>) -> Option<SettingRow> {
        let field = self.field(WIDTH);
        let shared: f64 = options.get(WIDTH)?.parse().ok()?;
        let value = options.get(field).and_then(|value| value.parse().ok());
        let editable = self.slot.is_none() || value.is_some();
        let slider = Slider::new(field.name(), value.unwrap_or(shared))
            .range(0.001, 1.)
            .step(0.001)
            .marks([GAME_WIDTH])
            .field()
            .disabled(!editable)
            .on_change(cx.listener(|group, width: &f64, _, cx| {
                group.moving = Some(*width);
                cx.notify();
            }))
            .on_commit(cx.listener(move |group, width: &f64, _, cx| {
                group.set(field, qaqr_core::support::js::number((*width * 1000.).round() / 1000.), cx);
            }));
        Some(
            SettingRow::new(field.name(), text(WIDTH.name())).description(text("hints.outline_width")).control(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .children(self.source(WIDTH, options, cx))
                    .child(div().w(px(260.)).child(slider)),
            ),
        )
    }
}

impl Render for OutlineGroup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let options = self.efmr.read(cx).read(cx).and_then(|status| status.options.clone()).unwrap_or_default();
        let on = options.is_on(OptionField::Outline);
        let slots = options.has(OptionField::OutlineColor1);
        let outlines = [1, 2, 3, 4].map(|slot| self.outline(&options, slot).filter(|_| on));
        let mut group = SettingGroup::new(text("groups.outline"));
        if options.has(OptionField::Shortcut(qaqr_core::api::endfield::Shortcut::OutlineKey)) {
            group = group.action(keys_button("framework"));
        }
        let mut squad = Squad::new(outlines).selected(self.slot.filter(|_| on && slots));
        if on && slots {
            let view = cx.weak_entity();
            squad = squad.on_pick(move |slot, _, cx| {
                let _ = view.update(cx, |group, cx| {
                    group.moving = None;
                    // A second click goes back to the whole squad.
                    group.slot = (group.slot != Some(slot)).then_some(slot);
                    cx.notify();
                });
            });
        }
        let places = (on && slots).then(|| {
            let squad = Segmented::new("outline-slot", self.slot).option(None, t!("desktop.efmr.wholeSquad"));
            (1..=4)
                .fold(squad, |places, slot| {
                    let own = outlines[slot - 1].is_some_and(|outline| outline.own);
                    places.option(Some(slot), if own { format!("{} •", text_slot(slot)) } else { text_slot(slot) })
                })
                .on_change(cx.listener(|group, slot: &Option<usize>, _, cx| {
                    group.moving = None;
                    group.slot = *slot;
                    cx.notify();
                }))
        });
        group
            .child(switch_row(&self.efmr, OptionField::Outline, &options, cx))
            .child(div().py(px(10.)).child(squad))
            .children(places.map(|places| {
                SettingRow::new("outline-slot", text("slotPosition")).description(text("slotHint")).control(places)
            }))
            .children(on.then(|| self.color_row(&options, cx)).flatten())
            .children(on.then(|| self.width_row(&options, cx)).flatten())
    }
}

fn text_slot(slot: usize) -> String {
    t!("settings.efmr.options.slot", slot = slot)
}
