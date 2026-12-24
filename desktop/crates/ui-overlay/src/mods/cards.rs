//! One Mod, as a card with its picture or as a row.

use qaqr_core::{mods::library::Mod, overlay::window::{self as rules, Panel}, view::{collections::Collection, names, switches::SwitchState}};
use qaqr_ui::prelude::*;
use qaqr_ui_library::mods::{CharacterMods, mod_menu, version_menu};

use super::{Layout, ModsPage};
use crate::chrome::DOCK;

/// What a card needs to know about its Mod, taken out so that drawing borrows nothing.
struct Shown {
    name: SharedString,
    title: SharedString,
    picture: Option<Picture>,
    /// How many versions the card stands for, and the one it shows.
    versions: Option<usize>,
    version: SharedString,
    loader: Option<SharedString>,
    is_on_screen: bool,
    is_selected: bool,
    is_pinned: bool,
    is_marked: bool,
    has_conflict: bool,
    switch: SwitchState,
}

impl ModsPage {
    fn shown(&self, card: usize, cx: &App) -> Option<(Entity<CharacterMods>, Shown)> {
        let entity = self.mods.clone()?;
        let mods = entity.read(cx);
        let (item, collection) = mods.card(card)?;
        let version = collection.and_then(|collection| {
            let own = |index: usize| mods.mods().get(index).is_some_and(|other| other.name == item.name);
            collection.variants.iter().find(|variant| own(variant.index)).map(|variant| variant.label())
        });
        let shown = Shown {
            name: item.name.clone().into(),
            title: title(item, collection, &self.character_names),
            picture: mods.cover(item),
            versions: collection.map(|collection| collection.variants.len()),
            version: version.unwrap_or_default().into(),
            // The current loader's Mods are what one expects; only the others need their name.
            loader: item.loader_label.clone().filter(|_| item.companion).map(Into::into),
            is_on_screen: self.state.read(cx).mods_on_screen(mods.character()).any(|name| name == item.name),
            is_selected: mods.selected().is_some_and(|selected| selected.name == item.name),
            is_pinned: item.pinned,
            is_marked: item.marked,
            has_conflict: item.has_conflict() && (item.enabled || item.pending_enabled),
            switch: mods.state(item),
        };
        Some((entity, shown))
    }

    /// The selection means something while its details are shown or the keyboard moves it.
    pub(super) fn shows_selection(&self, window: &Window, cx: &App) -> bool {
        self.state.read(cx).side() == Some(Panel::Detail) || self.grid.focus_handle().is_focused(window)
    }

    pub(super) fn card(&mut self, card: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((mods, mut shown)) = self.shown(card, cx) else { return div().into_any_element() };
        let id = ElementId::Name(shown.name.clone());
        let name = shown.name.clone();
        let mut drawn = CoverCard::new(id, shown.title.clone())
            .lines(2)
            .empty(Lucide::Package)
            .selected(shown.is_selected && self.shows_selection(window, cx))
            .disabled(shown.switch.dormant)
            .trailing(switch(&mods, &shown))
            .action(mark(&mods, &shown).on_image())
            .on_click(cx.listener(move |this, _, _, cx| this.choose(&name, cx)));
        if let Some(picture) = shown.picture.take() {
            drawn = drawn.picture(picture.focus(0.5, 0.12));
        }
        for badge in badges(&shown) {
            drawn = drawn.badge(badge.on_image());
        }
        if let Some(chip) = versions(&mods, &shown, true, cx) {
            drawn = drawn.badge(chip);
        }
        framed(drawn, &mods, &shown).into_any_element()
    }

    pub(super) fn row(&mut self, card: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((mods, mut shown)) = self.shown(card, cx) else { return div().into_any_element() };
        let id = ElementId::Name(shown.name.clone());
        let name = shown.name.clone();
        let mut drawn = ThumbRow::new(id, shown.title.clone())
            .thumb(px(52.), 1.)
            .icon(Lucide::Package)
            .selected(shown.is_selected && self.shows_selection(window, cx))
            .disabled(shown.switch.dormant)
            .trailing(switch(&mods, &shown))
            .action(mark(&mods, &shown))
            .on_click(cx.listener(move |this, _, _, cx| this.choose(&name, cx)));
        if let Some(picture) = shown.picture.take() {
            drawn = drawn.picture(picture.focus(0.5, 0.12));
        }
        for badge in badges(&shown) {
            drawn = drawn.badge(badge);
        }
        if let Some(chip) = versions(&mods, &shown, false, cx) {
            drawn = drawn.badge(chip);
        }
        framed(drawn, &mods, &shown).into_any_element()
    }
}

/// The name of a Mod. One that stands for several versions is called as they all are.
fn title(item: &Mod, collection: Option<&Collection>, character_names: &[String]) -> SharedString {
    match collection {
        Some(collection) if !item.custom_display_name => collection.name.clone().into(),
        _ => names::without_character(&item.display_name, character_names).to_owned().into(),
    }
}

/// The card with its menu on a right click.
fn framed<C: IntoElement>(card: C, mods: &Entity<CharacterMods>, shown: &Shown) -> impl IntoElement + use<C> {
    let (mods, name) = (mods.clone(), shown.name.clone());
    div().size_full().child(card).context_menu(move |window, cx| menu(&mods, &name, window, cx))
}

/// Everything that can be done to a Mod, and the way to it in the manager.
fn menu(mods: &Entity<CharacterMods>, name: &SharedString, window: &mut Window, cx: &mut App) -> Menu {
    let target = rules::ManagerTarget {
        character_name: mods.read(cx).character().to_string(),
        mod_name: Some(name.to_string()),
    };
    let start = Menu::new().title(mods.read(cx).title(name)).item(
        MenuItem::new(t!("overlay.library.showManager"))
            .icon(Lucide::AppWindow)
            .on_click(move |_, _, _| rules::open_manager(target.clone())),
    );
    mod_menu(mods, name, start.separator(), window, cx)
}

fn badges(shown: &Shown) -> Vec<Badge> {
    let mut badges = Vec::new();
    if shown.is_on_screen {
        badges.push(Badge::new(t!("overlay.activity.detected")).icon(Lucide::Eye).tone(Tone::Success));
    }
    if shown.switch.pending {
        badges.push(Badge::new(t!("desktop.overlay.pending")).icon(Lucide::TriangleAlert).tone(Tone::Warning));
    } else if shown.has_conflict {
        badges.push(Badge::new(t!("overlay.library.conflict")).icon(Lucide::TriangleAlert).tone(Tone::Warning));
    }
    if shown.is_marked {
        badges.push(Badge::new(t!("overlay.mark.added")).icon(Lucide::Bookmark).tone(Tone::Accent));
    }
    if shown.is_pinned {
        badges.push(Badge::new(t!("overlay.pin.added")).icon(Lucide::Pin));
    }
    if let Some(loader) = &shown.loader {
        badges.push(Badge::new(loader.clone()));
    }
    badges
}

/// The switch, with room around it: it is what this window is opened for.
fn switch(mods: &Entity<CharacterMods>, shown: &Shown) -> impl IntoElement + use<> {
    let (mods, name, state) = (mods.clone(), shown.name.clone(), shown.switch);
    let hint = match (state.running, state.on) {
        (true, true) => Some(t!("mods.queue.enabling")),
        (true, false) => Some(t!("mods.queue.disabling")),
        _ => state.pending.then(|| t!("mods.conflicts.cancelPending")),
    };
    let act = {
        let (mods, name) = (mods.clone(), name.clone());
        move |cx: &mut App| mods.update(cx, |mods, cx| mods.switch(&name, cx))
    };
    let around = act.clone();
    div()
        .id(ElementId::Name(format!("switch-{name}").into()))
        .p(px(8.))
        .m(px(-8.))
        .flex_none()
        .cursor_pointer()
        .when(state.running, |place| place.opacity(0.6))
        .when_some(hint, |place, hint| place.tooltip(qaqr_ui::label::tooltip(hint)))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            around(cx);
        })
        .child(
            Switch::new(ElementId::Name(format!("on-{name}").into()), state.on)
                .disabled(shown.switch.dormant)
                .on_change(move |_, _, cx| act(cx)),
        )
}

fn mark(mods: &Entity<CharacterMods>, shown: &Shown) -> IconButton {
    let (mods, name, marked) = (mods.clone(), shown.name.clone(), shown.is_marked);
    IconButton::new(
        ElementId::Name(format!("mark-{name}").into()),
        Lucide::Bookmark,
        if marked { t!("overlay.mark.remove") } else { t!("overlay.mark.add") },
    )
    .size(px(30.))
    .active(marked)
    .on_click(move |_, _, cx| mods.update(cx, |mods, cx| mods.mark(&name, !marked, cx)))
}

/// The version a card shows, which opens the others.
fn versions(mods: &Entity<CharacterMods>, shown: &Shown, on_image: bool, cx: &App) -> Option<impl IntoElement + use<>> {
    let count = shown.versions?;
    let tokens = cx.tokens().clone();
    let (mods, current) = (mods.clone(), shown.name.clone());
    let color = if on_image { white() } else { tokens.fg };
    let chip = div()
        .id(ElementId::Name(format!("versions-{current}").into()))
        .h(px(24.))
        .px(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .rounded(radius::CHIP)
        .cursor_pointer()
        .text_size(text::SMALL)
        .text_color(color)
        .map(|chip| if on_image { chip.plate(&tokens) } else { chip.bg(tokens.control_hover) })
        .child(shown.version.clone())
        .child(icon(Lucide::ChevronDown, px(13.), color))
        .tooltip(qaqr_ui::label::tooltip(t!("overlay.collections.count", count = count)))
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            let (mods, current) = (mods.clone(), current.clone());
            open_menu_at(event.position(), move |_, cx| version_menu(&mods, &current, cx), window, cx);
        });
    Some(chip)
}

/// Keeps the place of cards or rows that are being read.
pub(super) fn placeholder(layout: Layout) -> impl IntoElement {
    let body = div().flex_1().min_h_0().w_full().px(px(14.)).pt(px(2.)).pb(DOCK).overflow_hidden();
    match layout {
        Layout::Gallery => body.child(
            div().grid().grid_cols(2).gap(px(10.)).children((0..6).map(|_| div().h(px(236.)).child(Skeleton::new().corner(radius::CARD)))),
        ),
        Layout::List => body.child(
            div().flex().flex_col().gap(px(6.)).children((0..9).map(|_| div().h(px(62.)).child(Skeleton::new().corner(radius::CARD)))),
        ),
    }
}
