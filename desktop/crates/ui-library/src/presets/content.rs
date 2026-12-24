//! What is in a preset: its characters with their Mods, and what using it would change.

use qaqr_core::{
    games::{arknights::view::listed::Tab, definitions::ARKNIGHTS},
    view::{
        dates,
        presets::{Change, Entry},
    },
};
use qaqr_ui::{prelude::*, session::LibraryTarget};

use crate::overview::{CoverShape, PortraitCard, cover_grid, library_tabs};

use super::{
    Preset, create,
    model::{entries, remove_mod},
    mod_count, name,
    page::{Filter, PresetsPage, Shown},
};

/// The height of the bar with the title and that of the filters below it.
const BAR: Pixels = px(64.);
const FILTERS: Pixels = px(48.);

/// Why the shown preset cannot be used, in the place of the filters.
fn warning(text: String, tokens: &Tokens) -> impl IntoElement + use<> {
    div()
        .id("warning")
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(icon(Lucide::TriangleAlert, px(15.), tokens.warning))
        .child(div().min_w_0().truncate().text_size(text::SMALL).text_color(tokens.fg2).child(text.clone()))
        .tooltip(qaqr_ui::label::tooltip(text))
}

impl PresetsPage {
    /// The title with the search and the main action.
    fn head(&self, preset: Option<&Preset>, searched: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let presets = self.presets.read(cx);
        let title = preset.map_or_else(|| t!("desktop.presets.current").into(), name);
        let note = match preset {
            None => Some(t!("desktop.presets.currentNote")),
            Some(preset) if preset.is_built_in => Some(t!("settings.presets.noModHint")),
            Some(preset) => Some(preset.description.clone()).filter(|note| !note.is_empty()).or_else(|| {
                let date = dates::written(preset.updated_at.as_deref()?);
                Some(t!("settings.presets.updatedAt", date = date))
            }),
        };
        let active = preset.is_some_and(|preset| presets.active_id() == Some(&preset.id));
        let applying = preset.is_some_and(|preset| presets.applying() == Some(&preset.id));
        let blocked = presets.applying().is_some() && !applying;
        let other = preset.and_then(|preset| self.other_loader(preset, cx));
        let loader = presets.primary().and_then(|_| {
            let preset = preset.filter(|preset| !preset.is_built_in)?;
            Some(match &preset.primary_loader {
                Some(loader) => Badge::new(loader.to_uppercase()),
                None => Badge::new(t!("mods.presets.chooseLoader")).tone(Tone::Warning),
            })
        });
        let nothing = preset.is_none() && self.contents.characters.is_empty();
        let action = match preset {
            None => Button::new("save", t!("desktop.presets.saveCurrent"))
                .icon(Lucide::Plus)
                .disabled(nothing)
                .on_click(|_, window, cx| create(window, cx)),
            Some(preset) => {
                let id = preset.id.clone();
                let label = if applying { t!("settings.presets.applying") } else { t!("common.actions.apply") };
                Button::new("apply", label)
                    .icon(Lucide::Check)
                    .loading(applying)
                    .disabled(blocked || other.is_some())
                    .on_click(move |_, window, cx| super::apply(&id, window, cx))
            }
        };
        let more = preset.filter(|preset| !preset.is_built_in).map(|preset| {
            let (id, label) = (preset.id.clone(), t!("settings.presets.moreNamed", name = preset.name));
            IconButton::new("more", Lucide::Ellipsis, label).menu(move |_, cx| entries(Menu::new(), &id, cx))
        });
        div()
            .h(BAR)
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(theme::FONT_DISPLAY)
                                    .text_size(text::TITLE)
                                    .line_height(px(26.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .children(loader)
                            .when(active, |title| title.child(Badge::new(t!("settings.presets.active")).tone(Tone::Accent))),
                    )
                    .children(note.map(|note| {
                        div()
                            .id("note")
                            .truncate()
                            .line_height(px(18.))
                            .text_size(text::SMALL)
                            .text_color(tokens.fg3)
                            .tooltip(qaqr_ui::label::tooltip(note.clone()))
                            .child(note)
                    })),
            )
            .when(searched, |head| head.child(self.search_field(cx)))
            .children(more)
            .child(action)
    }

    fn search_field(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        SearchField::new("search", self.search.clone())
            .small()
            .width(px(200.))
            .placeholder(t!("settings.persist.searchCharactersPlaceholder"))
            .on_change(cx.listener(|this, text: &SharedString, _, cx| {
                this.search = text.clone();
                this.grid.scroll_to_top();
                this.list_mods(cx);
                cx.notify();
            }))
    }

    /// What is in the preset, and what using it switches.
    fn filters(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (contents, tokens) = (self.contents.clone(), cx.tokens().clone());
        let own = contents.keep + contents.on;
        let same = contents.on + contents.off == 0;
        let choice = Segmented::new("filter", self.filter)
            .small()
            .option(Filter::Contents, t!("desktop.presets.contents"))
            .count(own.to_string())
            .disabled(own == 0)
            .option(Filter::On, t!("desktop.presets.turnsOn"))
            .count(contents.on.to_string())
            .disabled(contents.on == 0)
            .option(Filter::Off, t!("desktop.presets.turnsOff"))
            .count(contents.off.to_string())
            .disabled(contents.off == 0)
            .on_change(cx.listener(|this, filter: &Filter, _, cx| {
                this.filter = *filter;
                this.grid.scroll_to_top();
                this.list_mods(cx);
                cx.notify();
            }));
        let note = same.then(|| {
            let note = div().min_w_0().truncate().text_size(text::SMALL).text_color(tokens.fg3);
            note.child(t!("desktop.presets.same"))
        });
        div().min_w_0().flex().items_center().gap(px(12.)).children(note).child(choice)
    }

    /// The tabs of the library page.
    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tabs = library_tabs(self.library.read(cx), self.tab.clone());
        tabs.on_change(cx.listener(|this, tab: &Option<SharedString>, _, cx| {
            this.tab = tab.clone();
            this.grid.scroll_to_top();
            this.list_mods(cx);
            cx.notify();
        }))
    }

    fn card(&mut self, character: &SharedString, entry: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let installed = self.installed(character, cx);
        let found = installed.as_ref().and_then(|mods| mods.get(&entry.mod_name)).cloned();
        let missing = installed.is_some() && found.is_none();
        let title = found.as_ref().map_or(&entry.mod_name, |item| &item.display_name);
        let cover = found.as_ref().and_then(|item| self.cover(character, item, cx));
        let conflict = entry.change == Change::Keep
            && self.contents.on + self.contents.off == 0
            && self.conflicts.contains(&(character.to_string(), entry.mod_name.clone()));
        // A Mod without a picture has that of its character.
        let library = self.library.read(cx);
        let own = library.character(character);
        let cover = cover.or_else(|| own.and_then(|own| own.cover.clone()));
        let mut card = PortraitCard::new("mod", title.clone())
            .note(character.clone())
            .cover(cover.as_ref())
            .symbol(own.and_then(|own| library.symbol(own)))
            .faded(missing);
        if missing {
            card = card.mark(Badge::new(t!("desktop.presets.missing")).icon(Lucide::CircleQuestionMark).on_image());
        } else if entry.change == Change::On && self.filter == Filter::Contents {
            card = card.mark(Badge::new(t!("desktop.presets.turnsOn")).icon(Lucide::Plus).on_image());
        }
        if conflict {
            let badge = Badge::new(t!("desktop.presets.conflict")).tone(Tone::Warning);
            card = card.mark(badge.icon(Lucide::TriangleAlert).on_image());
        }
        if let Some(loader) = &entry.loader {
            card = card.mark(Badge::new(loader.clone()).on_image());
        }
        let target = LibraryTarget {
            character: Some(character.clone()),
            game_mod: (!missing).then(|| entry.mod_name.clone().into()),
            ..Default::default()
        };
        let opened = target.clone();
        let card = card.on_click(move |_, _, cx| session::open(Route::Library(opened.clone()), cx));
        // Mods of other loaders are recorded with their state and only change as a whole.
        let preset = match &self.shown {
            Shown::Preset(id) if entry.change != Change::Off && entry.loader.is_none() => Some(id.clone()),
            _ => None,
        };
        let (character, name) = (character.clone(), entry.mod_name.clone());
        div()
            .id("card")
            .size_full()
            .child(card)
            .context_menu(move |_, _| {
                let target = target.clone();
                let open = MenuItem::new(t!("settings.persist.openModDetails"))
                    .icon(Lucide::ArrowUpRight)
                    .on_click(move |_, _, cx| session::open(Route::Library(target.clone()), cx));
                let menu = Menu::new().item(open);
                let Some(id) = preset.clone() else { return menu };
                let (character, name) = (character.clone(), name.clone());
                let remove = MenuItem::new(t!("desktop.presets.remove")).icon(Lucide::Minus);
                menu.item(remove.on_click(move |_, _, cx| remove_mod(&id, &character, &name, cx)))
            })
            .into_any_element()
    }

    fn mods(&self, top: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let (listed, keys) = (self.listed.clone(), self.listed.clone());
        let cards = VirtualGrid::new(
            "contents",
            &self.grid,
            listed.len(),
            cx.processor(move |this, item: usize, _, cx| {
                let (character, entry) = &listed[item];
                this.card(character, entry, cx)
            }),
        )
        .top(top)
        .key(move |item, _, _| {
            let (character, entry) = &keys[item];
            (character.clone(), entry.mod_name.clone(), entry.loader.clone())
        });
        let game = self.library.read(cx).game_id();
        let cards = cover_grid(cards, game);
        // What Arknights has beside its operators is wide.
        let is_wide = game == ARKNIGHTS && self.tab.as_ref().is_some_and(|tab| **tab != *Tab::Operators.as_str());
        let cards = if is_wide { cards.min_width(px(208.)).aspect(CoverShape::Wide.aspect()) } else { cards };
        cards.into_any_element()
    }

    pub(super) fn render_content(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let preset = self.preset(cx).cloned();
        let other = preset.as_ref().and_then(|preset| self.other_loader(preset, cx));
        let compared = preset.is_some() && other.is_none() && self.now().is_some();
        let failed = match &self.current {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        let empty = self.contents.characters.is_empty();
        let second = other.is_some() || !empty;
        let top = BAR + if second { FILTERS } else { px(0.) };
        let head = self.head(preset.as_ref(), !empty, cx).into_any_element();
        let side = match other {
            Some((owner, current)) => {
                Some(warning(t!("mods.presets.wrongLoader", owner = owner, current = current), &tokens).into_any_element())
            }
            None => (compared && !empty).then(|| self.filters(cx).into_any_element()),
        };
        let filters = second.then(|| {
            let row = div().h(FILTERS).pb(px(12.)).flex().items_center().gap(px(12.));
            row.when(!empty, |row| row.child(self.tabs(cx))).child(div().flex_1()).children(side)
        });
        let middle = |child: AnyElement| {
            let place = div().size_full().pt(top).px(px(24.)).flex().flex_col().items_center().justify_center();
            place.child(child).into_any_element()
        };
        let body = if !self.listed.is_empty() {
            self.mods(top, cx)
        } else if !empty {
            middle(EmptyState::new(Lucide::SearchX, t!("common.status.noResults")).into_any_element())
        } else if let Some(error) = failed.clone().filter(|_| preset.is_none()) {
            let retry = cx.entity().downgrade();
            middle(
                InlineError::new(error)
                    .on_retry(move |_, cx| {
                        let _ = retry.update(cx, |this, cx| this.read_current(cx));
                    })
                    .into_any_element(),
            )
        } else if self.current.is_none() && preset.as_ref().is_none_or(|preset| mod_count(preset) == 0) {
            middle(Spinner::new().color(tokens.fg3).into_any_element())
        } else {
            let text = match &preset {
                None => t!("desktop.presets.nothingOn"),
                Some(preset) if preset.is_built_in => t!("desktop.presets.nothingOn"),
                Some(_) => t!("mods.presets.noMods"),
            };
            middle(EmptyState::new(Lucide::Layers, text).into_any_element())
        };
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(body)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .rounded_t(radius::ISLAND - px(1.))
                    .bar(&tokens)
                    .border_b_1()
                    .border_color(tokens.line)
                    .px(px(16.))
                    .child(head)
                    .children(filters),
            )
    }
}
