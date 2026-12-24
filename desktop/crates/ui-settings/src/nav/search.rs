//! Finding a setting by its name on any page.

use qaqr_core::{
    t,
    view::search::{Searchable, normalize},
};
use qaqr_ui::prelude::Lucide;

use super::modules::Module;
use crate::{Scope, registry::PageDef};

/// A page or a row that matches.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Hit {
    pub scope: Scope,
    pub page: &'static str,
    /// The part of the page to show, empty for its top.
    pub part: &'static str,
    pub icon: Lucide,
    pub title: String,
    /// Its group, and for a row also its page.
    pub place: String,
    /// It is a row of the page and not the page itself.
    pub row: bool,
}

/// Pages first, then rows, each in the order of the navigation. Chinese is also found by its pinyin.
pub(crate) fn find(query: &str, scopes: [(Scope, &[Module]); 2], defs: &[PageDef]) -> Vec<Hit> {
    let words: Vec<String> = query.split_whitespace().map(normalize).filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let matches = |text: &str| {
        let text = Searchable::new(text, []);
        words.iter().all(|word| text.matches(word))
    };
    let mut pages = Vec::new();
    let mut rows = Vec::new();
    for (scope, modules) in scopes {
        for module in modules {
            for page in &module.pages {
                let hit =
                    |part, title, place, row| Hit { scope, page: page.id, part, icon: page.icon, title, place, row };
                let name = format!("{} {}", module.label, page.label);
                if matches(&name) {
                    pages.push(hit("", page.label.clone(), module.label.clone(), false));
                }
                let Some(def) = defs.iter().find(|def| def.id == page.id) else { continue };
                for (part, keys) in &def.finds {
                    for key in *keys {
                        let title = t!(key);
                        if title != page.label && matches(&title) {
                            rows.push(hit(*part, title, format!("{} · {}", module.label, page.label), true));
                        }
                    }
                }
            }
        }
    }
    pages.append(&mut rows);
    pages
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nav::modules;

    #[test]
    fn a_word_finds_pages_before_rows() {
        let defs = [PageDef::program("appearance", |_, _| unreachable!())
            .finds("accent", &["settings.palette.accent", "settings.wallpaper.blur"])];
        let (game, general) = (modules::of_game("endfield"), modules::general());
        let look = |query| find(query, [(Scope::Game, &game), (Scope::General, &general)], &defs);
        let accent = look("强调");
        assert_eq!((accent.len(), accent[0].page, accent[0].part), (1, "appearance", "accent"));
        // The module's name counts, so a loader brings up all of its pages.
        assert_eq!(look("efmr 按键")[0].page, "efmr-hotkeys");
        assert_eq!(look("外观")[0].part, "");
        assert_eq!(look("waiguan")[0].page, "appearance");
        assert!(look("  ").is_empty());
    }
}
