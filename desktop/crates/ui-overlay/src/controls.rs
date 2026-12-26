//! What the loaded Mods offer themselves: the buttons, sliders and keys of their menus, used
//! without leaving this window. The game is asked when the page opens and after each use.

use qaqr_core::{
    api::overlay::{self as api, ControlGroup, ControlItem, ControlKind, ControlUse, KeyTrigger, ModControls, UseKind},
    task,
};
use qaqr_ui::prelude::*;

use crate::{
    chrome::{self, BUTTON, DOCK},
    say,
    state::{OverlayState, StateEvent},
};

pub struct ControlsPage {
    state: Entity<OverlayState>,
    controls: Option<ModControls>,
    error: Option<SharedString>,
    /// The control that was used last, while the game answers.
    using: Option<(usize, usize)>,
    reading: Option<Task<()>>,
}

impl ControlsPage {
    pub fn new(state: Entity<OverlayState>, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&state, |this, _, event: &StateEvent, cx| match event {
            // What is listed belongs to scripts that may be reloaded meanwhile.
            StateEvent::Hidden => (this.controls, this.error) = (None, None),
            StateEvent::Reloaded => this.read(cx),
            _ => {}
        })
        .detach();
        Self { state, controls: None, error: None, using: None, reading: None }
    }

    /// Asks the game again. What was listed stays meanwhile.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        self.reading = Some(cx.spawn(async move |this, cx| {
            let result = task::attempt(api::get_mod_controls).await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                match result {
                    Ok(controls) => (this.controls, this.error) = (Some(controls), None),
                    Err(error) => (this.controls, this.error) = (None, Some(error.to_string().into())),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn refresh(&self, label: String, cx: &mut Context<Self>) -> Button {
        Button::new("controls-again", label)
            .icon(Lucide::RotateCw)
            .loading(self.reading.is_some())
            .on_click(cx.listener(|this, _, _, cx| this.read(cx)))
    }

    fn apply(&mut self, place: (usize, usize), action: ControlUse, window: &mut Window, cx: &mut Context<Self>) {
        if self.using.is_some() {
            return;
        }
        self.using = Some(place);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = task::attempt(move || api::use_mod_control(&action)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.using = None;
                match result {
                    Ok(used) => {
                        this.controls = Some(used.controls);
                        match used.refused {
                            Some(reason) => say::note(reason, window, cx),
                            None => say::done(t!("overlay.controls.applied"), window, cx),
                        }
                    }
                    Err(error) => {
                        this.controls = None;
                        this.error = Some(error.to_string().into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn group(&self, index: usize, group: &ControlGroup, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let rows: Vec<_> =
            group.items.iter().enumerate().map(|(item, control)| self.item((index, item), control, cx)).collect();
        SettingGroup::new(group.title.clone()).children(rows)
    }

    fn item(&self, place: (usize, usize), item: &ControlItem, cx: &mut Context<Self>) -> AnyElement {
        let is_waiting = self.using == Some(place);
        let is_off = !item.enabled || self.using.is_some();
        let id = |name: &'static str| ElementId::Name(format!("{name}-{}-{}", place.0, place.1).into());
        let run = |how: UseKind| {
            let action = item.using(how);
            cx.listener(move |this, _: &ClickEvent, window, cx| this.apply(place, action.clone(), window, cx))
        };
        let row = SettingRow::new(id("row"), item.label.clone()).disabled(!item.enabled);
        match &item.kind {
            ControlKind::Key { chords, trigger, steps, current, on, back } => {
                let state = match (trigger, current.zip(*steps), on) {
                    (KeyTrigger::Cycle, Some((current, steps)), _) => {
                        Some(t!("overlay.controls.step", current = current + 1, steps = steps))
                    }
                    (KeyTrigger::Toggle, _, Some(true)) => Some(t!("overlay.controls.on")),
                    (KeyTrigger::Toggle, _, Some(false)) => Some(t!("overlay.controls.off")),
                    _ => None,
                };
                let hint = std::iter::once(chords.join(" / ").to_uppercase()).chain(state).filter(|text| !text.is_empty());
                let row = row.description(hint.collect::<Vec<_>>().join(" · "));
                let row = if *back {
                    row.control(
                        IconButton::new(id("back"), Lucide::ChevronLeft, t!("overlay.controls.previous"))
                            .size(BUTTON)
                            .filled()
                            .disabled(is_off)
                            .on_click(run(UseKind::Back)),
                    )
                } else {
                    row
                };
                row.control(
                    Button::new(id("press"), t!("overlay.controls.press"))
                        .disabled(is_off && !is_waiting)
                        .loading(is_waiting)
                        .on_click(run(UseKind::Press)),
                )
                .into_any_element()
            }
            ControlKind::Button { detail, primary, secondary, selected } => {
                let hint = [item.menu.clone().unwrap_or_default(), detail.clone()];
                let hint = hint.into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" · ");
                let mut row = if hint.is_empty() { row } else { row.description(hint) };
                if *secondary {
                    row = row.control(
                        Button::new(id("secondary"), t!("overlay.controls.secondary"))
                            .ghost()
                            .disabled(is_off)
                            .on_click(run(UseKind::Secondary)),
                    );
                }
                if *primary {
                    let is_selected = *selected == Some(true);
                    let label = if is_selected { t!("overlay.controls.selected") } else { t!("overlay.controls.use") };
                    row = row.control(
                        Button::new(id("use"), label)
                            .when(is_selected, |button| button.icon(Lucide::Check))
                            .disabled(is_off && !is_waiting)
                            .loading(is_waiting)
                            .on_click(run(UseKind::Press)),
                    );
                }
                row.into_any_element()
            }
            ControlKind::Slider { value, min, max, step } => {
                let target = item.clone();
                let step = step.unwrap_or(if max > min { (max - min) / 100. } else { 1. });
                let row = match &item.menu {
                    Some(menu) => row.description(menu.clone()),
                    None => row,
                };
                row.stacked()
                    .control(
                        // The game takes one value a frame, so it gets the one the drag ends on.
                        Slider::new(id("slider"), *value)
                            .range(*min, *max)
                            .step(step)
                            .format(value_text)
                            .disabled(is_off && !is_waiting)
                            .on_commit(cx.listener(move |this, value: &f64, window, cx| {
                                this.apply(place, target.using(UseKind::Set(*value)), window, cx);
                            })),
                    )
                    .into_any_element()
            }
            ControlKind::Animation { active, paused, speed, group } => {
                let (verb, action) = match (active, paused) {
                    (false, _) => (t!("desktop.overlay.animation.start"), UseKind::Play),
                    (true, true) => (t!("desktop.overlay.animation.resume"), UseKind::Play),
                    (true, false) => (t!("desktop.overlay.animation.pause"), UseKind::Pause),
                };
                let hint = if group.is_empty() {
                    t!("desktop.overlay.animation.speed")
                } else {
                    t!("desktop.overlay.animation.group", group = group)
                };
                let target = item.clone();
                row.description(hint)
                    .control(
                        NumberField::new(id("speed"), *speed)
                            .range(0.1, 4.)
                            .step(0.1)
                            .disabled(is_off)
                            .on_commit(cx.listener(move |this, value: &f64, window, cx| {
                                this.apply(place, target.using(UseKind::Set(*value)), window, cx);
                            })),
                    )
                    .control(Button::new(id("play"), verb).loading(is_waiting).disabled(is_off).on_click(run(action)))
                    .into_any_element()
            }
            ControlKind::Number { value, min, max, step } => {
                let target = item.clone();
                row.control(
                    NumberField::new(id("number"), *value)
                        .range(min.unwrap_or(f64::NEG_INFINITY), max.unwrap_or(f64::INFINITY))
                        .step(step.unwrap_or(1.))
                        .disabled(is_off && !is_waiting)
                        .on_commit(cx.listener(move |this, value: &f64, window, cx| {
                            this.apply(place, target.using(UseKind::Set(*value)), window, cx);
                        })),
                )
                .into_any_element()
            }
        }
    }
}

fn value_text(value: f64) -> String {
    if value.fract() == 0. { format!("{value:.0}") } else { format!("{value:.2}") }
}

impl Render for ControlsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.controls.is_none() && self.error.is_none() && self.reading.is_none() && self.state.read(cx).is_visible() {
            self.read(cx);
        }
        let tokens = cx.tokens().clone();
        let body = match (&self.controls, &self.error) {
            (Some(controls), _) if controls.groups.is_empty() => {
                EmptyState::new(Lucide::SlidersHorizontal, t!("overlay.controls.empty")).into_any_element()
            }
            (Some(controls), _) => {
                let hidden = controls.hidden.then(|| t!("overlay.controls.hiddenNote"));
                let notes = hidden.into_iter().chain(controls.notes.iter().cloned());
                let notes: Vec<_> = notes.map(|note| Notice::new(Tone::Info, note)).collect();
                let groups: Vec<_> = controls.groups.iter().enumerate().map(|(index, group)| self.group(index, group, cx)).collect();
                let refresh = div().flex().justify_center().child(self.refresh(t!("overlay.controls.refresh"), cx));
                div().flex().flex_col().gap(px(16.)).children(notes).children(groups).child(refresh).into_any_element()
            }
            // Usually the game does not run, which is no fault.
            (None, Some(error)) => EmptyState::new(Lucide::Gamepad2, error.clone())
                .action(self.refresh(t!("common.actions.retry"), cx))
                .into_any_element(),
            (None, None) => div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .children((0..6).map(|_| Skeleton::new().height(px(52.)).corner(radius::CARD)))
                .into_any_element(),
        };
        let mark = icon(Lucide::SlidersHorizontal, px(22.), tokens.accent_text);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(chrome::header(mark, t!("overlay.controls.title").into(), "".into(), &self.state, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .text_color(tokens.fg)
                    .child(ScrollArea::new("controls").child(div().px(px(14.)).pt(px(4.)).pb(DOCK + px(14.)).child(body))),
            )
    }
}
