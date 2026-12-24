//! Colour arithmetic in sRGB, with WCAG 2 contrast.

use gpui_kit::{Hsla, Rgba};

pub fn from_hex(value: u32) -> Hsla {
    gpui_kit::rgb(value).into()
}

/// Accepts `#rgb` and `#rrggbb`.
pub fn parse_hex(text: &str) -> Option<Hsla> {
    let digits = text.trim().strip_prefix('#')?;
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let digits: String = match digits.len() {
        3 => digits.chars().flat_map(|digit| [digit, digit]).collect(),
        6 => digits.to_owned(),
        _ => return None,
    };
    u32::from_str_radix(&digits, 16).ok().map(from_hex)
}

pub fn to_hex(color: Hsla) -> String {
    let Rgba { r, g, b, .. } = color.into();
    let byte = |channel: f32| (channel.clamp(0., 1.) * 255.).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
}

/// From `from` towards `to`; 0 is `from`, 1 is `to`.
pub fn mix(from: Hsla, to: Hsla, amount: f32) -> Hsla {
    let (from, to): (Rgba, Rgba) = (from.into(), to.into());
    let blend = |a: f32, b: f32| a + (b - a) * amount;
    Rgba { r: blend(from.r, to.r), g: blend(from.g, to.g), b: blend(from.b, to.b), a: 1. }.into()
}

fn luminance(color: Hsla) -> f32 {
    let Rgba { r, g, b, .. } = color.into();
    let linear = |channel: f32| if channel <= 0.03928 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// The ratio between 1 and 21 of two opaque colours.
pub fn contrast(first: Hsla, second: Hsla) -> f32 {
    let (first, second) = (luminance(first), luminance(second));
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips_and_contrast_matches_wcag() {
        assert_eq!(to_hex(parse_hex("#f59").unwrap()), "#ff5599");
        assert!(parse_hex("ff5599").is_none());
        assert!((contrast(from_hex(0xffffff), from_hex(0x000000)) - 21.).abs() < 0.01);
        assert!((contrast(from_hex(0x777777), from_hex(0xffffff)) - 4.48).abs() < 0.02);
    }
}
