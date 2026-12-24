//! The shape of the characters' pictures. Every game draws its characters in another one, so the user chooses it
//! once for each game.

use qaqr_core::{games::definitions::ENDFIELD, prefs, t};
use qaqr_ui::prelude::*;

use super::{CARD_WIDTH, bar::EDGE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverShape {
    Square,
    Upright,
    Wide,
}

impl CoverShape {
    pub const ALL: [Self; 3] = [Self::Square, Self::Upright, Self::Wide];

    pub fn of(game_id: &str) -> Self {
        let chosen = prefs::get(&key(game_id));
        let chosen = Self::ALL.into_iter().find(|shape| chosen.as_deref() == Some(shape.id()));
        // Endfield draws its characters down to the waist, the others mostly the head.
        chosen.unwrap_or(if game_id == ENDFIELD { Self::Upright } else { Self::Square })
    }

    fn id(self) -> &'static str {
        match self {
            Self::Square => "square",
            Self::Upright => "upright",
            Self::Wide => "wide",
        }
    }

    /// The height as a multiple of the width.
    pub fn aspect(self) -> f32 {
        match self {
            Self::Square => 1.,
            Self::Upright => 4. / 3.,
            Self::Wide => 9. / 16.,
        }
    }

    /// Wide cards need more of a row to show as much.
    pub fn least_width(self, upright: Pixels) -> Pixels {
        if self == Self::Wide { (upright * 1.4).round() } else { upright }
    }

    fn icon(self) -> Lucide {
        match self {
            Self::Square => Lucide::Square,
            Self::Upright => Lucide::RectangleVertical,
            Self::Wide => Lucide::RectangleHorizontal,
        }
    }

    fn name(self) -> String {
        t!(match self {
            Self::Square => "desktop.library.shapeSquare",
            Self::Upright => "desktop.library.shapeUpright",
            Self::Wide => "desktop.library.shapeWide",
        })
    }
}

fn key(game_id: &str) -> String {
    format!("qaqr.library.coverShape.{game_id}")
}

/// Gives a grid the cards of the library page.
pub fn cover_grid(grid: VirtualGrid, game_id: &str) -> VirtualGrid {
    let shape = CoverShape::of(game_id);
    grid.min_width(shape.least_width(CARD_WIDTH)).aspect(shape.aspect()).padding(EDGE)
}

/// Shows the present shape and offers the others. `changed` draws the page again.
pub fn shape_button(game_id: &str, changed: impl Fn(&mut App) + 'static) -> IconButton {
    let (game_id, changed) = (game_id.to_owned(), std::rc::Rc::new(changed));
    let current = CoverShape::of(&game_id);
    IconButton::new("cover-shape", current.icon(), t!("desktop.library.shape")).align_end().menu(move |_, _| {
        Menu::new().items(CoverShape::ALL.into_iter().map(|shape| {
            let (game_id, changed) = (game_id.clone(), changed.clone());
            MenuItem::choice(shape.name(), shape == current).icon(shape.icon()).on_click(move |_, _, cx| {
                prefs::set(&key(&game_id), shape.id());
                changed(cx);
            })
        }))
    })
}
