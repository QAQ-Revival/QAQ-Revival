//! The Mods themselves, as pictures or as rows, and what stands there while there are none.

use qaqr_core::{
    api::mods::Mod,
    view::{collections::Collection, sections, switches::SwitchState},
};
use qaqr_ui::prelude::*;

use super::{Look, ModsView};
use crate::mods::menu;

/// Cards are at least this wide, so that three fit in the smallest window, and this much higher
/// than wide.
const CARD_WIDTH: Pixels = px(180.);
const CARD_ASPECT: f32 = 1.26;
const ROW_HEIGHT: Pixels = px(58.);
/// The area below the last Mod that more can be dropped on.
pub(super) const IMPORT_HEIGHT: Pixels = px(52.);

/// Everything a card or a row shows of a Mod.
struct Shown {
    name: SharedString,
    title: SharedString,
    note: Option<SharedString>,
    picture: Option<Picture>,
    badges: Vec<Badge>,
    state: SwitchState,
    hint: Option<SharedString>,
    selected: bool,
    chosen: Option<bool>,
    pinned: bool,
    has_versions: bool,
}

impl ModsView {
    pub(super) fn content(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bar = self.bar(cx);
        let notices = self.notices(cx);
        let mods = self.mods.read(cx);
        let count = mods.cards().len();
        let page = ScrollPage::new("mods-page").corner(radius::ISLAND - px(1.)).bar(bar);
        // At the lower edge they come and go without moving a card away from the pointer.
        let page = if notices.is_empty() {
            page
        } else {
            page.footer(div().flex().flex_col().gap(px(8.)).children(notices))
        };
        if !mods.is_loaded() && mods.error().is_none() {
            return self.placeholders(page);
        }
        if count == 0 {
            let empty = self.empty(cx);
            return page.body(move |insets, _, _| {
                div().size_full().pt(insets.top).flex().items_center().justify_center().child(empty)
            });
        }
        match self.look {
            Look::Pictures => {
                let grid = VirtualGrid::new("mods", &self.items, count, cx.processor(Self::card))
                    .min_width(CARD_WIDTH)
                    .aspect(CARD_ASPECT);
                let grid = self.with_behaviour(grid, cx);
                page.body(move |insets, _, _| grid.top(insets.top).bottom(insets.bottom + px(16.)))
            }
            Look::Rows => {
                let rows = VirtualList::new("mods", &self.items, count, cx.processor(Self::row)).item_height(ROW_HEIGHT);
                let rows = self.with_behaviour(rows, cx);
                page.body(move |insets, _, _| rows.top(insets.top).bottom(insets.bottom + px(8.)))
            }
        }
    }

    /// Keys, dragging and what follows the last Mod, the same for pictures and rows.
    fn with_behaviour<K: 'static>(
        &mut self,
        items: qaqr_ui::collection::Virtual<K>,
        cx: &mut Context<Self>,
    ) -> qaqr_ui::collection::Virtual<K> {
        let mods = self.mods.read(cx);
        let current = mods.selected().and_then(|item| mods.position(&item.name));
        let footer = self.import_area(cx);
        let all = self.mods.clone();
        items
            .key(cx.processor(|this, item: usize, _, cx| {
                let mods = this.mods.read(cx);
                match mods.card(item) {
                    Some((_, Some(collection))) => collection.identity.clone(),
                    Some((item, None)) => item.name.clone(),
                    None => String::new(),
                }
            }))
            .current(current)
            .on_select(cx.listener(|this, item: &usize, window, cx| this.pick(*item, window.modifiers(), cx)))
            .on_open(cx.listener(|this, _: &usize, _, cx| {
                this.details_open = !this.details_open;
                cx.notify();
            }))
            .on_toggle(cx.listener(|this, item: &usize, _, cx| this.switch(*item, cx)))
            .on_select_all(move |_, cx| all.update(cx, |mods, cx| mods.choose_all(cx)))
            .draggable(cx.processor(|this, item: usize, _, cx| this.lift(item, cx)))
            .on_move(cx.listener(|this, moved: &Moved, _, cx| {
                this.mods.update(cx, |mods, cx| mods.move_cards(&moved.items, moved.before, cx));
            }))
            .footer(footer)
    }

    fn name_of(&self, card: usize, cx: &App) -> Option<SharedString> {
        self.mods.read(cx).card(card).map(|(item, _)| item.name.clone().into())
    }

    /// A click, or a step of the keyboard.
    fn pick(&mut self, card: usize, modifiers: Modifiers, cx: &mut Context<Self>) {
        let Some(name) = self.name_of(card, cx) else { return };
        self.mods.update(cx, |mods, cx| {
            if mods.is_choosing() || modifiers.secondary(cx) || modifiers.shift {
                mods.choose(name, modifiers, cx);
            } else {
                mods.select(Some(name), cx);
            }
        });
        if !self.details_open && !modifiers.modified() {
            self.details_open = true;
            cx.notify();
        }
    }

    fn switch(&mut self, card: usize, cx: &mut Context<Self>) {
        if let Some(name) = self.name_of(card, cx) {
            self.mods.update(cx, |mods, cx| mods.switch(&name, cx));
        }
    }

    /// A dragged card carries its Mod, or all chosen ones when it is one of them.
    fn lift(&mut self, card: usize, cx: &mut Context<Self>) -> Lift {
        let mods = self.mods.read(cx);
        let Some(name) = self.name_of(card, cx) else { return Lift::one(card) };
        if mods.is_choosing() && mods.chosen().contains(&name) {
            let names = mods.chosen_in_order();
            let cards = names.iter().filter_map(|name| mods.position(name)).collect();
            Lift::many(cards).with(names)
        } else {
            Lift::one(card).with(vec![name])
        }
    }

    fn shown(&self, card: usize, cx: &App) -> Option<Shown> {
        let mods = self.mods.read(cx);
        let (item, collection) = mods.card(card)?;
        let state = mods.state(item);
        let name = SharedString::from(item.name.clone());
        Some(Shown {
            title: mods.short_title(item),
            note: note(mods.mods(), item, collection),
            picture: mods.cover(item),
            badges: badges(item, collection, state, mods.has_mixed_loaders()),
            hint: hint(item, state),
            selected: mods.selected().is_some_and(|selected| selected.name == item.name),
            chosen: mods.is_choosing().then(|| mods.chosen().contains(&name)),
            pinned: item.pinned,
            has_versions: collection.is_some(),
            state,
            name,
        })
    }

    fn switch_of(&self, card: usize, shown: &Shown, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let control = Switch::new("switch", shown.state.on)
            .disabled(shown.state.dormant)
            .on_change(cx.listener(move |this, _: &bool, _, cx| this.switch(card, cx)));
        div()
            .id("switch-place")
            .when_some(shown.hint.clone(), |place, hint| place.tooltip(qaqr_ui::label::tooltip(hint)))
            .child(control)
    }

    /// What can be done with one Mod, for the pointer resting on it.
    fn actions_of(&self, shown: &Shown, on_image: bool, cx: &mut Context<Self>) -> Vec<IconButton> {
        let button = |id: &'static str, icon: Lucide, label: String| {
            let button = IconButton::new(id, icon, label).small();
            if on_image { button.on_image() } else { button }
        };
        let (pinned, name) = (shown.pinned, shown.name.clone());
        let pin = if pinned { "characters.actions.unpin" } else { "characters.actions.pinShort" };
        let mut actions = Vec::new();
        if shown.has_versions {
            let name = shown.name.clone();
            actions.push(button("versions", Lucide::Layers, t!("mods.collections.versionHeading")).menu(view_menu(
                cx,
                move |this, _, cx| menu::version_menu(&this.mods, &name, cx),
            )));
        }
        actions.push(
            button("pin", if pinned { Lucide::PinOff } else { Lucide::Pin }, t!(pin)).on_click(cx.listener({
                let name = name.clone();
                move |this, _, _, cx| this.mods.update(cx, |mods, cx| mods.pin(&name, !pinned, cx))
            })),
        );
        actions.push(button("more", Lucide::Ellipsis, t!("common.actions.more")).menu(view_menu(
            cx,
            move |this, window, cx| menu::mod_menu(&this.mods, &name, Menu::new(), window, cx),
        )));
        actions
    }

    fn card(&mut self, card: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(shown) = self.shown(card, cx) else { return div().into_any_element() };
        let actions = self.actions_of(&shown, true, cx);
        let trailing = shown.chosen.is_none().then(|| self.switch_of(card, &shown, cx));
        let mut cover = CoverCard::new("card", shown.title.clone())
            .lines(2)
            .selected(shown.selected && shown.chosen.is_none())
            .disabled(shown.state.dormant)
            .choosing(shown.chosen)
            .on_choose(cx.listener(move |this, _: &bool, _, cx| this.pick(card, Modifiers::default(), cx)))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| this.pick(card, event.modifiers(), cx)));
        if let Some(picture) = shown.picture {
            cover = cover.picture(picture.focus(0.5, 0.18));
        }
        if let Some(note) = shown.note {
            cover = cover.note(note);
        }
        for badge in shown.badges {
            cover = cover.badge(badge.on_image());
        }
        for action in actions {
            cover = cover.action(action);
        }
        if let Some(trailing) = trailing {
            cover = cover.trailing(trailing);
        }
        self.with_menu(cover, shown.name, cx)
    }

    fn row(&mut self, card: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(shown) = self.shown(card, cx) else { return div().into_any_element() };
        let actions = self.actions_of(&shown, false, cx);
        let trailing = shown.chosen.is_none().then(|| self.switch_of(card, &shown, cx));
        let mut row = ThumbRow::new("row", shown.title.clone())
            .thumb(px(44.), 1.32)
            .selected(shown.selected && shown.chosen.is_none())
            .disabled(shown.state.dormant)
            .choosing(shown.chosen)
            .on_choose(cx.listener(move |this, _: &bool, _, cx| this.pick(card, Modifiers::default(), cx)))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| this.pick(card, event.modifiers(), cx)));
        row = match shown.picture {
            Some(picture) => row.picture(picture.focus(0.5, 0.18)),
            None => row.icon(Lucide::Image),
        };
        if let Some(note) = shown.note {
            row = row.note(note);
        }
        for badge in shown.badges {
            row = row.badge(badge);
        }
        for action in actions {
            row = row.action(action);
        }
        if let Some(trailing) = trailing {
            row = row.trailing(trailing);
        }
        self.with_menu(row, shown.name, cx)
    }

    fn with_menu(&self, element: impl IntoElement, name: SharedString, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("item")
            .size_full()
            .context_menu(view_menu(cx, move |this, window, cx| {
                let mods = this.mods.read(cx);
                if mods.is_choosing() && mods.chosen().contains(&name) {
                    menu::chosen_menu(&this.mods, window, cx)
                } else {
                    menu::mod_menu(&this.mods, &name, Menu::new(), window, cx)
                }
            }))
            .child(element)
            .into_any_element()
    }

    /// Below the last Mod: where more come from.
    fn import_area(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let mods = self.mods.read(cx);
        let target = mods.open_section_definition().map(sections::import_target_name).unwrap_or_default();
        // The list keeps its own padding around it, so it has the edges of the cards above.
        div().child(
            div()
                .id("import")
                .h(IMPORT_HEIGHT)
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .rounded(radius::CARD)
                .border_1()
                .border_dashed()
                .border_color(tokens.line_strong)
                .text_size(text::SMALL)
                .text_color(tokens.fg3)
                .cursor_pointer()
                .hover(|style| style.bg(tokens.hover).text_color(tokens.fg2))
                .tooltip(qaqr_ui::label::tooltip(t!(
                    "mods.library.supportedTypesHint",
                    activeAppearanceImportTargetName = target
                )))
                .on_click(cx.listener(|this, _, _, cx| this.import(cx)))
                .child(icon(Lucide::Plus, px(15.), tokens.fg3))
                .child(t!("desktop.mods.importArea")),
        )
    }

    fn empty(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mods = self.mods.read(cx);
        if let Some(error) = mods.error().filter(|_| mods.mods().is_empty()) {
            let text = t!("mods.library.loadFailed", modsLoadError = format!("：{error}"));
            return InlineError::new(text)
                .busy(mods.is_reading())
                .on_retry({
                    let mods = self.mods.clone();
                    move |_, cx| mods.update(cx, |mods, cx| mods.reload(cx))
                })
                .into_any_element();
        }
        if mods.is_filtered() {
            return EmptyState::new(Lucide::SearchX, t!("mods.library.noMatchingMods"))
                .action(Button::new("clear", t!("mods.library.clearFilters")).on_click(cx.listener(
                    |this, _, _, cx| this.mods.update(cx, |mods, cx| mods.clear_filters(cx)),
                )))
                .into_any_element();
        }
        let section = mods.open_section_definition().map(sections::name).unwrap_or_default();
        let base = mods.section().as_ref() == qaqr_core::characters::skins::BASE_APPEARANCE_SECTION_ID;
        let hint = if base { "mods.sections.detectOnDropHint" } else { "mods.sections.currentSectionDropHint" };
        EmptyState::new(Lucide::Shirt, t!("mods.library.emptySection", activeAppearanceSectionName = section))
            .detail(t!(hint))
            .action(
                Button::new("add-first", t!("desktop.mods.add"))
                    .primary()
                    .icon(Lucide::Plus)
                    .on_click(cx.listener(|this, _, _, cx| this.import(cx))),
            )
            .into_any_element()
    }

    /// The places of the Mods until the list was read for the first time.
    fn placeholders(&self, page: ScrollPage) -> ScrollPage {
        match self.look {
            Look::Pictures => {
                let grid = VirtualGrid::new("places", &self.items, 12, |_, _, _| Skeleton::new().fill().corner(radius::CARD))
                    .min_width(CARD_WIDTH)
                    .aspect(CARD_ASPECT);
                page.body(move |insets, _, _| grid.top(insets.top))
            }
            Look::Rows => {
                let rows = VirtualList::new("places", &self.items, 14, |_, _, _| {
                    div().size_full().p(px(6.)).child(Skeleton::new().height(px(44.)).corner(radius::CONTROL))
                });
                page.body(move |insets, _, _| rows.item_height(ROW_HEIGHT).top(insets.top))
            }
        }
    }
}

/// The line below a name: the version a card shows, or the user's notes.
fn note(mods: &[Mod], item: &Mod, collection: Option<&Collection>) -> Option<SharedString> {
    if let Some(collection) = collection {
        let mut variants = collection.variants.iter();
        let shown = variants.find(|variant| mods.get(variant.index).is_some_and(|other| other.name == item.name));
        return shown.map(|variant| variant.label().into());
    }
    let notes = item.notes.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(notes.to_owned().into())
}

fn badges(item: &Mod, collection: Option<&Collection>, state: SwitchState, tell_loader: bool) -> Vec<Badge> {
    let mut badges = Vec::new();
    if state.pending {
        badges.push(Badge::new(t!("desktop.mods.pending")).tone(Tone::Warning).icon(Lucide::TriangleAlert));
    } else if state.on && item.has_conflict() {
        badges.push(Badge::new(t!("desktop.mods.conflict")).tone(Tone::Warning).icon(Lucide::TriangleAlert));
    }
    if let Some(label) = item.loader_label.clone().filter(|_| tell_loader) {
        badges.push(Badge::new(label));
    }
    if let Some(collection) = collection {
        badges.push(Badge::new(collection.variants.len().to_string()).icon(Lucide::Layers));
    }
    if item.pinned {
        badges.push(Badge::mark(Lucide::Pin, t!("mods.status.pinned")));
    }
    if item.marked {
        badges.push(Badge::mark(Lucide::Bookmark, t!("mods.marked.marked")).tone(Tone::Accent));
    }
    badges
}

/// Why a switch does not simply say on or off.
fn hint(item: &Mod, state: SwitchState) -> Option<SharedString> {
    if state.dormant {
        let loader = item.loader_label.as_deref().unwrap_or_default();
        return Some(t!("mods.loaders.dormantHint", loader = loader).into());
    }
    state.pending.then(|| t!("mods.conflicts.awaitingConfirmation").into())
}
