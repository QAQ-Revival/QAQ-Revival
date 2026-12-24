//! Files dragged in from Explorer.

use std::{path::PathBuf, rc::Rc, sync::Arc};

use gpui_kit::{
    App, DragMoveEvent, ElementId, ExternalPaths, FontWeight, InteractiveElement, IntoElement, MouseMoveEvent,
    ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px,
};

use crate::{
    icon::{Lucide, icon},
    motion::{self, animate},
    surface::Surface,
    theme::{FONT_DISPLAY, ThemeExt, Tokens, radius, text},
};

/// What happens when files are released on a target.
#[derive(Clone)]
pub struct DropPlan {
    title: SharedString,
    detail: Option<SharedString>,
    icon: Lucide,
    refused: bool,
}

impl DropPlan {
    /// `title` says what will happen: 「导入 3 个 Mod 到洁尔佩塔」.
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), detail: None, icon: Lucide::Download, refused: false }
    }
    /// Nothing will happen, and why.
    pub fn refuse(reason: impl Into<SharedString>) -> Self {
        Self { icon: Lucide::Ban, refused: true, ..Self::new(reason) }
    }
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
    pub fn icon(mut self, icon: Lucide) -> Self {
        self.icon = icon;
        self
    }
}

type Plan = Rc<dyn Fn(&[PathBuf], &App) -> Option<DropPlan>>;
type Handler = Rc<dyn Fn(&[PathBuf], &mut Window, &mut App)>;

/// Covers its parent while files are dragged over it and says what releasing them does. Put it
/// last into a page or into the window; until then it is not there.
///
/// ```ignore
/// FileDrop::new("files").target(
///     |paths, _| Some(DropPlan::new(t!("import.drop", count = paths.len()))),
///     cx.listener(|this, paths: &[PathBuf], window, cx| this.import(paths, window, cx)),
/// )
/// ```
#[derive(IntoElement)]
pub struct FileDrop {
    id: ElementId,
    targets: Vec<(Plan, Handler)>,
}

impl FileDrop {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into(), targets: Vec::new() }
    }

    /// Adds a place to release files. With one, that is the whole area; several stand side by
    /// side. `plan` is asked once when files come in; `None` leaves the target out.
    pub fn target(
        mut self,
        plan: impl Fn(&[PathBuf], &App) -> Option<DropPlan> + 'static,
        on_drop: impl Fn(&[PathBuf], &mut Window, &mut App) + 'static,
    ) -> Self {
        self.targets.push((Rc::new(plan), Rc::new(on_drop)));
        self
    }
}

#[derive(Default)]
struct Incoming {
    paths: Vec<PathBuf>,
    plans: Vec<Option<DropPlan>>,
}

impl RenderOnce for FileDrop {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let named = |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let incoming = window.use_keyed_state(named("incoming"), cx, |_, _| Incoming::default());
        let shown: Vec<(usize, DropPlan)> = if cx.has_active_drag() {
            let plans = &incoming.read(cx).plans;
            plans.iter().enumerate().filter_map(|(index, plan)| Some((index, plan.clone()?))).collect()
        } else {
            Vec::new()
        };
        let visible = animate(named("shown"), if shown.is_empty() { 0. } else { 1. }, motion::QUICK, window, cx);
        let plans: Vec<Plan> = self.targets.iter().map(|target| target.0.clone()).collect();
        let handlers: Vec<Handler> = self.targets.into_iter().map(|target| target.1).collect();
        let (entered, left) = (incoming.clone(), incoming.clone());
        div()
            .id(self.id.clone())
            .absolute()
            .inset_0()
            .on_drag_move(move |event: &DragMoveEvent<ExternalPaths>, _, cx| {
                let MouseMoveEvent { position, .. } = event.event;
                let inside = event.bounds.contains(&position);
                let paths = if inside { event.drag(cx).paths().to_vec() } else { Vec::new() };
                if entered.read(cx).paths == paths {
                    return;
                }
                let plans = if inside { plans.iter().map(|plan| plan(&paths, cx)).collect() } else { Vec::new() };
                entered.update(cx, |incoming, cx| {
                    *incoming = Incoming { paths, plans };
                    cx.notify();
                });
            })
            .on_file_drop_exit(move |_, _, cx| {
                left.update(cx, |incoming, cx| {
                    *incoming = Incoming::default();
                    cx.notify();
                })
            })
            .when(!shown.is_empty(), |area| {
                area.occlude()
                    .p(px(16.))
                    .flex()
                    .gap(px(12.))
                    .rounded(radius::ISLAND)
                    .bg(tokens.scrim)
                    .opacity(visible)
                    .children(shown.into_iter().map(|(index, plan)| {
                        target(named("target"), index, plan, handlers[index].clone(), incoming.clone(), &tokens)
                    }))
            })
    }
}

fn target(
    id: ElementId,
    index: usize,
    plan: DropPlan,
    handler: Handler,
    incoming: gpui_kit::Entity<Incoming>,
    tokens: &Tokens,
) -> impl IntoElement {
    let color = if plan.refused { tokens.fg3 } else { tokens.accent };
    let (over, line) = (color.opacity(0.16), color.opacity(0.5));
    div()
        .id(ElementId::NamedChild(Arc::new(id), index.to_string().into()))
        .flex_1()
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(14.))
        .px(px(24.))
        .glass(tokens, radius::ISLAND)
        .border_2()
        .border_dashed()
        .border_color(line)
        .child(
            div()
                .size(px(64.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(color.opacity(0.14))
                .child(icon(plan.icon, px(28.), color)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .text_center()
                .child(
                    div()
                        .font_family(FONT_DISPLAY)
                        .text_size(text::TITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tokens.fg)
                        .child(plan.title),
                )
                .when_some(plan.detail, |label, detail| {
                    label.child(div().text_size(text::BODY).text_color(tokens.fg2).child(detail))
                }),
        )
        .when(!plan.refused, |target| {
            target.drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(over).border_color(color)).on_drop(
                move |paths: &ExternalPaths, window, cx| {
                    incoming.update(cx, |incoming, _| *incoming = Incoming::default());
                    handler(paths.paths(), window, cx)
                },
            )
        })
}
