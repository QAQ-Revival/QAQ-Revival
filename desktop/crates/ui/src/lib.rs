//! How QAQ-Revival looks. See `desktop/DESIGN.md`.
//!
//! Pages `use qaqr_ui::prelude::*;` and build from these parts; they set no colours, radii or
//! text sizes of their own.

pub mod ambient;
pub mod button;
pub mod choice;
pub mod icon;
pub mod label;
pub mod motion;
pub mod picture;
pub mod session;
pub mod surface;
pub mod theme;
pub mod updates;

pub mod prelude {
    pub use crate::{
        button::{Button, IconButton},
        choice::{Segmented, Switch},
        icon::{Lucide, icon},
        label::{Badge, Tone},
        motion::animate,
        picture::Picture,
        session::{self, Route, Session, SessionEvent, SessionExt as _},
        surface::Surface as _,
        theme::{self, ThemeExt as _, Tokens, height, radius, text},
        updates::{self, UpdatesExt as _},
    };
    pub use gpui_kit::{prelude::FluentBuilder as _, *};
    pub use qaqr_core::t;
}

use gpui_kit::{App, AssetSource, Result, SharedString};

/// The complete icon catalogue, plus the program's own pictures.
pub struct Assets;

#[derive(rust_embed::RustEmbed)]
#[folder = "assets"]
struct Own;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(file) = Own::get(path) {
            return Ok(Some(file.data));
        }
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::AllAssets.list(path)
    }
}

/// Call after `gpui_kit::init`.
pub fn init(cx: &mut App) {
    theme::init(cx);
    picture::init(cx);
    session::init(cx);
    updates::init(cx);
}
