//! The line icons of the menu, drawn sharp at any size.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Glyph {
    Window,
    Power,
}

type Point = (f32, f32);

fn to_segment(point: Point, from: Point, to: Point) -> f32 {
    let (along, away) = ((to.0 - from.0, to.1 - from.1), (point.0 - from.0, point.1 - from.1));
    let length = along.0 * along.0 + along.1 * along.1;
    let part = ((away.0 * along.0 + away.1 * along.1) / length).clamp(0., 1.);
    (away.0 - along.0 * part).hypot(away.1 - along.1 * part)
}

fn to_frame(point: Point, center: Point, half: Point, radius: f32) -> f32 {
    let (x, y) = ((point.0 - center.0).abs() - half.0 + radius, (point.1 - center.1).abs() - half.1 + radius);
    (x.max(0.).hypot(y.max(0.)) + x.max(y).min(0.) - radius).abs()
}

impl Glyph {
    /// How far a point is from the nearest line, in a box of 16 by 16.
    fn distance(self, point: Point) -> f32 {
        match self {
            Self::Window => {
                let frame = to_frame(point, (8., 8.), (6., 5.5), 1.25);
                frame.min(to_segment(point, (2., 5.5), (14., 5.5)))
            }
            Self::Power => {
                let (center, radius) = ((8., 8.75), 5.5);
                let (x, y) = (point.0 - center.0, point.1 - center.1);
                // The ring is open for a quarter at the top, where the stroke is.
                let ring = if y < -x.abs() {
                    let end = radius * std::f32::consts::FRAC_1_SQRT_2;
                    (x.abs() - end).hypot(y + end)
                } else {
                    (x.hypot(y) - radius).abs()
                };
                ring.min(to_segment(point, (8., 1.75), (8., 8.)))
            }
        }
    }

    /// Square pixels as Windows menus take them: `0xAARRGGBB`, multiplied by their alpha.
    pub(super) fn pixels(self, size: usize, color: [u8; 3]) -> Vec<u32> {
        const HALF_STROKE: f32 = 0.6;
        let scale = size as f32 / 16.;
        let pixel = |index: usize| {
            let at = |position: usize| (position as f32 + 0.5) / scale;
            let distance = self.distance((at(index % size), at(index / size)));
            let alpha = ((HALF_STROKE - distance) * scale + 0.5).clamp(0., 1.);
            let channel = |value: u8| (f32::from(value) * alpha).round() as u32;
            ((alpha * 255.).round() as u32) << 24 | channel(color[0]) << 16 | channel(color[1]) << 8 | channel(color[2])
        };
        (0..size * size).map(pixel).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyphs_have_lines_where_they_belong_and_nothing_else() {
        let size = 32;
        for (glyph, on, off) in [
            (Glyph::Window, [(4, 16), (16, 11), (16, 26)], [(0, 0), (16, 19), (31, 31)]),
            (Glyph::Power, [(16, 8), (5, 17), (16, 28)], [(0, 0), (16, 22), (11, 6)]),
        ] {
            let pixels = glyph.pixels(size, [255, 128, 0]);
            for (x, y) in on {
                assert!(pixels[y * size + x] >> 24 > 128, "{glyph:?} {x},{y}");
            }
            for (x, y) in off {
                assert_eq!(pixels[y * size + x], 0, "{glyph:?} {x},{y}");
            }
            let full = pixels.iter().find(|pixel| *pixel >> 24 == 255).unwrap();
            assert_eq!(*full, 0xffff_8000);
        }
    }
}
