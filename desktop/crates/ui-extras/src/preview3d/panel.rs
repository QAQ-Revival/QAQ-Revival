//! Beside the stage: outfits, shapes, parts and textures of the model.

use qaqr_core::api::graphics::Scene;
use qaqr_ui::prelude::*;

use super::model::{Model, PartId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    Outfits,
    Shapes,
    Parts,
    Textures,
}

pub(super) fn render(
    model: &Entity<Model>,
    tab: Option<Tab>,
    choose: impl Fn(&Tab, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let tokens = cx.tokens().clone();
    let this = model.read(cx);
    let Some(shown) = &this.shown else { return div().into_any_element() };
    let scene = shown.mesh.scene().clone();
    let counts = [
        (Tab::Outfits, t!("mods.efmr3d.outfit"), shown.controls.switches.len()),
        (Tab::Shapes, t!("mods.efmr3d.shape"), shown.controls.shapes.len()),
        (Tab::Parts, t!("mods.efmr3d.mesh"), this.parts.total),
        (Tab::Textures, t!("mods.efmr3d.materials"), scene.textures.len()),
    ];
    let tab = tab
        .filter(|tab| counts.iter().any(|(known, _, count)| known == tab && *count > 0))
        .or_else(|| counts.iter().find(|(_, _, count)| *count > 0).map(|(tab, ..)| *tab))
        .unwrap_or(Tab::Parts);
    let mut tabs = Segmented::new("tab", tab).small();
    for (tab, label, count) in counts.into_iter().filter(|(_, _, count)| *count > 0) {
        tabs = tabs.option(tab, label).count(count.to_string());
    }
    let body = match tab {
        Tab::Outfits => outfits(model, this, &tokens),
        Tab::Shapes => shapes(model, this),
        Tab::Parts => parts(model, this, &scene, &tokens),
        Tab::Textures => textures(&scene, &tokens),
    };
    let triangles = t!("mods.efmr3d.faces", faces = thousands(this.parts.triangles));
    let visible = t!("mods.efmr3d.parts", visible = this.parts.visible, total = this.parts.total);
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .p(px(16.))
                .pb(px(12.))
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().text_size(text::LARGE).font_weight(FontWeight::SEMIBOLD).child(triangles))
                        .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(visible)),
                )
                .child(div().flex().child(tabs.on_change(choose))),
        )
        .child(
            div().flex_1().min_h_0().child(
                ScrollArea::new(("panel", tab as usize)).child(div().px(px(8.)).pb(px(12.)).flex().flex_col().child(body)),
            ),
        )
        .child(footer(model, this, tab, &tokens))
        .into_any_element()
}

/// A row that fills the panel, a little wider than its text so that hovering shows its shape.
fn row(id: impl Into<ElementId>, tokens: &Tokens) -> Stateful<Div> {
    let hover = tokens.hover;
    div()
        .id(id)
        .min_h(px(36.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(radius::CONTROL)
        .hover(move |style| style.bg(hover))
}

fn name(text: impl Into<SharedString>) -> Div {
    div().flex_1().min_w_0().truncate().child(text.into())
}

fn outfits(model: &Entity<Model>, this: &Model, tokens: &Tokens) -> AnyElement {
    let Some(shown) = &this.shown else { return div().into_any_element() };
    let rows = shown.controls.switches.iter().map(|switch| {
        let value = this.value(&switch.id);
        let set = {
            let (model, id) = (model.clone(), switch.id.clone());
            move |value: i32, cx: &mut App| model.update(cx, |model, cx| model.set_choice(id.clone(), value, cx))
        };
        let control = if switch.options.len() == 2 {
            Switch::new("value", value != 0)
                .small()
                .disabled(this.comparing)
                .on_change(move |on, _, cx| set(i32::from(*on), cx))
                .into_any_element()
        } else if switch.options.len() <= 5 {
            let mut choice = Segmented::new("value", value).small();
            for option in &switch.options {
                choice = choice.option(*option, option.to_string()).disabled(this.comparing);
            }
            choice.on_change(move |option, _, cx| set(*option, cx)).into_any_element()
        } else {
            let mut choice = Select::new("value", value).small().width(px(76.)).locked(this.comparing);
            for option in &switch.options {
                choice = choice.option(*option, option.to_string());
            }
            choice.on_change(move |option, _, cx| set(*option, cx)).into_any_element()
        };
        row(SharedString::from(switch.id.clone()), tokens)
            .tooltip(qaqr_ui::label::tooltip(switch.id.clone()))
            .child(name(switch.name.clone()))
            .child(control)
    });
    div().flex().flex_col().children(rows).into_any_element()
}

fn shapes(model: &Entity<Model>, this: &Model) -> AnyElement {
    let Some(shown) = &this.shown else { return div().into_any_element() };
    let rows = shown.controls.shapes.iter().map(|shape| {
        let (model, id) = (model.clone(), shape.id.clone());
        let (lo, hi) = shown.mesh.scene().shape_range(&id);
        div()
            .id(SharedString::from(shape.id.clone()))
            .px(px(8.))
            .py(px(6.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(name(shape.name.clone()))
            .child(
                Slider::new(SharedString::from(shape.id.clone()), f64::from(this.weight(&shape.id)))
                    .range(f64::from(lo), f64::from(hi))
                    .step(0.01)
                    .marks([0.])
                    .format(|value| format!("{:.0} %", value * 100.))
                    .disabled(this.comparing)
                    .on_change(move |value, _, cx| {
                        model.update(cx, |model, cx| model.set_weight(id.clone(), *value as f32, cx))
                    }),
            )
    });
    div().flex().flex_col().children(rows).into_any_element()
}

fn heading(text: impl Into<SharedString>, tokens: &Tokens) -> Div {
    div()
        .px(px(8.))
        .pt(px(12.))
        .pb(px(4.))
        .truncate()
        .text_size(text::SMALL)
        .text_color(tokens.fg3)
        .child(text.into())
}

/// The textures of a part, for its hint.
fn part_hint(scene: &Scene, (mesh, part): PartId) -> String {
    let part = &scene.meshes[mesh].parts[part];
    let maps = [part.diffuse, part.normal, part.cutout, part.mask].into_iter().flatten();
    let maps = maps.filter_map(|index| scene.textures.get(index)).map(|map| format!("{} · {}", map.name, map.label));
    std::iter::once(part.name.clone()).chain(maps).collect::<Vec<_>>().join("\n")
}

fn parts(model: &Entity<Model>, this: &Model, scene: &Scene, tokens: &Tokens) -> AnyElement {
    let groups = scene.meshes.iter().enumerate().map(|(mesh, item)| {
        let rows = item.parts.iter().enumerate().map(|(number, part)| {
            let id: PartId = (mesh, number);
            let (shown, enabled, alone) = (!this.is_hidden(id), this.is_enabled(id), this.solo == Some(id));
            let (toggle, look) = (model.clone(), model.clone());
            row(("part", mesh * 10_000 + number), tokens)
                .group("part")
                .tooltip(qaqr_ui::label::tooltip(part_hint(scene, id)))
                .child(
                    Checkbox::new("shown", shown)
                        .disabled(this.comparing || !enabled)
                        .on_change(move |_, _, cx| toggle.update(cx, |model, cx| model.toggle_part(id, cx))),
                )
                .child(name(part.name.clone()).text_color(if shown { tokens.fg } else { tokens.fg3 }))
                .child(
                    div()
                        .flex_none()
                        .text_size(text::TINY)
                        .text_color(tokens.fg3)
                        .child(thousands(part.triangles().into())),
                )
                .child(
                    IconButton::new("alone", Lucide::Eye, t!("mods.efmr3d.solo"))
                        .small()
                        .active(alone)
                        .disabled(this.comparing)
                        .on_click(move |_, _, cx| {
                            look.update(cx, |model, cx| model.look_at((!alone).then_some(id), cx));
                        }),
                )
        });
        let rows: Vec<_> = rows.collect();
        div().flex().flex_col().child(heading(item.name.clone(), tokens)).children(rows)
    });
    let groups: Vec<_> = groups.collect();
    div().flex().flex_col().children(groups).into_any_element()
}

/// What the parts use a texture for.
fn uses(scene: &Scene, texture: usize) -> String {
    let kinds = [
        (t!("desktop.preview3d.color"), scene.parts().any(|part| part.diffuse == Some(texture))),
        (t!("mods.efmr3d.normal"), scene.parts().any(|part| part.normal == Some(texture))),
        (t!("desktop.preview3d.cutout"), scene.parts().any(|part| part.cutout == Some(texture))),
        (t!("desktop.preview3d.mask"), scene.parts().any(|part| part.mask == Some(texture))),
    ];
    let used: Vec<_> = kinds.into_iter().filter(|(_, used)| *used).map(|(name, _)| name).collect();
    used.join(&t!("common.listSeparator"))
}

fn textures(scene: &Scene, tokens: &Tokens) -> AnyElement {
    let rows = scene.textures.iter().enumerate().map(|(index, texture)| {
        let size = format!("{} × {}", texture.width, texture.height);
        row(("texture", index), tokens)
            .py(px(6.))
            .tooltip(qaqr_ui::label::tooltip(texture.name.clone()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().truncate().child(texture.name.clone()))
                    .child(
                        div()
                            .truncate()
                            .text_size(text::SMALL)
                            .text_color(tokens.fg3)
                            .child(format!("{size} · {}", texture.label)),
                    ),
            )
            .child(div().flex_none().text_size(text::SMALL).text_color(tokens.fg2).child(uses(scene, index)))
    });
    let rows: Vec<_> = rows.collect();
    div().flex().flex_col().children(rows).into_any_element()
}

fn footer(model: &Entity<Model>, this: &Model, tab: Tab, tokens: &Tokens) -> impl IntoElement + use<> {
    let act = |act: fn(&mut Model, &mut Context<Model>)| {
        let model = model.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| model.update(cx, act)
    };
    let changed = this.is_changed();
    let warnings = this.warnings();
    let note = div().text_size(text::SMALL).text_color(tokens.fg3);
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(10.))
        .p(px(16.))
        .border_t_1()
        .border_color(tokens.line)
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(
                    Button::new("compare", t!(if this.comparing { "mods.efmr3d.back" } else { "mods.efmr3d.compare" }))
                        .small()
                        .icon(Lucide::ArrowLeftRight)
                        .disabled(!changed)
                        .on_click(act(|model, cx| model.set_comparing(!model.comparing, cx))),
                )
                .child(
                    Button::new("restore", t!("mods.efmr3d.restore"))
                        .small()
                        .icon(Lucide::RotateCcw)
                        .disabled(!changed)
                        .on_click(act(Model::restore)),
                )
                .when(tab == Tab::Parts, |buttons| {
                    buttons.child(
                        Button::new("all", t!("mods.efmr3d.all"))
                            .small()
                            .ghost()
                            .disabled(this.comparing)
                            .on_click(act(|model, cx| model.look_at(None, cx))),
                    )
                }),
        )
        .when(this.parts.unknown > 0, |footer| {
            footer.child(
                div()
                    .text_size(text::SMALL)
                    .text_color(tokens.warning)
                    .child(t!("mods.efmr3d.dynamic", n = this.parts.unknown)),
            )
        })
        .when(!warnings.is_empty(), |footer| {
            let count = t!("mods.efmr3d.warningCount", n = warnings.len());
            let lines = warnings.into_iter().map(|text| div().text_size(text::SMALL).text_color(tokens.fg2).child(text));
            footer.child(Disclosure::new("warnings", count).children(lines.take(12)))
        })
        .child(note.child(if this.scene().is_some_and(|scene| scene.has_fitting()) {
            t!("desktop.previewFitted")
        } else {
            t!("mods.efmr3d.static")
        }))
}

fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}
