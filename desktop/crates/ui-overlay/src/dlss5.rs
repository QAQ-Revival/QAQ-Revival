//! DLSS 5 while playing: its switch and every value, applied to the running game at once.

use std::time::Duration;

use qaqr_core::{
    api::graphics::{
        self as api, Dlss5Panel, Dlss5Parameter, LiveState,
        dlss5::{Dlss5Values, PARAMETERS, ParameterInfo, ParameterKind},
    },
    task,
};
use qaqr_ui::prelude::*;

use crate::{
    chrome::{self, DOCK},
    say,
    state::OverlayState,
};

/// The key in the game can turn the switch while the page is open.
const POLL: Duration = Duration::from_secs(1);
/// A drag sends at most this often. Its last value always goes out.
const SEND_PAUSE: Duration = Duration::from_millis(100);

/// What the user changed and the game has not taken yet.
#[derive(Default)]
struct Queue {
    live: Option<bool>,
    values: Vec<(Dlss5Parameter, f64)>,
}

impl Queue {
    fn is_empty(&self) -> bool {
        self.live.is_none() && self.values.is_empty()
    }
    fn set(&mut self, parameter: Dlss5Parameter, value: f64) {
        self.values.retain(|(other, _)| *other != parameter);
        self.values.push((parameter, value));
    }
}

pub struct Dlss5Page {
    state: Entity<OverlayState>,
    panel: Option<Dlss5Panel>,
    error: Option<SharedString>,
    /// The values as the user sees them, ahead of the game's.
    values: Dlss5Values,
    queue: Queue,
    sending: Option<Task<()>>,
    _poll: Task<()>,
}

fn text(key: &str) -> String {
    qaqr_core::i18n::translate(&format!("settings.enhance.{key}"), &[])
}

impl Dlss5Page {
    pub fn new(state: Entity<OverlayState>, cx: &mut Context<Self>) -> Self {
        let poll = cx.spawn(async move |this, cx| {
            loop {
                let Ok(wanted) = this.read_with(cx, |this: &Self, cx| this.state.read(cx).is_visible()) else { break };
                if wanted {
                    let result = task::attempt(|| Ok(api::get_dlss5())).await;
                    let _ = this.update(cx, |this, cx| this.polled(result, cx));
                }
                cx.background_executor().timer(POLL).await;
            }
        });
        Self {
            state,
            panel: None,
            error: None,
            values: Dlss5Values::default(),
            queue: Queue::default(),
            sending: None,
            _poll: poll,
        }
    }

    fn polled(&mut self, result: anyhow::Result<Dlss5Panel>, cx: &mut Context<Self>) {
        // An answer from before a change that is under way would turn it back.
        if self.sending.is_some() {
            return;
        }
        match result {
            Ok(panel) if self.panel.as_ref() != Some(&panel) => self.receive(panel),
            Ok(_) => return,
            Err(error) if self.panel.is_none() => self.error = Some(error.to_string().into()),
            Err(_) => return,
        }
        cx.notify();
    }

    fn receive(&mut self, panel: Dlss5Panel) {
        if let Some(settings) = &panel.settings {
            self.values = settings.values;
        }
        self.error = None;
        self.panel = Some(panel);
    }

    fn set(&mut self, parameter: Dlss5Parameter, value: f64, window: &mut Window, cx: &mut Context<Self>) {
        self.values.set(parameter, value);
        self.queue.set(parameter, value);
        self.send(window, cx);
    }

    fn set_live(&mut self, live: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(state) = self.panel.as_mut().and_then(|panel| panel.live.as_mut()) {
            state.enabled = live;
        }
        self.queue.live = Some(live);
        self.send(window, cx);
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.values = Dlss5Values::default();
        self.queue.values = PARAMETERS.iter().map(|info| (info.parameter, info.fallback)).collect();
        self.send(window, cx);
    }

    /// One request at a time. What arrives meanwhile goes out together after it.
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if self.sending.is_some() {
            return;
        }
        self.sending = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                let queue = this.update(cx, |this, _| std::mem::take(&mut this.queue)).unwrap_or_default();
                if queue.is_empty() {
                    break;
                }
                let result = task::attempt(move || api::set_dlss5(queue.live, &queue.values)).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    match result {
                        Ok(panel) if this.queue.is_empty() => this.receive(panel),
                        Ok(_) => {}
                        Err(error) => {
                            this.queue = Queue::default();
                            say::failed(&error, window, cx);
                        }
                    }
                    cx.notify();
                });
                cx.background_executor().timer(SEND_PAUSE).await;
            }
            let _ = this.update(cx, |this, _| this.sending = None);
        }));
    }

    fn status(&self, live: Option<&LiveState>, hotkey: &str) -> String {
        let state = match live {
            None => return text("live.absent"),
            Some(live) if !live.reason.is_empty() => t!("settings.enhance.live.failed", detail = live.reason),
            Some(live) if !live.enabled => text("live.off"),
            Some(live) if !live.running => text("live.starting"),
            Some(live) if live.cost > 0. => t!("settings.enhance.live.cost", cost = format!("{:.1}", live.cost)),
            Some(_) => text("live.on"),
        };
        if hotkey.is_empty() { state } else { format!("{state} · {}", t!("settings.enhance.live.key", key = hotkey)) }
    }

    fn parameter(&self, info: &'static ParameterInfo, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let parameter = info.parameter;
        let value = self.values.get(parameter);
        let row = SettingRow::new(info.name, text(&format!("parameters.{}.title", info.name)))
            .description(text(&format!("parameters.{}.hint", info.name)));
        let set = cx.listener(move |this, value: &f64, window, cx| this.set(parameter, *value, window, cx));
        match info.kind {
            ParameterKind::Toggle => row.control(Switch::new(("switch", parameter as usize), value != 0.).on_change(
                cx.listener(move |this, on: &bool, window, cx| this.set(parameter, f64::from(u8::from(*on)), window, cx)),
            )),
            ParameterKind::Choices(choices) => {
                // The choice travels as a position: numbers with a fraction are no keys.
                let chosen = choices.iter().position(|choice| *choice == value).unwrap_or(usize::MAX);
                let mut segments = Segmented::new(("choice", parameter as usize), chosen);
                for (position, choice) in choices.iter().enumerate() {
                    segments = segments.option(position, choice_text(info, position, *choice));
                }
                row.stacked().control(segments.on_change(cx.listener(move |this, position: &usize, window, cx| {
                    this.set(parameter, choices[*position], window, cx);
                })))
            }
            ParameterKind::Range { min, max, step } => {
                let follows = info.follow == Some(value);
                let shown = if follows { self.values.get(Dlss5Parameter::Structure) } else { value };
                row.stacked().control(
                    Slider::new(("slider", parameter as usize), shown)
                        .range(min, max)
                        .step(step)
                        .format(move |value| if follows { text("follows") } else { value_text(info, value) })
                        .on_change(set),
                )
            }
        }
    }

    fn body(&self, panel: &Dlss5Panel, cx: &mut Context<Self>) -> AnyElement {
        if !panel.available {
            return EmptyState::new(Lucide::Sparkles, text("live.unavailable")).into_any_element();
        }
        let live = panel.live.as_ref();
        let head = SettingGroup::new("").child(
            SettingRow::new("live", text("live.title")).description(self.status(live, &panel.hotkey.label())).control(
                Switch::new("live-on", live.is_some_and(|live| live.enabled))
                    .disabled(live.is_none())
                    .on_change(cx.listener(|this, on: &bool, window, cx| this.set_live(*on, window, cx))),
            ),
        );
        let (basic, more): (Vec<_>, Vec<_>) = PARAMETERS.iter().partition(|info| info.basic);
        let basic: Vec<_> = basic.into_iter().map(|info| self.parameter(info, cx)).collect();
        let more: Vec<_> = more.into_iter().map(|info| self.parameter(info, cx)).collect();
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(head)
            .child(SettingGroup::new("").children(basic))
            .child(Disclosure::new("more", text("moreTitle")).detail(text("moreHint")).child(SettingGroup::new("").children(more)))
            .child(
                div().flex().child(
                    Button::new("reset", text("resetParameters"))
                        .ghost()
                        .icon(Lucide::RotateCcw)
                        .on_click(cx.listener(|this, _, window, cx| this.reset(window, cx))),
                ),
            )
            .into_any_element()
    }
}

fn value_text(info: &ParameterInfo, value: f64) -> String {
    if info.percent {
        return format!("{:.0}%", value * 100.);
    }
    let number = format!("{value:.2}");
    format!("{}×", number.trim_end_matches('0').trim_end_matches('.'))
}

/// The first choices have names, the others show their number.
fn choice_text(info: &ParameterInfo, position: usize, value: f64) -> String {
    match info.named.get(position) {
        Some(name) => text(&format!("parameters.{}.options.{name}", info.name)),
        None if info.named.is_empty() => value_text(info, value),
        None => format!("{value:.0}"),
    }
}

impl Render for Dlss5Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match (self.panel.clone(), &self.error) {
            (Some(panel), _) => self.body(&panel, cx),
            (None, Some(error)) => InlineError::new(error.clone()).into_any_element(),
            (None, None) => div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .children((0..5).map(|_| Skeleton::new().height(px(68.)).corner(radius::CARD)))
                .into_any_element(),
        };
        let mark = icon(Lucide::Sparkles, px(22.), cx.tokens().accent_text);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(chrome::header(mark, "DLSS 5".into(), "".into(), &self.state, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(ScrollArea::new("dlss5").child(div().px(px(14.)).pt(px(4.)).pb(DOCK + px(14.)).child(body))),
            )
    }
}
