//! The left list: categories of the site, then the characters with their portraits.

use qaqr_core::{
    api::sites::CharacterCategory,
    view::downloads::{character_matches, character_name, compact_number},
};
use qaqr_ui::{card::ThumbRow, collection::VirtualList, prelude::*};

use super::{BananaView, SOURCE, command};
use crate::sites::art::art;

/// Shorter lists are seen at a glance.
const SEARCHABLE: usize = 14;

/// A line of the list.
enum Line {
    /// Everything there is.
    All,
    Category(usize),
    Character(usize),
}

impl BananaView {
    fn characters(&self) -> &[CharacterCategory] {
        self.categories.characters.as_ref().map(|branch| &*branch.items).unwrap_or_default()
    }

    pub(super) fn search_rail(&mut self) {
        let query = self.rail_typed.trim().to_lowercase();
        let lines = self.lines.iter().enumerate();
        self.shown_lines =
            lines.filter(|(_, line)| line.name.to_lowercase().contains(&query)).map(|(index, _)| index).collect();
        let characters = self.characters().iter().enumerate();
        self.shown_characters =
            characters.filter(|(_, item)| character_matches(item, &query)).map(|(index, _)| index).collect();
    }

    /// `All` is there as long as nothing is searched for.
    fn leading(&self) -> usize {
        usize::from(self.rail_typed.trim().is_empty())
    }

    fn line(&self, item: usize) -> Line {
        let Some(item) = item.checked_sub(self.leading()) else { return Line::All };
        match self.shown_lines.get(item) {
            Some(index) => Line::Category(*index),
            None => Line::Character(self.shown_characters.get(item - self.shown_lines.len()).copied().unwrap_or(0)),
        }
    }

    fn category_of(&self, item: usize) -> u64 {
        match self.line(item) {
            Line::All => 0,
            Line::Category(index) => self.lines[index].id,
            Line::Character(index) => self.characters().get(index).map_or(0, |item| item.category.id),
        }
    }

    pub(super) fn render_rail(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let categories = self.leading() + self.shown_lines.len();
        let characters = self.shown_characters.len();
        let mut sections = vec![categories];
        if characters > 0 {
            sections.push(characters);
        }
        let count = categories + characters;
        let current = (0..count).find(|item| self.category_of(*item) == self.category);
        let searchable = self.lines.len() + self.characters().len() >= SEARCHABLE;
        let list = VirtualList::new(
            "categories",
            &self.rail_scroll,
            count,
            cx.processor(|this, item: usize, _, cx| this.rail_row(item, cx)),
        )
        .heights(move |item, _, _| if item < categories { px(34.) } else { px(44.) })
        .sections(
            sections,
            px(38.),
            cx.processor(|_, section: usize, _, cx| {
                let text = if section == 0 {
                    t!("downloads.gamebanana.category")
                } else {
                    t!("desktop.downloads.characters")
                };
                div()
                    .size_full()
                    .pl(px(8.))
                    .flex()
                    .items_center()
                    .text_size(text::SMALL)
                    .text_color(cx.tokens().fg3)
                    .child(text)
            }),
        )
        .key(cx.processor(|this, item: usize, _, _| this.category_of(item)))
        .current(current)
        .on_select(cx.listener(|this, item: &usize, _, cx| this.choose_category(this.category_of(*item), cx)));
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(searchable, |rail| {
                rail.child(
                    div().px(px(12.)).pt(px(12.)).pb(px(4.)).child(
                        // Ctrl+F belongs to the search of the content.
                        TextField::new("categories", self.rail_typed.clone())
                            .icon(Lucide::Search)
                            .clearable()
                            .escape_clears()
                            .small()
                            .placeholder(t!("desktop.downloads.searchCategories"))
                            .on_change(cx.listener(|this, text: &SharedString, _, cx| {
                                this.rail_typed = text.clone();
                                this.search_rail();
                                this.rail_scroll.scroll_to_top();
                                cx.notify();
                            })),
                    ),
                )
            })
            .child(div().flex_1().min_h_0().child(list))
            // The wall explains a verification itself.
            .when_some(self.uncategorized.as_ref().filter(|failure| failure.verify.is_none()), |rail, failure| {
                rail.child(
                    div().p(px(12.)).child(
                        InlineError::new(failure.message.clone())
                            .on_retry(command(cx, |this, cx| this.load_categories(cx))),
                    ),
                )
            })
    }

    fn rail_row(&mut self, item: usize, cx: &mut Context<Self>) -> AnyElement {
        let id = self.category_of(item);
        let chosen = id == self.category;
        let choose = cx.listener(move |this, _, _, cx| this.choose_category(id, cx));
        match self.line(item) {
            Line::All => ThumbRow::new("category", t!("downloads.gamebanana.allCategories"))
                .selected(chosen)
                .on_click(choose)
                .into_any_element(),
            Line::Category(index) => {
                let line = &self.lines[index];
                let row = ThumbRow::new("category", line.name.clone())
                    .trailing(compact_number(line.count))
                    .selected(chosen)
                    .on_click(choose);
                div().size_full().pl(px(14. * line.depth as f32)).child(row).into_any_element()
            }
            Line::Character(index) => {
                let Some(character) = self.characters().get(index) else { return div().into_any_element() };
                let portrait = match &character.avatar {
                    Some(cover) => Picture::source(cover),
                    None => art(SOURCE, &self.game_id, &character.category.icon),
                };
                ThumbRow::new("category", character_name(character).to_owned())
                    .picture(portrait.focus(0.5, 0.1))
                    .thumb(px(32.), 1.)
                    .trailing(compact_number(character.category.count))
                    .selected(chosen)
                    .on_click(choose)
                    .into_any_element()
            }
        }
    }

    /// What the chosen category is called.
    pub(super) fn category_name(&self) -> Option<String> {
        if self.category == 0 {
            return None;
        }
        let character = self.characters().iter().find(|item| item.category.id == self.category);
        character
            .map(|item| character_name(item).to_owned())
            .or_else(|| self.lines.iter().find(|line| line.id == self.category).map(|line| line.name.clone()))
    }
}
