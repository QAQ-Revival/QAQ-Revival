//! The appearance as a file to hand on. The wallpaper itself never travels, only how it is framed.

use qaqr_core::t;
use qaqr_ui::theme::{Appearance, Mode, PRESETS, parse_hex, to_hex};
use qaqr_ui::wallpaper::Wallpaper;
use serde_json::{Map, Value, json};

const FORMAT: &str = "qaqr-appearance";
const VERSION: u64 = 1;
const MAX_LENGTH: usize = 16 * 1024;
/// The framing: its name in the file and its limits.
const FRAMING: [(&str, f64, f64); 4] =
    [("focusX", 0., 100.), ("focusY", 0., 100.), ("overlay", 0., 0.8), ("blur", 0., 20.)];

pub(super) fn export(appearance: &Appearance, wallpaper: &Wallpaper) -> String {
    let values = [wallpaper.focus.0 * 100., wallpaper.focus.1 * 100., wallpaper.overlay, wallpaper.blur];
    let framing: Map<String, Value> = FRAMING
        .iter()
        .zip(values)
        .map(|((name, low, high), value)| {
            // Without the noise of the shorter type.
            let value = (f64::from(value) * 1000.).round() / 1000.;
            ((*name).to_owned(), json!(value.clamp(*low, *high)))
        })
        .collect();
    let file = json!({
        "format": FORMAT,
        "version": VERSION,
        "mode": appearance.mode.name(),
        "preset": appearance.preset,
        "accent": appearance.accent.map(to_hex),
        "wallpaper": framing,
    });
    serde_json::to_string_pretty(&file).unwrap_or_default()
}

/// A file that can be applied.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shared {
    pub appearance: Appearance,
    pub wallpaper: Wallpaper,
    /// Fields nobody knows.
    pub ignored: Vec<String>,
}

fn problem(name: &str, field: &str) -> String {
    t!(format!("settings.themeShare.errors.{name}"), field = field)
}

/// Reads a file over what is set now. One bad value rejects all of it, so nothing is half applied.
pub(super) fn parse(text: &str, appearance: &Appearance, wallpaper: &Wallpaper) -> Result<Shared, String> {
    if text.len() > MAX_LENGTH {
        return Err(problem("tooLarge", ""));
    }
    let file: Value = serde_json::from_str(text).map_err(|_| problem("notJson", ""))?;
    let file = file.as_object().ok_or_else(|| problem("notObject", ""))?;
    if file.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(problem("wrongFormat", "format"));
    }
    if file.get("version").and_then(Value::as_f64) != Some(VERSION as f64) {
        return Err(problem("unsupportedVersion", "version"));
    }
    let invalid = |field: &str| problem("invalidField", field);
    let mut shared = Shared { appearance: appearance.clone(), wallpaper: wallpaper.clone(), ignored: Vec::new() };
    for (name, value) in file {
        match name.as_str() {
            "format" | "version" => {}
            "mode" => {
                let mode = Mode::ALL.into_iter().find(|mode| Some(mode.name()) == value.as_str());
                shared.appearance.mode = mode.ok_or_else(|| invalid("mode"))?;
            }
            "preset" => {
                let preset = PRESETS.iter().find(|preset| Some(preset.id) == value.as_str());
                shared.appearance.preset = preset.ok_or_else(|| invalid("preset"))?.id;
            }
            "accent" if value.is_null() => shared.appearance.accent = None,
            "accent" => {
                let accent = value.as_str().and_then(parse_hex);
                shared.appearance.accent = Some(accent.ok_or_else(|| invalid("accent"))?);
            }
            "wallpaper" => {
                for (name, value) in value.as_object().ok_or_else(|| invalid("wallpaper"))? {
                    let Some((_, low, high)) = FRAMING.iter().find(|(known, ..)| known == name) else {
                        shared.ignored.push(format!("wallpaper.{name}"));
                        continue;
                    };
                    let number = value.as_f64().filter(|number| (*low..=*high).contains(number));
                    let number = number.ok_or_else(|| invalid(&format!("wallpaper.{name}")))? as f32;
                    let wallpaper = &mut shared.wallpaper;
                    match name.as_str() {
                        "focusX" => wallpaper.focus.0 = number / 100.,
                        "focusY" => wallpaper.focus.1 = number / 100.,
                        "overlay" => wallpaper.overlay = number,
                        _ => wallpaper.blur = number,
                    }
                }
            }
            _ => shared.ignored.push(name.clone()),
        }
    }
    Ok(shared)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain() -> (Appearance, Wallpaper) {
        (Appearance { mode: Mode::Dark, preset: "default", accent: None }, Wallpaper::default())
    }

    #[test]
    fn an_exported_file_reads_back_the_same() {
        let (appearance, wallpaper) = plain();
        let chosen = Appearance { mode: Mode::System, preset: "ocean", accent: parse_hex("#ff8800") };
        let framed = Wallpaper { blur: 12., overlay: 0.35, focus: (0.25, 0.8), ..Default::default() };
        let shared = parse(&export(&chosen, &framed), &appearance, &wallpaper).unwrap();
        assert_eq!((shared.appearance.mode, shared.appearance.preset), (Mode::System, "ocean"));
        assert_eq!(shared.appearance.accent.map(to_hex).as_deref(), Some("#ff8800"));
        assert_eq!(shared.wallpaper, framed);
        assert!(shared.ignored.is_empty());
    }

    #[test]
    fn one_bad_value_rejects_the_file_and_unknown_fields_are_named() {
        let (appearance, wallpaper) = plain();
        let read = |fields: &str| {
            parse(&format!(r#"{{"format":"qaqr-appearance","version":1{fields}}}"#), &appearance, &wallpaper)
        };
        for bad in [r#","mode":"blue""#, r#","preset":"x""#, r#","accent":"red""#, r#","wallpaper":{"blur":99}"#] {
            assert!(read(bad).is_err(), "{bad}");
        }
        let shared = read(r#","accent":null,"extra":1,"wallpaper":{"url":"x","blur":3}"#).unwrap();
        assert_eq!(shared.ignored, ["extra", "wallpaper.url"]);
        assert_eq!(shared.wallpaper.blur, 3.);
        assert!(parse("[]", &appearance, &wallpaper).is_err());
        assert!(parse(r#"{"format":"other","version":1}"#, &appearance, &wallpaper).is_err());
    }
}
