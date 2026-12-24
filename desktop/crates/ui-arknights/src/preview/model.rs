//! A Spine model that moves.

use qaqr_core::games::arknights::view::spine::{Blend as From, DrawKind, SpinePlayer, Vertex};
use qaqr_ui::gpu::sprites::{Blend, SpriteVertex, SpriteView, Sprites, sprite_view};
use qaqr_ui::{prelude::*, viewer::ViewTransform};

use qaqr_core::api::arknights_preview::Role;

use super::clock::{Playing, SharedClock};

/// The whole window, of which other things cover the top and the bottom.
#[derive(Clone, Copy)]
pub(crate) struct Room {
    pub size: Size<Pixels>,
    pub top: Pixels,
    pub bottom: Pixels,
}

impl Room {
    /// Adds what is covered to a frame, so that a figure stands between.
    fn around(self, [left, low, width, height]: [f32; 4]) -> [f32; 4] {
        let covered = f32::from(self.top + self.bottom);
        let free = (f32::from(self.size.height) - covered).max(1.);
        let scale = (f32::from(self.size.width) / width.max(1.)).min(free / height.max(1.));
        [left, low - f32::from(self.bottom) / scale, width, height + covered / scale]
    }
}

pub(crate) struct Model {
    pub player: SpinePlayer,
    sprites: Sprites,
    /// Pieces of it come from the game because the Mod has none.
    pub borrowed: bool,
    /// Which choice of an animation it has followed.
    followed: usize,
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
        let mut this = Self { player, sprites, borrowed, followed: 0, vertices: Vec::new() };
        this.pose();
        this
    }

    pub fn missing(&self) -> usize {
        self.player.model().missing_regions()
    }

    pub fn has_time(&self) -> bool {
        self.player.duration() > 0.
    }

    /// A moving illustration, not a chibi.
    pub fn is_illustration(&self) -> bool {
        !self.player.model().role.is_none_or(Role::is_chibi)
    }

    /// Shows what the clock says. Returns whether another frame is needed.
    pub fn follow(&mut self, clock: &SharedClock, figure: EntityId) -> bool {
        let (chosen, animation) = {
            let clock = clock.read();
            (clock.chosen, clock.animation.clone())
        };
        let mut changed = false;
        if self.followed != chosen {
            self.followed = chosen;
            let own = animation.filter(|name| self.player.animations().iter().any(|own| own.name == *name));
            if let Some(name) = own {
                self.player.set_animation(&name);
                changed = true;
            }
        }
        if self.has_time() {
            let time = clock.moment(figure, self.player.duration());
            if time != self.player.time() {
                self.player.seek(time);
                changed = true;
            }
        }
        if changed {
            self.pose();
        }
        self.has_time() && clock.read().playing == Playing::Yes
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
    fn world(&self, room: Option<Room>) -> [f32; 4] {
        let bounds = self.player.bounds();
        // Figures get some air around them. A moving picture fills the frame the game gives it.
        let is_figure = self.player.model().role.is_none_or(Role::is_chibi);
        let air = if is_figure { 0.06 } else { 0. };
        let (width, height) = (bounds.width * (1. + air), bounds.height * (1. + air));
        let (left, low) = (bounds.x - (width - bounds.width) / 2., bounds.y - (height - bounds.height) / 2.);
        let world = [left as f32, low as f32, width as f32, height as f32];
        match room {
            Some(room) if is_figure => room.around(world),
            _ => world,
        }
    }

    pub fn size(&self, room: Option<Room>) -> Size<Pixels> {
        let [_, _, width, height] = self.world(room);
        size(px(width.max(1.)), px(height.max(1.)))
    }

    /// Draws the model with a zoom, filling what it is put into.
    pub fn drawing(&self, corner: Pixels, room: Option<Room>) -> impl FnOnce(ViewTransform) -> AnyElement + 'static {
        let (sprites, world) = (self.sprites.clone(), self.world(room));
        move |view| {
            sprite_view(&sprites, SpriteView { world, up: true, view, corner, ..Default::default() }).into_any_element()
        }
    }

    pub fn sprites(&self) -> &Sprites {
        &self.sprites
    }
}
