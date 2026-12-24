//! Pictures of posts and authors, and how large the wall shows them.

use std::path::PathBuf;

use qaqr_core::{
    api::sites::{Source, mod_site_image},
    config::{self, CONFIG_CHANGED, Fields},
};
use qaqr_ui::prelude::*;

/// A picture of a source. The core keeps it on the disk, so it is fetched once.
pub fn art(source: Source, game_id: &str, url: &str) -> Picture {
    if url.is_empty() {
        return Picture::maybe(None::<PathBuf>);
    }
    let (game_id, url) = (game_id.to_owned(), url.to_owned());
    Picture::loaded(("post", source, url.clone()), move || Ok(mod_site_image(source, &game_id, &url)?.bytes.clone()))
}

/// The portrait of an author, with a figure where there is none.
pub fn portrait(source: Source, game_id: &str, url: &str, size: Pixels, cx: &App) -> impl IntoElement + use<> {
    let tokens = cx.tokens();
    let corner = size * 0.28;
    div()
        .relative()
        .size(size)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(corner)
        .bg(tokens.control)
        .child(icon(Lucide::User, size * 0.5, tokens.fg3))
        .child(div().absolute().inset_0().child(art(source, game_id, url).bare().rounded(corner).focus(0.5, 0.1)))
}

/// The same with a second address for when the first one gives no picture.
pub fn art_or(source: Source, game_id: &str, url: &str, fallback: &str) -> Picture {
    if url.is_empty() || fallback.is_empty() || url == fallback {
        return art(source, game_id, if url.is_empty() { fallback } else { url });
    }
    let (game_id, url, fallback) = (game_id.to_owned(), url.to_owned(), fallback.to_owned());
    Picture::loaded(("post", source, url.clone()), move || {
        let image = mod_site_image(source, &game_id, &url).or_else(|_| mod_site_image(source, &game_id, &fallback))?;
        Ok(image.bytes.clone())
    })
}

/// The size and shape of the cards, which the user sets in the settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub min_width: Pixels,
    /// Height of a card as a multiple of its width.
    pub ratio: f32,
}

impl Look {
    fn read() -> Self {
        config::read(|config| {
            let scale = match config.text("modMarketCardSize").as_str() {
                "small" => 88.,
                "large" => 122.,
                _ => config.number("modMarketCardSize").unwrap_or(100.).clamp(80., 140.),
            };
            let ratio = match config.text("modDownloadImageRatio").as_str() {
                "16:9" => 9. / 16.,
                "16:10" => 10. / 16.,
                "1:1" => 1.,
                "3:4" => 4. / 3.,
                _ => 3. / 4.,
            };
            Self { min_width: px(190. * scale as f32 / 100.), ratio }
        })
    }

    /// The look as it is now and after every change of the settings.
    pub fn follow(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            cx.spawn(async move |this, cx| {
                let mut changes = CONFIG_CHANGED.stream();
                while changes.latest().await.is_some() {
                    let next = Self::read();
                    let alive = this.update(cx, |this: &mut Self, cx| {
                        if *this != next {
                            *this = next;
                            cx.notify();
                        }
                    });
                    if alive.is_err() {
                        break;
                    }
                }
            })
            .detach();
            Self::read()
        })
    }
}
