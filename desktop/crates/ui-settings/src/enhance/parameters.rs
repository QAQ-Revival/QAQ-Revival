//! The values of DLSS 5. A running game gets them while a slider moves.

use qaqr_core::api::graphics::dlss5::{Dlss5Parameter, Dlss5Values, PARAMETERS, ParameterInfo, ParameterKind};
use qaqr_ui::prelude::*;

use super::{EnhancePage, text};
use crate::outbox::send;

impl EnhancePage {
    fn put(&mut self, parameter: Dlss5Parameter, value: f64, cx: &mut Context<Self>) {
        send(self, [(parameter, value)], cx);
    }

    pub(super) fn reset_values(&mut self, cx: &mut Context<Self>) {
        send(self, PARAMETERS.map(|info| (info.parameter, info.fallback)), cx);
    }

    fn slider(&self, info: &'static ParameterInfo, value: f64, locked: bool, cx: &mut Context<Self>) -> Div {
        let ParameterKind::Range { min, max, step } = info.kind else { return div() };
        let percent = info.percent;
        // Percentages are typed as such.
        let shown = if percent { 100. } else { 1. };
        let live = self.is_live();
        let mut slider = Slider::new(SharedString::from(format!("{}-value", info.name)), value * shown)
            .range(min * shown, max * shown)
            .step(step * shown)
            .unit(if percent { "%" } else { "×" })
            .field()
            .disabled(locked)
            .on_commit(cx.listener(move |page, value: &f64, _, cx| page.put(info.parameter, *value / shown, cx)));
        if info.follow.is_none() {
            slider = slider.marks([info.fallback * shown]);
        }
        // Without a game nobody reads the steps in between.
        if live {
            slider = slider
                .on_change(cx.listener(move |page, value: &f64, _, cx| page.put(info.parameter, *value / shown, cx)));
        }
        div().w(px(280.)).child(slider)
    }

    fn control(&self, info: &'static ParameterInfo, values: &Dlss5Values, locked: bool, cx: &mut Context<Self>) -> Div {
        let (parameter, value) = (info.parameter, values.get(info.parameter));
        let line = || div().flex().flex_wrap().items_center().justify_end().gap(px(10.));
        match info.kind {
            ParameterKind::Toggle => {
                line().child(Switch::new(info.name, values.on(parameter)).disabled(locked).on_change(
                    cx.listener(move |page, on: &bool, _, cx| page.put(parameter, f64::from(u8::from(*on)), cx)),
                ))
            }
            ParameterKind::Choices(choices) => {
                let label = |index: usize, choice: f64| match info.named {
                    [] => format!("{:.0} %", choice * 100.),
                    named => named.get(index).map_or_else(
                        || format!("{choice:.0}"),
                        |name| text(&format!("parameters.{}.options.{name}", info.name)),
                    ),
                };
                let options =
                    choices.iter().enumerate().fold(Segmented::new(info.name, value), |options, (index, choice)| {
                        options.option(*choice, label(index, *choice)).disabled(locked)
                    });
                line().child(
                    options.on_change(cx.listener(move |page, value: &f64, _, cx| page.put(parameter, *value, cx))),
                )
            }
            ParameterKind::Range { .. } => {
                let Some(follow) = info.follow else { return line().child(self.slider(info, value, locked, cx)) };
                let own = value != follow;
                // An own value begins where the followed one is.
                let start = values.get(Dlss5Parameter::Structure);
                line().children(own.then(|| self.slider(info, value, locked, cx))).child(
                    Segmented::new(SharedString::from(format!("{}-source", info.name)), own)
                        .small()
                        .option(false, text("follows"))
                        .disabled(locked)
                        .option(true, text("own"))
                        .disabled(locked)
                        .on_change(cx.listener(move |page, own: &bool, _, cx| {
                            page.put(parameter, if *own { start } else { follow }, cx);
                        })),
                )
            }
        }
    }

    pub(super) fn parameters(&self, values: &Dlss5Values, locked: bool, cx: &mut Context<Self>) -> Vec<SettingRow> {
        PARAMETERS
            .iter()
            .filter(|info| self.all || info.basic)
            .map(|info| {
                SettingRow::new(info.name, text(&format!("parameters.{}.title", info.name)))
                    .when(info.name != "autoMask", |row| row.description(text(&format!("parameters.{}.hint", info.name))))
                    .control(self.control(info, values, locked, cx))
            })
            .collect()
    }
}
