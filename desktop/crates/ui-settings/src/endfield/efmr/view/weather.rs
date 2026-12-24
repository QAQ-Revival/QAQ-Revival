//! Water and snow on the squad.

use qaqr_core::api::endfield::{
    NativeOptions, OptionField, Snow, Water,
    efmr_weather::{snow, snow_values, water, water_values},
};
use qaqr_ui::prelude::*;

use super::super::state::Efmr;

fn text(key: &str) -> String {
    t!(format!("settings.efmr.options.weather.{key}"))
}

fn strength<P: 'static>(
    id: &'static str,
    value: f64,
    write: impl Fn(f64) -> Vec<(OptionField, String)> + 'static,
    efmr: &Entity<Efmr>,
    _: &Context<P>,
) -> SettingRow {
    let efmr = efmr.downgrade();
    let slider = Slider::new(SharedString::from(format!("{id}-strength")), value)
        .range(0.01, 1.)
        .step(0.01)
        .format(|value| format!("{:.0} %", value * 100.))
        .on_commit(move |value: &f64, _, cx| {
            let changes = write((*value * 100.).round() / 100.);
            let _ = efmr.update(cx, |efmr, cx| efmr.set_options(changes, cx));
        });
    SettingRow::new(SharedString::from(format!("{id}-strength")), text(&format!("{id}.strength")))
        .description(text(&format!("{id}.strengthHint")))
        .control(div().w(px(260.)).child(slider))
}

/// Nothing for a runtime that does not set the weather.
pub fn weather<P: 'static>(efmr: &Entity<Efmr>, options: &NativeOptions, cx: &Context<P>) -> Option<SettingGroup> {
    if !options.has(OptionField::SquadSnow) {
        return None;
    }
    let ((wet, water_strength), (white, snow_strength)) = (water(options), snow(options));
    let apply = |efmr: &Entity<Efmr>, changes: Vec<(OptionField, String)>, cx: &mut App| {
        efmr.update(cx, |efmr, cx| efmr.set_options(changes, cx));
    };
    let looks = Water::ALL
        .into_iter()
        .fold(Segmented::new("water", wet), |looks, look| looks.option(look, text(&format!("water.{}", look.name()))));
    let (state, own) = (efmr.clone(), options.clone());
    let water_row = SettingRow::new("water", text("water.title")).description(text("water.hint")).control(
        looks.on_change(move |look: &Water, _, cx| apply(&state, water_values(&own, *look, water_strength), cx)),
    );
    let layers = Snow::ALL
        .into_iter()
        .fold(Segmented::new("snow", white), |looks, look| looks.option(look, text(&format!("snow.{}", look.name()))));
    let state = efmr.clone();
    let snow_row = SettingRow::new("snow", text("snow.title"))
        .description(text("snow.hint"))
        .control(layers.on_change(move |look: &Snow, _, cx| apply(&state, snow_values(*look, snow_strength), cx)));
    let own = options.clone();
    let water_amount = matches!(wet, Water::Still | Water::Running)
        .then(|| strength("water", water_strength, move |value| water_values(&own, wet, value), efmr, cx));
    let snow_amount = matches!(white, Snow::Snow)
        .then(|| strength("snow", snow_strength, |value| snow_values(Snow::Snow, value), efmr, cx));
    Some(
        SettingGroup::new(t!("settings.efmr.options.groups.weather"))
            .description(t!("settings.efmr.options.weatherSummary"))
            .child(water_row)
            .children(water_amount)
            .child(snow_row)
            .children(snow_amount),
    )
}
