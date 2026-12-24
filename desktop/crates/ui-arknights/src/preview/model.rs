//! A Spine model that moves.

use std::time::Instant;

use qaqr_core::games::arknights::view::spine::{Blend as From, DrawKind, SpinePlayer, Vertex};
use qaqr_ui::gpu::sprites::{Blend, SpriteVertex, SpriteView, Sprites, sprite_view};
use qaqr_ui::{prelude::*, viewer::ViewTransform};

use qaqr_core::api::arknights_preview::Role;

/// A window that was hidden or busy does not make the model jump ahead by more than this.
const LONGEST_STEP: f64 = 0.1;

pub(crate) struct Model {
    pub player: SpinePlayer,
    sprites: Sprites,
    /// Pieces of it come from the game because the Mod has none.
    pub borrowed: bool,
    drawn: Option<Instant>,
    vertices: Vec<SpriteVertex>,
}

fn corner(vertex: &Vertex) -> SpriteVertex {
    // The canvas multiplies the colours with the alpha itself.
    let alpha = vertex.light[3];
    let channel = |value: f32| if alpha > 0. { (value / alpha * 255.).round().clamp(0., 255.) as u8 } else { 0 };
    let [red, green, blue, _] = vertex.light;
    let [dark_red, dark_green, dark_blue] = vertex.dark;
    SpriteVertex {
        position: vertex.position,
        uv: vertex.uv,
        light: [channel(red), channel(green), channel(blue), (alpha * 255.).round().clamp(0., 255.) as u8],
        dark: [channel(dark_red), channel(dark_green), channel(dark_blue), 255],
        within: vertex.bounds,
    }
}

impl Model {
    /// Make the player on a worker: it poses several moments of the animation to frame the model.
    pub fn new(player: SpinePlayer, sprites: Sprites, borrowed: bool) -> Self {
        let mut this = Self { player, sprites, borrowed, drawn: None, vertices: Vec::new() };
        this.pose();
        this
    }

    pub fn missing(&self) -> usize {
        self.player.model().missing_regions()
    }

    pub fn has_time(&self) -> bool {
        self.player.duration() > 0.
    }

    /// Lets the time pass since the last frame. Returns whether another frame is needed.
    pub fn tick(&mut self) -> bool {
        let now = Instant::now();
        let passed = self.drawn.replace(now).map_or(0., |before| (now - before).as_secs_f64());
        if self.player.advance(passed.min(LONGEST_STEP)) {
            self.pose();
        }
        let moves = self.player.playing && self.has_time();
        if !moves {
            self.drawn = None;
        }
        moves
    }

    /// Hands the triangles of this moment to the canvas.
    pub fn pose(&mut self) {
        let geometry = self.player.frame();
        self.vertices.clear();
        self.vertices.extend(geometry.vertices.iter().map(corner));
        let vertices = &self.vertices;
        self.sprites.update(|frame| {
            for draw in &geometry.draws {
                let indices = &geometry.indices[draw.indices.start as usize..draw.indices.end as usize];
                let range = indices.iter().copied().fold((u32::MAX, 0), |(low, high), at| (low.min(at), high.max(at)));
                let own = vertices.get(range.0 as usize..=range.1 as usize).unwrap_or_default();
                match draw.kind {
                    DrawKind::Triangles { page, blend } => {
                        frame.triangles(own, indices.iter().map(|at| at - range.0));
                        frame.finish(
                            page,
                            match blend {
                                From::Normal => Blend::Normal,
                                From::Additive => Blend::Additive,
                                From::Multiply => Blend::Multiply,
                                From::Screen => Blend::Screen,
                            },
                        );
                    }
                    DrawKind::ClipStart => frame.clip(&own.iter().map(|vertex| vertex.position).collect::<Vec<_>>()),
                    DrawKind::ClipEnd => frame.clip_end(),
                }
            }
        });
    }

    /// The part of the model's world that is shown when nothing is zoomed.
    fn world(&self) -> [f32; 4] {
        let bounds = self.player.bounds();
        // Figures get some air around them. A moving picture fills the frame the game gives it.
        let air = if self.player.model().role.is_none_or(Role::is_chibi) { 0.06 } else { 0. };
        let (width, height) = (bounds.width * (1. + air), bounds.height * (1. + air));
        let (left, low) = (bounds.x - (width - bounds.width) / 2., bounds.y - (height - bounds.height) / 2.);
        [left as f32, low as f32, width as f32, height as f32]
    }

    pub fn size(&self) -> Size<Pixels> {
        let [_, _, width, height] = self.world();
        size(px(width.max(1.)), px(height.max(1.)))
    }

    /// Draws the model with a zoom, filling what it is put into.
    pub fn drawing(&self, corner: Pixels) -> impl FnOnce(ViewTransform) -> AnyElement + 'static {
        let (sprites, world) = (self.sprites.clone(), self.world());
        move |view| {
            sprite_view(&sprites, SpriteView { world, up: true, view, corner, ..Default::default() }).into_any_element()
        }
    }

    pub fn sprites(&self) -> &Sprites {
        &self.sprites
    }
}
