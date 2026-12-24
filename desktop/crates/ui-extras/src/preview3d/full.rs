//! The preview over the whole window: the stage, and beside it everything that can be switched.

use qaqr_ui::{prelude::*, viewer::FullWindow};

use super::{
    PreviewTarget, covers,
    model::{Gesture, Model, Status},
    panel::{self, Tab},
    stage::{Stage, handle_key},
    tools,
};

struct FullView {
    model: Entity<Model>,
    gesture: Gesture,
    focus: FocusHandle,
    /// The user's choice; the first tab with something in it without one.
    tab: Option<Tab>,
    _changes: Subscription,
}

pub(super) fn open(model: Entity<Model>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| FullView {
        _changes: cx.observe(&model, |_, _, cx| cx.notify()),
        model,
        gesture: Gesture::default(),
        focus: cx.focus_handle(),
        tab: None,
    });
    let focus = view.read(cx).focus.clone();
    FullWindow::open(view, Some(focus), |_, _| {}, window, cx);
}

/// Shows a Mod in the whole window, with everything that can be switched on it.
pub fn open_full(target: PreviewTarget, window: &mut Window, cx: &mut App) {
    let model = cx.new(|cx| Model::new(target, cx));
    open(model, window, cx);
}

impl FullView {
    fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let model = self.model.read(cx);
        let (chosen, chosen_lod) = model.selected;
        let lods = model.models.get(chosen).map(|model| model.lods.clone()).unwrap_or_default();
        let busy = model.status == Status::Loading;
        let models = (model.models.len() > 1).then(|| {
            let mut select = Select::new("model", chosen).small().width(px(240.)).locked(busy);
            for (index, item) in model.models.iter().enumerate() {
                select = select.option(index, item.name.clone());
            }
            select.on_change(cx.listener(|this, index: &usize, _, cx| {
                this.model.update(cx, |model, cx| model.choose(*index, None, cx));
            }))
        });
        let levels = (lods.len() > 1).then(|| {
            let mut levels = Segmented::new("lod", chosen_lod).small();
            for lod in lods {
                levels = levels.option(lod, format!("LOD {lod}")).disabled(busy);
            }
            levels.on_change(cx.listener(move |this, lod: &i32, _, cx| {
                this.model.update(cx, |model, cx| model.choose(chosen, Some(*lod), cx));
            }))
        });
        let character = model.target().character.clone();
        div()
            .h(px(52.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .pl(px(12.))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .gap(px(10.))
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(theme::FONT_DISPLAY)
                            .text_size(text::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(model.target().title.clone()),
                    )
                    .child(Badge::new("3D")),
            )
            .children(models)
            .children(levels)
            .child(
                Button::new("covers", t!("mods.efmr3d.covers"))
                    .ghost()
                    .small()
                    .icon(Lucide::Images)
                    .on_click(move |_, window, cx| covers::open_covers(character.clone(), window, cx)),
            )
            .child(
                IconButton::new("close", Lucide::X, t!("common.actions.close"))
                    .on_click(|_, window, cx| window.defer(cx, FullWindow::close)),
            )
            .text_color(tokens.fg)
    }
}

impl Render for FullView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let bar = self.bar(cx).into_any_element();
        let corner = radius::ISLAND - px(1.);
        let stage = Stage { corner, takes_wheel: true, fill: 0.84 }.render(&self.model, &self.gesture, window, cx);
        let toolbar = tools::toolbar(&self.model, cx);
        let model = self.model.clone();
        let shown = self.model.read(cx).shown.is_some();
        let tab = self.tab;
        let choose = cx.listener(|this, tab: &Tab, _, cx| {
            this.tab = Some(*tab);
            cx.notify();
        });
        div()
            .id("model-window")
            .size_full()
            .flex()
            .flex_col()
            .font_family(theme::FONT)
            .text_size(text::BODY)
            .text_color(tokens.fg)
            .bg(tokens.bg)
            .track_focus(&self.focus)
            .on_key_down(move |event, _, cx| {
                if handle_key(event, &model, cx) {
                    cx.stop_propagation();
                }
            })
            .child(bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(px(8.))
                    .px(px(8.))
                    .pb(px(8.))
                    .child(
                        div().relative().flex_1().min_w_0().h_full().island(&tokens).child(stage).when(shown, |stage| {
                            stage
                                .child(
                                    div()
                                        .absolute()
                                        .top(px(14.))
                                        .left_0()
                                        .right_0()
                                        .text_center()
                                        .text_size(text::SMALL)
                                        .text_color(tokens.fg3)
                                        .child(t!("mods.efmr3d.gestures")),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(px(14.))
                                        .left_0()
                                        .right_0()
                                        .flex()
                                        .justify_center()
                                        .child(toolbar),
                                )
                        }),
                    )
                    .when(shown, |body| {
                        body.child(
                            div()
                                .w(px(308.))
                                .h_full()
                                .flex_none()
                                .island(&tokens)
                                .overflow_hidden()
                                .child(panel::render(&self.model, tab, choose, cx)),
                        )
                    }),
            )
    }
}
