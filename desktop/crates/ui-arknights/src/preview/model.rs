//! A Spine model that moves.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use qaqr_core::{
    error::Result,
    games::arknights::{
        stat::{self, Stat},
        view::spine::{Blend as From, DrawKind, Geometry, SpineModel, SpinePlayer, Vertex},
    },
    task,
};
use qaqr_ui::gpu::sprites::{Alpha, Blend, SpriteFrame, SpriteTexture, SpriteVertex, SpriteView, Sprites, sprite_view};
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

/// A card, the full viewer and the two sides of a comparison can all show the same atlas.
/// Keep only a few recently decoded sheets. Players and their clocks are always independent.
struct Decoded {
    file: PathBuf,
    role: Option<Role>,
    model: Arc<SpineModel>,
    pages: Vec<SpriteTexture>,
    stamps: Vec<Stat>,
    bytes: u64,
}

impl Decoded {
    fn stamps(file: &Path, model: &SpineModel) -> Option<Vec<Stat>> {
        let paths = std::iter::once(file).chain(model.pages.iter().map(|page| page.path.as_path()));
        paths.map(|path| stat::read(path).ok().flatten().filter(|s| s.kind == stat::Kind::File)).collect()
    }

    fn read(file: &Path, role: Option<Role>) -> Result<Arc<Self>> {
        const IMAGE_BYTES: u64 = 64 << 20;
        static CACHE: Mutex<VecDeque<Arc<Decoded>>> = Mutex::new(VecDeque::new());
        let cache = || CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        let matches = |entry: &Arc<Self>| entry.file == file && entry.role == role;
        let remember = |entry: &Arc<Self>| {
            let mut entries = cache();
            entries.retain(|entry| !matches(entry));
            entries.push_back(entry.clone());
            while entries.len() > super::KEPT || entries.iter().map(|entry| entry.bytes).sum::<u64>() > IMAGE_BYTES {
                entries.pop_front();
            }
        };
        let known = {
            let mut entries = cache();
            let index = entries.iter().position(matches);
            index.and_then(|at| entries.remove(at))
        };
        if let Some(known) = known
            && Self::stamps(file, &known.model).as_ref() == Some(&known.stamps)
        {
            remember(&known);
            return Ok(known);
        }
        let before = stat::read(file).ok().flatten();
        let model = SpineModel::open(file, role)?;
        let stamps = Self::stamps(file, &model).filter(|stamps| stamps.first() == before.as_ref());
        let decode = model.pages.iter().map(|page| || page.decode()).collect();
        let pages: Result<Vec<_>> = task::parallel(decode, 4).into_iter().collect();
        let pages = pages?;
        let bytes = pages.iter().map(|page| page.pixels.len() as u64).sum();
        let pages = pages.into_iter().map(|page| {
            let image = image::RgbaImage::from_raw(page.width, page.height, page.pixels).unwrap_or_default();
            SpriteTexture::new(image, Alpha::Premultiplied)
        }).collect();
        let result = Arc::new(Self { file: file.into(), role, model, pages, stamps: stamps.unwrap_or_default(), bytes });
        if bytes <= IMAGE_BYTES && !result.stamps.is_empty() {
            remember(&result);
        }
        Ok(result)
    }
}

/// Posing the first frame and packing the vertices happens on a worker, before GPUI sees it.
pub(crate) struct Prepared {
    player: SpinePlayer,
    pages: Vec<SpriteTexture>,
    frame: SpriteFrame,
}

impl Prepared {
    pub fn read(file: &Path, role: Option<Role>) -> Result<Box<Self>> {
        let decoded = Decoded::read(file, role)?;
        let mut player = SpinePlayer::new(decoded.model.clone());
        let mut frame = SpriteFrame::default();
        fill(&mut frame, player.frame());
        Ok(Box::new(Self { player, pages: decoded.pages.clone(), frame }))
    }

    pub fn size(&self) -> (u32, u32) {
        self.pages.first().map(SpriteTexture::size).unwrap_or_default()
    }
}

pub(crate) struct Model {
    pub player: SpinePlayer,
    sprites: Sprites,
    /// Pieces of it come from the game because the Mod has none.
    pub borrowed: bool,
    /// Which choice of an animation it has followed.
    followed: usize,
    pub animation_names: Arc<[SharedString]>,
}

fn corner(vertex: &Vertex) -> SpriteVertex {
    // The canvas multiplies the colours with the alpha itself.
    if vertex.light == [1.; 4] && vertex.dark == [0.; 3] {
        return SpriteVertex { position: vertex.position, uv: vertex.uv, within: vertex.bounds, light: [255; 4], dark: [0, 0, 0, 255] };
    }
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

/// Spine batches already refer to the same vertex buffer, including the stencil fans.
fn fill(frame: &mut SpriteFrame, geometry: &Geometry) {
    frame.vertices.extend(geometry.vertices.iter().map(corner));
    for draw in &geometry.draws {
        frame.indices.extend_from_slice(&geometry.indices[draw.indices.start as usize..draw.indices.end as usize]);
        match draw.kind {
            DrawKind::Triangles { page, blend } => frame.finish(page, match blend {
                From::Normal => Blend::Normal,
                From::Additive => Blend::Additive,
                From::Multiply => Blend::Multiply,
                From::Screen => Blend::Screen,
            }),
            DrawKind::ClipStart => frame.finish_clip(),
            DrawKind::ClipEnd => frame.clip_end(),
        }
    }
}

impl Model {
    pub fn new(prepared: Box<Prepared>, borrowed: bool) -> Self {
        let Prepared { player, pages, frame } = *prepared;
        let sprites = Sprites::new(pages);
        sprites.update(|first| *first = frame);
        let animation_names = player.animations().iter().map(|a| SharedString::from(a.name.clone())).collect();
        Self { player, sprites, borrowed, followed: 0, animation_names }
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
        let mut changed = false;
        {
            let clock = clock.read();
            if self.followed != clock.chosen {
                self.followed = clock.chosen;
                if let Some(name) = clock.animation.as_ref()
                    && self.player.animations().iter().any(|own| own.name == *name)
                {
                    self.player.set_animation(name);
                    changed = true;
                }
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
        self.sprites.update(|frame| fill(frame, geometry));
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
