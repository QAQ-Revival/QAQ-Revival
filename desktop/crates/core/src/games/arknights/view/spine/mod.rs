//! Plays the Spine 3.8 models of the game: posing, animation, framing and the triangles to draw.
//!
//! ```ignore
//! let model = SpineModel::load(&files, item.role)?; // on a worker
//! let pages = model.pages.iter().map(Page::decode); // textures with mipmaps
//! let mut player = SpinePlayer::new(model);
//! player.advance(seconds);
//! let geometry = player.frame();
//! ```

mod constraints;
mod data;
mod pages;
mod player;
mod raster;
mod skeleton;
#[cfg(test)]
mod tests;

pub use data::Blend;
pub use pages::{Page, PageImage};
pub use player::{
    AnimationInfo, Bounds, Camera, Draw, DrawKind, Geometry, PlayerState, SpineModel, SpinePlayer, Vertex,
};
pub use raster::{draw_model, shrink};
