//! Draws models and pictures without a graphics card, for covers and the pictures of lists.
//!
//! It fills triangles the way Direct3D does: corners snapped to 1/256 of a pixel, samples at
//! pixel centres, shared edges drawn once. [`Vertex`](super::Vertex) says how colours combine.

use std::{sync::Arc, thread};

use image::{RgbaImage, imageops};

use super::{
    data::Blend,
    pages::PageImage,
    player::{Camera, DrawKind, Geometry, SpineModel, SpinePlayer, Vertex},
};
use crate::{prelude::*, task};

/// Steps of one pixel that corners snap to.
const SNAP: i64 = 256;
/// Below this many pixels one thread is as fast.
const SMALL: usize = 160_000;

/// A page with its mipmaps, each half the size of the one before.
struct Texture {
    levels: Vec<PageImage>,
}

impl Texture {
    fn new(page: PageImage) -> Self {
        let mut levels = vec![page];
        while let Some(half) = levels.last().filter(|last| last.width.max(last.height) > 1).map(PageImage::halved) {
            levels.push(half);
        }
        Self { levels }
    }

    /// The colour at `u` and `v`, between two mipmaps.
    fn sample(&self, u: f32, v: f32, level: f32) -> [f32; 4] {
        let last = self.levels.len() - 1;
        let level = level.clamp(0., last as f32);
        let (near, part) = (level as usize, level.fract());
        let color = self.levels[near].sample(u, v);
        if part == 0. {
            return color;
        }
        let next = self.levels[near + 1].sample(u, v);
        std::array::from_fn(|at| color[at] + (next[at] - color[at]) * part)
    }
}

impl PageImage {
    /// The picture at half its size, each pixel the mean of the four it covers.
    fn halved(&self) -> Self {
        let (width, height) = ((self.width / 2).max(1), (self.height / 2).max(1));
        let mut pixels = vec![0; width as usize * height as usize * 4];
        let row = |y: u32| &self.pixels[y.min(self.height - 1) as usize * self.width as usize * 4..][..self.width as usize * 4];
        for (y, output) in pixels.chunks_exact_mut(width as usize * 4).enumerate() {
            let (above, below) = (row(y as u32 * 2), row(y as u32 * 2 + 1));
            if self.width == 1 {
                for c in 0..4 {
                    output[c] = ((u16::from(above[c]) + u16::from(below[c]) + 1) / 2) as u8;
                }
                continue;
            }
            // A mip level drops the last column of an odd-width page.
            let pairs = above.as_chunks::<8>().0.iter().zip(below.as_chunks::<8>().0);
            for (pixel, (a, b)) in output.as_chunks_mut::<4>().0.iter_mut().zip(pairs) {
                for c in 0..4 {
                    let sum = u16::from(a[c]) + u16::from(a[c + 4]) + u16::from(b[c]) + u16::from(b[c + 4]);
                    pixel[c] = ((sum + 2) / 4) as u8;
                }
            }
        }
        Self { width, height, pixels }
    }

    /// The colour between the four pixels around a point.
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let (x, y) = (u * self.width as f32 - 0.5, v * self.height as f32 - 0.5);
        let (left, top) = (x.floor(), y.floor());
        let (dx, dy) = (x - left, y - top);
        let column = |x: f32| x.clamp(0., (self.width - 1) as f32) as usize * 4;
        let line = |y: f32| y.clamp(0., (self.height - 1) as f32) as usize * self.width as usize * 4;
        let (x0, x1, y0, y1) = (column(left), column(left + 1.), line(top), line(top + 1.));
        let pixel = |at: usize| <&[u8; 4]>::try_from(&self.pixels[at..at + 4]).map_or([0; 4], |pixel| *pixel);
        let corners = [pixel(y0 + x0), pixel(y0 + x1), pixel(y1 + x0), pixel(y1 + x1)];
        let weights = [(1. - dx) * (1. - dy), dx * (1. - dy), (1. - dx) * dy, dx * dy];
        std::array::from_fn(|channel| {
            corners.iter().zip(weights).map(|(corner, weight)| f32::from(corner[channel]) * weight).sum::<f32>() / 255.
        })
    }
}

/// Some lines of the picture.
struct Band {
    top: usize,
    width: usize,
    height: usize,
    /// Premultiplied.
    pixels: Vec<[f32; 4]>,
    /// Inside the outline of the clip.
    stencil: Vec<bool>,
}

/// A triangle in snapped pixels, with its corners in the order that makes its area positive.
struct Triangle<'a> {
    corners: [&'a Vertex; 3],
    points: [[i64; 2]; 3],
    area: i64,
}

impl<'a> Triangle<'a> {
    fn new(corners: [&'a Vertex; 3], place: impl Fn(&Vertex) -> Option<[i64; 2]>) -> Option<Self> {
        let [Some(a), Some(b), Some(c)] = corners.map(place) else { return None };
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        match area {
            0 => None,
            1.. => Some(Self { corners, points: [a, b, c], area }),
            _ => Some(Self { corners: [corners[0], corners[2], corners[1]], points: [a, c, b], area: -area }),
        }
    }
}

impl Band {
    /// Calls `paint` with the place in the band and the pixel for every pixel a triangle covers.
    fn cover(&mut self, triangle: &Triangle<'_>, mut paint: impl FnMut(&mut Self, usize, usize, usize)) {
        let range = |axis: usize, from: usize, size: usize| {
            let values = triangle.points.map(|point| point[axis]);
            let (low, high) = (values.iter().min().copied().unwrap_or(0), values.iter().max().copied().unwrap_or(0));
            // The first and last pixel centres that can be inside.
            let first = (low + SNAP / 2 - 1).div_euclid(SNAP).max(from as i64);
            let last = (high - SNAP / 2).div_euclid(SNAP).min((from + size) as i64 - 1);
            (first, last)
        };
        let ((left, right), (top, bottom)) = (range(0, 0, self.width), range(1, self.top, self.height));
        if left > right || top > bottom {
            return;
        }
        // Twice the area between each edge and a pixel centre. A centre on an edge belongs to the
        // triangle whose left or upper edge it is.
        let edges = [(0, 1), (1, 2), (2, 0)].map(|(from, to)| {
            let (from, to) = (triangle.points[from], triangle.points[to]);
            let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
            let owns = dy < 0 || (dy == 0 && dx > 0);
            let (x, y) = (left * SNAP + SNAP / 2, top * SNAP + SNAP / 2);
            let start = dx * (y - from[1]) - dy * (x - from[0]) - i64::from(!owns);
            (start, -dy * SNAP, dx * SNAP)
        });
        let mut lines = edges.map(|edge| edge.0);
        for y in top..=bottom {
            let mut values = lines;
            let mut entered = false;
            for x in left..=right {
                if values.iter().all(|value| *value >= 0) {
                    entered = true;
                    let at = (y as usize - self.top) * self.width + x as usize;
                    paint(self, at, x as usize, y as usize);
                } else if entered {
                    break;
                }
                for (value, edge) in values.iter_mut().zip(&edges) {
                    *value += edge.1;
                }
            }
            for (line, edge) in lines.iter_mut().zip(&edges) {
                *line += edge.2;
            }
        }
    }

    fn fill(&mut self, triangle: &Triangle<'_>, texture: &Texture, blend: Blend, clipped: bool) {
        let page = &texture.levels[0];
        let size = [page.width as f32, page.height as f32];
        let [a, b, c] = triangle.points.map(|point| point.map(|value| value as f64 / SNAP as f64));
        let area = triangle.area as f64 / (SNAP * SNAP) as f64;
        // How both texture coordinates change from pixel to pixel.
        let slopes = [0, 1].map(|axis| {
            let [ua, ub, uc] = triangle.corners.map(|corner| f64::from(corner.uv[axis]));
            let across = ((ub - ua) * (c[1] - a[1]) - (uc - ua) * (b[1] - a[1])) / area;
            let down = ((uc - ua) * (b[0] - a[0]) - (ub - ua) * (c[0] - a[0])) / area;
            (ua + across * (0.5 - a[0]) + down * (0.5 - a[1]), across, down)
        });
        let steps = |change: fn(&(f64, f64, f64)) -> f64| {
            let (u, v) = (change(&slopes[0]) as f32 * size[0], change(&slopes[1]) as f32 * size[1]);
            u * u + v * v
        };
        let level = steps(|slope| slope.1).max(steps(|slope| slope.2)).log2() / 2.;
        let Vertex { light, dark, bounds, .. } = *triangle.corners[0];
        self.cover(triangle, |band, at, x, y| {
            if clipped && !band.stencil[at] {
                return;
            }
            let [u, v] = slopes.map(|(start, across, down)| (start + across * x as f64 + down * y as f64) as f32);
            let (inside_u, inside_v) = (u.max(bounds[0]).min(bounds[2]), v.max(bounds[1]).min(bounds[3]));
            if (inside_u - u).abs() * size[0] > 1. || (inside_v - v).abs() * size[1] > 1. {
                return;
            }
            let texel = texture.sample(inside_u, inside_v, level);
            let source: [f32; 4] = std::array::from_fn(|channel| match channel {
                3 => texel[3] * light[3],
                _ => (texel[3] - texel[channel]) * dark[channel] + texel[channel] * light[channel],
            });
            let target = &mut band.pixels[at];
            for (channel, value) in target.iter_mut().enumerate() {
                let own = source[channel];
                *value = match blend {
                    Blend::Normal => own + *value * (1. - source[3]),
                    Blend::Additive => own + *value,
                    Blend::Multiply => own * *value + *value * (1. - source[3]),
                    Blend::Screen => own + *value * (1. - own),
                }
                .clamp(0., 1.);
            }
        });
    }

    fn draw(&mut self, geometry: &Geometry, textures: &[Texture], place: impl Fn(&Vertex) -> Option<[i64; 2]> + Copy) {
        let mut clipped = false;
        for draw in &geometry.draws {
            let texture = match draw.kind {
                DrawKind::ClipEnd => {
                    clipped = false;
                    continue;
                }
                DrawKind::ClipStart => {
                    clipped = true;
                    self.stencil.fill(false);
                    None
                }
                DrawKind::Triangles { page, blend } => {
                    let Some(texture) = textures.get(page) else { continue };
                    Some((texture, blend))
                }
            };
            for corners in geometry.indices[draw.indices.start as usize..draw.indices.end as usize].chunks_exact(3) {
                let corners = [corners[0], corners[1], corners[2]].map(|at| &geometry.vertices[at as usize]);
                let Some(triangle) = Triangle::new(corners, place) else { continue };
                match texture {
                    Some((texture, blend)) => self.fill(&triangle, texture, blend, clipped),
                    None => self.cover(&triangle, |band, at, _, _| band.stencil[at] = !band.stencil[at]),
                }
            }
        }
    }
}

/// Draws a frame on a transparent picture.
fn render(geometry: &Geometry, textures: &[Texture], camera: Camera, width: u32, height: u32) -> RgbaImage {
    let (columns, lines) = (width as usize, height as usize);
    let place = |vertex: &Vertex| {
        let x = (f64::from(vertex.position[0]) - camera.x) * camera.zoom + f64::from(width) / 2.;
        let y = f64::from(height) / 2. - (f64::from(vertex.position[1]) - camera.y) * camera.zoom;
        // A corner far outside would leave the range the edges are computed in.
        let near = |value: f64| value.abs() < 1e6;
        (near(x) && near(y)).then(|| [x, y].map(|value| (value * SNAP as f64).round() as i64))
    };
    let threads = if columns * lines < SMALL { 1 } else { thread::available_parallelism().map_or(4, |count| count.get().min(8)) };
    let step = lines.div_ceil(threads).max(1);
    let bands = (0..lines).step_by(step).map(|top| {
        move || {
            let height = step.min(lines - top);
            let count = columns * height;
            let mut band = Band { top, width: columns, height, pixels: vec![[0.; 4]; count], stencil: vec![false; count] };
            band.draw(geometry, textures, place);
            // Pictures are saved with colours that are not multiplied with their coverage.
            let straight = |[red, green, blue, alpha]: [f32; 4]| {
                let byte = |value: f32| (value.min(1.) * 255.).round() as u8;
                if alpha <= 0. { [0; 4] } else { [byte(red / alpha), byte(green / alpha), byte(blue / alpha), byte(alpha)] }
            };
            band.pixels.into_iter().flat_map(straight).collect::<Vec<u8>>()
        }
    });
    let mut stripes = task::parallel(bands.collect(), threads);
    let pixels = if stripes.len() == 1 { stripes.pop().unwrap_or_default() } else { stripes.concat() };
    RgbaImage::from_raw(width, height, pixels).unwrap_or_else(|| RgbaImage::new(width, height))
}

/// The size of a picture whose longer side is `side`.
fn fitted(width: f64, height: f64, side: u32, enlarge: bool) -> (u32, u32) {
    let scale = f64::from(side) / width.max(height).max(1.);
    let scale = if enlarge { scale } else { scale.min(1.) };
    let pixels = |length: f64| (length * scale).round().max(1.) as u32;
    (pixels(width), pixels(height))
}

/// A model at the start of its opening animation, framed as the player frames it.
pub fn draw_model(model: Arc<SpineModel>, side: u32, enlarge: bool) -> Result<RgbaImage> {
    let pages: Vec<_> = model.pages.iter().map(|page| || page.decode().map(Texture::new)).collect();
    let textures = task::parallel(pages, 4).into_iter().collect::<Result<Vec<_>>>()?;
    let mut player = SpinePlayer::new(model);
    let bounds = player.bounds();
    let (width, height) = fitted(bounds.width, bounds.height, side, enlarge);
    player.resize(width.into(), height.into());
    player.reset_camera();
    let camera = player.camera();
    Ok(render(player.frame(), &textures, camera, width, height))
}

/// A picture made smaller, or as it is when it is small enough.
pub fn shrink(picture: &Path, side: u32) -> Result<RgbaImage> {
    let mut page = PageImage::open(picture, true)?;
    let (width, height) = fitted(page.width.into(), page.height.into(), side, false);
    let whole = (page.width, page.height) == (width, height);
    while page.width >= width * 2 && page.height >= height * 2 {
        page = page.halved();
    }
    let mut picture = RgbaImage::from_raw(page.width, page.height, page.pixels).context("A picture is cut short")?;
    if !whole {
        picture = imageops::resize(&picture, width, height, imageops::FilterType::Triangle);
    }
    for pixel in picture.pixels_mut() {
        let [red, green, blue, alpha] = pixel.0;
        if alpha != 0 && alpha != 255 {
            let straight = |value: u8| ((u32::from(value) * 255 + u32::from(alpha) / 2) / u32::from(alpha)).min(255) as u8;
            pixel.0 = [straight(red), straight(green), straight(blue), alpha];
        }
    }
    Ok(picture)
}
