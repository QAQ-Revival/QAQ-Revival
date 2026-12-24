//! What can be done with a stage: the buttons on it and the menu of its model.

use qaqr_ui::prelude::*;

use super::model::{Look, Model};

/// Switches how the model is drawn.
fn look(
    model: &Entity<Model>,
    id: &'static str,
    icon: Lucide,
    label: String,
    active: bool,
    usable: bool,
    change: fn(&mut Look),
) -> IconButton {
    let model = model.clone();
    IconButton::new(id, icon, label)
        .small()
        .active(active && usable)
        .disabled(!usable)
        .on_click(move |_, _, cx| model.update(cx, |model, cx| model.set_look(change, cx)))
}

fn divider(tokens: &Tokens) -> Div {
    div().w(px(1.)).h(px(16.)).mx(px(4.)).flex_none().bg(tokens.line_strong)
}

/// The round plate at the foot of the stage over the whole window.
pub(super) fn toolbar(model: &Entity<Model>, cx: &App) -> impl IntoElement + use<> {
    let tokens = cx.tokens().clone();
    let this = model.read(cx);
    let Look { materials, normals, wire, perspective, grid } = this.look;
    let textured = !wire && this.scene().is_some_and(|scene| !scene.textures.is_empty());
    let has_normals = this.shown.as_ref().is_some_and(|shown| shown.has_normals);
    let act = |id: &'static str, icon, label: String, act: fn(&mut Model, &mut Context<Model>)| {
        let model = model.clone();
        IconButton::new(id, icon, label).small().on_click(move |_, _, cx| model.update(cx, act))
    };
    div()
        .occlude()
        .glass(&tokens, px(20.))
        .h(px(40.))
        .px(px(6.))
        .flex()
        .items_center()
        .gap(px(2.))
        .child(look(model, "materials", Lucide::Image, t!("mods.efmr3d.materials"), materials, textured, |look| {
            look.materials = !look.materials
        }))
        .when(has_normals, |bar| {
            let usable = textured && materials;
            bar.child(look(model, "normals", Lucide::Blend, t!("mods.efmr3d.normal"), normals, usable, |look| {
                look.normals = !look.normals
            }))
        })
        .child(look(model, "wire", Lucide::Grid3x3, t!("mods.efmr3d.wire"), wire, true, |look| look.wire = !look.wire))
        .child(divider(&tokens))
        .child(look(model, "perspective", Lucide::Cuboid, t!("desktop.preview3d.perspective"), perspective, true, |look| {
            look.perspective = !look.perspective
        }))
        .child(look(model, "ground", Lucide::Axis3d, t!("desktop.preview3d.ground"), grid, true, |look| {
            look.grid = !look.grid
        }))
        .child(divider(&tokens))
        .child(act("out", Lucide::Minus, t!("mods.efmr3d.out"), |model, cx| model.zoom(0.8, cx)))
        .child(act("in", Lucide::Plus, t!("mods.efmr3d.in"), |model, cx| model.zoom(1.25, cx)))
        .child(act("reset", Lucide::Focus, t!("mods.efmr3d.reset"), Model::reset_camera))
}

/// The choices of a small stage in one menu: the model, what it wears, and how it is drawn.
pub(super) fn menu(model: &Entity<Model>, cx: &App) -> Menu {
    let this = model.read(cx);
    let on = |act: Box<dyn Fn(&mut Model, &mut Context<Model>)>| {
        let model = model.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| model.update(cx, |model, cx| act(model, cx))
    };
    let mut menu = Menu::new();
    let (chosen, chosen_lod) = this.selected;
    if this.models.len() > 1 {
        menu = menu.heading(t!("mods.efmr3d.model"));
        for (index, item) in this.models.iter().enumerate() {
            let choose = on(Box::new(move |model, cx| model.choose(index, None, cx)));
            menu = menu.item(MenuItem::choice(item.name.clone(), index == chosen).on_click(choose));
        }
    }
    let lods = this.models.get(chosen).map(|model| model.lods.clone()).unwrap_or_default();
    if lods.len() > 1 {
        menu = menu.heading("LOD");
        for lod in lods {
            let choose = on(Box::new(move |model, cx| model.choose(chosen, Some(lod), cx)));
            menu = menu.item(MenuItem::choice(format!("LOD {lod}"), lod == chosen_lod).on_click(choose));
        }
    }
    let switches = this.shown.as_ref().map(|shown| shown.controls.switches.clone()).unwrap_or_default();
    if !switches.is_empty() {
        menu = menu.heading(t!("mods.efmr3d.outfit"));
    }
    for switch in switches {
        let value = this.value(&switch.id);
        let id = switch.id.clone();
        menu = menu.item(if switch.options.len() == 2 {
            let choose = on(Box::new(move |model, cx| model.set_choice(id.clone(), i32::from(value == 0), cx)));
            MenuItem::check(switch.name, value != 0).on_click(choose)
        } else {
            let model = model.clone();
            let trailing = value.to_string();
            MenuItem::new(switch.name).trailing(trailing).submenu(move |_, cx| {
                let value = model.read(cx).value(&id);
                Menu::new().items(switch.options.iter().map(|option| {
                    let (model, id, option) = (model.clone(), id.clone(), *option);
                    MenuItem::choice(option.to_string(), option == value).keep_open().on_click(move |_, _, cx| {
                        model.update(cx, |model, cx| model.set_choice(id.clone(), option, cx))
                    })
                }))
            })
        });
    }
    let look = this.look;
    let draw = |label: String, checked: bool, change: fn(&mut Look)| {
        MenuItem::check(label, checked).on_click(on(Box::new(move |model, cx| model.set_look(change, cx))))
    };
    menu.separator()
        .item(draw(t!("mods.efmr3d.materials"), look.materials, |look| look.materials = !look.materials))
        .item(draw(t!("mods.efmr3d.wire"), look.wire, |look| look.wire = !look.wire))
        .item(draw(t!("desktop.preview3d.perspective"), look.perspective, |look| look.perspective = !look.perspective))
        .separator()
        .item(
            MenuItem::new(t!("mods.efmr3d.reset"))
                .icon(Lucide::Focus)
                .on_click(on(Box::new(|model, cx| model.reset_camera(cx)))),
        )
        .item(
            MenuItem::new(t!("mods.efmr3d.restore"))
                .icon(Lucide::RotateCcw)
                .disabled(!this.is_changed())
                .on_click(on(Box::new(|model, cx| model.restore(cx)))),
        )
}
