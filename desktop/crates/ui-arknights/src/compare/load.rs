//! What the two sides of a comparison draw.

use qaqr_core::{
    api::arknights_preview::ComparedContent,
    error::Result,
    games::arknights::view::spine::{Bounds, PageImage, SpineModel, SpinePlayer},
    task,
};
use qaqr_ui::{
    gpu::sprites::{Alpha, Blend, SpriteTexture, SpriteView, Sprites, WHITE, WHOLE},
    prelude::*,
    viewer::ViewTransform,
};

use crate::preview::Model;

/// What a worker reads for one side.
pub(super) enum Read {
    Picture(SpriteTexture),
    Model { player: Box<SpinePlayer>, pages: Vec<SpriteTexture> },
}

fn texture(page: PageImage) -> SpriteTexture {
    let image = image::RgbaImage::from_raw(page.width, page.height, page.pixels).unwrap_or_default();
    SpriteTexture::new(image, Alpha::Premultiplied)
}

pub(super) fn read(content: ComparedContent) -> Result<Read> {
    Ok(match content {
        ComparedContent::Image(file) => Read::Picture(texture(PageImage::open(&file, true)?)),
        ComparedContent::Model(file) => {
            let model = SpineModel::open(&file, None)?;
            let decode = model.pages.iter().map(|page| || page.decode()).collect();
            let pages: Result<Vec<_>> = task::parallel(decode, 4).into_iter().collect();
            let pages = pages?.into_iter().map(texture).collect();
            Read::Model { pages, player: Box::new(SpinePlayer::new(model)) }
        }
    })
}

pub(super) struct Side {
    pub model: Option<Box<Model>>,
    sprites: Sprites,
    /// Pixels of the picture, or of the first sheet of a model.
    pub size: (u32, u32),
    world: [f32; 4],
}

impl Side {
    pub fn new(read: Read) -> Self {
        match read {
            Read::Picture(picture) => {
                let size = picture.size();
                let sprites = Sprites::new(vec![picture]);
                let world = [0., 0., size.0 as f32, size.1 as f32];
                sprites.update(|frame| {
                    frame.quad([0., 0., world[2], world[3]], WHOLE, WHITE);
                    frame.finish(0, Blend::Normal);
                });
                Self { model: None, sprites, size, world }
            }
            Read::Model { player, pages } => {
                let size = pages.first().map(SpriteTexture::size).unwrap_or_default();
                let model = Box::new(Model::new(*player, Sprites::new(pages), false));
                Self { sprites: model.sprites().clone(), model: Some(model), size, world: [0., 0., 1., 1.] }
            }
        }
    }

    pub fn sprites(&self) -> Sprites {
        self.sprites.clone()
    }

    pub fn play(&mut self, animation: &str) {
        if let Some(model) = &mut self.model {
            model.player.set_animation(animation);
            model.player.playing = false;
        }
    }

    /// Shows a moment, from 0 to 1.
    pub fn seek(&mut self, phase: f64) {
        if let Some(model) = &mut self.model {
            let time = phase * model.player.duration();
            model.player.seek(time);
            model.pose();
        }
    }

    pub fn duration(&self) -> f64 {
        self.model.as_ref().map_or(0., |model| model.player.duration())
    }

    pub fn view(&self, zoom: f32, pan: Point<Pixels>) -> SpriteView {
        SpriteView {
            world: self.world,
            up: self.model.is_some(),
            view: ViewTransform { zoom, pan },
            ..Default::default()
        }
    }
}

/// Animations both models have, in the order of the first. Nothing for pictures.
pub(super) fn common_animations(sides: &[Side; 2]) -> Vec<SharedString> {
    let [Some(left), Some(right)] = sides.each_ref().map(|side| side.model.as_ref()) else { return Vec::new() };
    let is_shared = |name: &str| right.player.animations().iter().any(|other| other.name == name);
    let names = left.player.animations().iter().map(|animation| &animation.name);
    names.filter(|name| is_shared(name)).map(|name| name.clone().into()).collect()
}

/// Shows both models through the same frame, so that a difference of size is seen.
pub(super) fn frame_alike(sides: &mut [Side; 2]) {
    let bounds =
        sides.iter().filter_map(|side| side.model.as_ref()).map(|model| model.player.bounds()).reduce(Bounds::union);
    if let Some(bounds) = bounds {
        const AIR: f64 = 0.08;
        let world = [
            (bounds.x - bounds.width * AIR / 2.) as f32,
            (bounds.y - bounds.height * AIR / 2.) as f32,
            (bounds.width * (1. + AIR)).max(1.) as f32,
            (bounds.height * (1. + AIR)).max(1.) as f32,
        ];
        for side in sides {
            side.world = world;
        }
    }
}
