//! Pages by their address, for `QAQR_OPEN` and other programs that start this one.

use qaqr_ui::session::{DownloadsTarget, LibraryTarget, Route};

/// `library`, `library/<character>[/<Mod>]`, `library/@<kind:id>`, `downloads[/<source>[/<item>]]`, `presets`,
/// `gacha`, `game[/<section>]`, `settings[/<section>]`.
pub fn parse(address: &str) -> Option<Route> {
    let mut parts = address.trim_matches('/').splitn(3, '/').map(str::trim);
    let page = parts.next()?;
    let mut next = || parts.next().filter(|part| !part.is_empty()).map(|part| part.to_owned().into());
    Some(match page {
        "library" => {
            let first: Option<gpui_kit::SharedString> = next();
            match first.as_ref().and_then(|name| name.strip_prefix('@')) {
                Some(resource) => {
                    Route::Library(LibraryTarget { resource: Some(resource.to_owned().into()), ..Default::default() })
                }
                None => Route::Library(LibraryTarget { character: first, game_mod: next(), resource: None }),
            }
        }
        "downloads" => Route::Downloads(DownloadsTarget { source: next(), item: next(), search: None }),
        "presets" => Route::Presets,
        "gacha" => Route::Gacha,
        "game" => Route::GameSettings(next()),
        "settings" => Route::Settings(next()),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_name_pages_and_what_they_show() {
        let library = |character: Option<&str>, game_mod: Option<&str>, resource: Option<&str>| {
            let text = |text: Option<&str>| text.map(|text| text.to_owned().into());
            Some(Route::Library(LibraryTarget {
                character: text(character),
                game_mod: text(game_mod),
                resource: text(resource),
            }))
        };
        assert_eq!(parse("library"), library(None, None, None));
        assert_eq!(parse("library/洁尔佩塔/泳装/夏"), library(Some("洁尔佩塔"), Some("泳装/夏"), None));
        assert_eq!(parse("library/@story:123"), library(None, None, Some("story:123")));
        assert_eq!(parse("settings/appearance"), Some(Route::Settings(Some("appearance".into()))));
        assert_eq!(parse("game/"), Some(Route::GameSettings(None)));
        assert_eq!(parse("elsewhere"), None);
    }
}
