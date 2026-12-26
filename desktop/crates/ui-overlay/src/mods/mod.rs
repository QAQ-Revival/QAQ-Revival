//! What the character on screen wears: the characters in a row, the Mods of the open one below.

mod cards;
mod menu;
mod outfits;

use std::time::{Duration, Instant};

use qaqr_core::{overlay::window::Panel, prefs, view::names};
use qaqr_ui::{game::GameIcon, prelude::*};
use qaqr_ui_library::{
    library::LoadState,
    mods::{CharacterMods, CharacterModsEvent, ModsTarget, mod_key},
};

use crate::{
    characters::{self, Characters, Opened},
    chrome::{self, BUTTON, DOCK},
    state::{Action, OverlayState, StateEvent},
    window::show_side,
};

const VIEW_KEY: &str = "qaqm.overlay.viewMode";

/// How long the window waits for the game to say what it draws before it takes an answer from
/// before it was opened.
const FRESH_WAIT: Duration = Duration::from_millis(2600);
const LOCATE_LIMIT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Layout {
    #[default]
    Gallery,
    List,
}

pub struct ModsPage {
    state: Entity<OverlayState>,
    characters: Entity<Characters>,
    mods: Option<Entity<CharacterMods>>,
    outfits: Option<Entity<outfits::Outfits>>,
    /// Every name of the open character, as Mods may begin with it.
    character_names: Vec<String>,
    layout: Layout,
    searching: bool,
    grid: VirtualState,
    faces: ScrollHandle,
    /// The user clicked, typed or scrolled since the window opened; nothing moves by itself then.
    touched: bool,
    locating: Option<Task<()>>,
    /// What this page hears of [`Self::mods`].
    subscriptions: Vec<Subscription>,
}

impl ModsPage {
    pub fn new(state: Entity<OverlayState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let characters = cx.new(|cx| Characters::new(state.clone(), cx));
        cx.observe(&characters, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&characters, window, |this, _, opened: &Opened, window, cx| {
            this.touched |= opened.by_user;
            this.open(opened.name.clone(), window, cx);
        })
        .detach();
        cx.subscribe_in(&state, window, |this, _, event: &StateEvent, window, cx| match event {
            StateEvent::Shown => {
                this.read_again(cx);
                this.locate(window, cx);
            }
            StateEvent::Hidden => this.locating = None,
            // Under a pointer that is on its way nothing changes places.
            StateEvent::ActivityChanged if !this.touched => {
                this.characters.update(cx, |list, cx| list.arrange(cx));
                this.put_active_first(cx);
            }
            StateEvent::ActivityChanged | StateEvent::Reloaded => {}
            StateEvent::ModsSwitched => this.read_again(cx),
        })
        .detach();
        let mut this = Self {
            state,
            characters,
            mods: None,
            outfits: None,
            character_names: Vec::new(),
            layout: if prefs::get(VIEW_KEY).as_deref() == Some("list") { Layout::List } else { Layout::Gallery },
            searching: false,
            grid: VirtualState::new(cx),
            faces: ScrollHandle::new(),
            touched: false,
            locating: None,
            subscriptions: Vec::new(),
        };
        let open = this.characters.read(cx).current().cloned();
        this.open(open, window, cx);
        this
    }

    /// Shows the Mods of another character. An open details panel follows.
    fn open(&mut self, name: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        self.outfits = None;
        self.searching = false;
        self.grid = VirtualState::new(cx);
        self.subscriptions.clear();
        self.mods = name.map(|character| {
            let library = self.characters.read(cx).library().read(cx);
            let terms = library.character(&character).map(|item| item.search_terms.as_slice()).unwrap_or_default();
            self.character_names = names::character_keys(&character, terms.iter().map(String::as_str));
            let loaders = library.loaders().clone();
            let target = ModsTarget { character, game_mod: None, loaders };
            cx.new(|cx| CharacterMods::new(target, true, cx))
        });
        if let Some(mods) = &self.mods {
            self.subscriptions = vec![
                cx.observe(mods, |_, _, cx| cx.notify()),
                cx.subscribe_in(mods, window, |this, mods, event: &CharacterModsEvent, _, cx| match event {
                    CharacterModsEvent::Counts(counts, loaders) => {
                        let name = mods.read(cx).character().clone();
                        let library = this.characters.read(cx).library().clone();
                        library.update(cx, |library, cx| library.set_counts(&name, *counts, loaders.clone(), cx));
                    }
                    CharacterModsEvent::LoadersChanged(loaders) => {
                        let library = this.characters.read(cx).library().clone();
                        library.update(cx, |library, cx| library.select_loader(&loaders.filter, cx));
                    }
                    CharacterModsEvent::Reveal(name) => {
                        if let Some(position) = mods.read(cx).position(name) {
                            this.grid.reveal(position);
                        }
                    }
                    CharacterModsEvent::ListChanged => this.grid.scroll_to_top(),
                    _ => {}
                }),
            ];
            self.put_active_first(cx);
        }
        if self.state.read(cx).side() == Some(Panel::Detail) {
            self.show_details(cx);
        }
        if let Some(position) = self.characters.read(cx).position(cx) {
            self.faces.scroll_to_item(position);
        }
        cx.notify();
    }

    /// Folders may have changed while nobody looked.
    fn read_again(&mut self, cx: &mut Context<Self>) {
        self.characters.read(cx).library().clone().update(cx, |library, cx| library.reload(cx));
        if let Some(mods) = &self.mods {
            mods.update(cx, |mods, cx| mods.reload(cx));
        }
    }

    fn put_active_first(&mut self, cx: &mut Context<Self>) {
        let Some(mods) = &self.mods else { return };
        let state = self.state.read(cx);
        let names = state.mods_on_screen(mods.read(cx).character()).map(str::to_owned).collect();
        mods.update(cx, |mods, cx| mods.set_front(names, cx));
    }

    /// Goes to what is on screen in the game, once the game has said what that is.
    fn locate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.touched = false;
        let opened = Instant::now();
        let opened_at = now_in_milliseconds();
        self.locating = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                let step = this.update_in(cx, |this, _, cx| {
                    let state = this.state.read(cx);
                    let waited = opened.elapsed();
                    if this.touched || waited > LOCATE_LIMIT || state.settings().is_some() && !state.locates() {
                        return true;
                    }
                    let activity = state.activity();
                    let is_fresh = activity.sampled_at.is_some_and(|sampled| sampled >= opened_at) || waited >= FRESH_WAIT;
                    if !state.locates() || activity.mods.is_empty() || !is_fresh {
                        return false;
                    }
                    this.go_to_screen(cx)
                });
                if step.unwrap_or(true) {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(250)).await;
            }
        }));
    }

    /// Opens the character on screen with the details of the Mod it wears. False while its Mods
    /// are being read.
    fn go_to_screen(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(name) = self.characters.read(cx).on_screen(cx) else { return true };
        if self.characters.read(cx).current() != Some(&name) {
            self.characters.update(cx, |list, cx| list.show(name, cx));
            return false;
        }
        let Some(mods) = self.mods.clone() else { return true };
        if !mods.read(cx).is_loaded() {
            return mods.read(cx).error().is_some();
        }
        let shown = {
            let state = self.state.read(cx);
            let mut names = state.mods_on_screen(&name);
            names.find(|name| mods.read(cx).get(name).is_some_and(|item| item.enabled)).map(str::to_owned)
        };
        if let Some(shown) = shown {
            mods.update(cx, |mods, cx| mods.show(shown.into(), cx));
            self.show_details(cx);
        }
        true
    }

    /// Shows the details of the selected Mod beside the window.
    fn show_details(&mut self, cx: &mut Context<Self>) {
        let Some(mods) = self.mods.clone() else {
            qaqr_core::overlay::window::hide_side();
            return;
        };
        show_side(Panel::Detail, move |side, window, cx| side.show_details(&mods, window, cx), cx);
    }

    /// A click on a card: its details, or none when they are shown already.
    fn choose(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(mods) = self.mods.clone() else { return };
        let is_shown = mods.read(cx).selected().is_some_and(|item| item.name == name);
        if is_shown && self.state.read(cx).side() == Some(Panel::Detail) {
            qaqr_core::overlay::window::close_side();
            return;
        }
        mods.update(cx, |mods, cx| mods.select(Some(name.to_owned().into()), cx));
        self.show_details(cx);
    }

    fn toggle_characters(&mut self, cx: &mut Context<Self>) {
        if self.state.read(cx).side() == Some(Panel::Characters) {
            qaqr_core::overlay::window::close_side();
            return;
        }
        let characters = self.characters.clone();
        show_side(Panel::Characters, move |side, window, cx| side.show_characters(characters, window, cx), cx);
    }

    fn set_layout(&mut self, layout: Layout, cx: &mut Context<Self>) {
        self.layout = layout;
        prefs::set(VIEW_KEY, if layout == Layout::List { "list" } else { "gallery" });
        cx.notify();
    }

    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.searching = !self.searching;
        if self.searching {
            // The field is drawn first, then it takes the cursor.
            window.on_next_frame(qaqr_ui::field::focus_search);
        } else if let Some(mods) = &self.mods {
            mods.update(cx, |mods, cx| mods.set_query("", cx));
        }
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if self.outfits.is_some() {
            if keys.key == "escape" {
                self.outfits = None;
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        if keys.modifiers.control && keys.key == "f" {
            if self.searching {
                qaqr_ui::field::focus_search(window, cx);
            } else {
                self.search(window, cx);
            }
            cx.stop_propagation();
            return;
        }
        // What is not visibly selected is not deleted either.
        let Some(mods) = self.mods.clone().filter(|_| self.shows_selection(window, cx)) else { return };
        let selected = mods.read(cx).selected().map(|item| item.name.clone().into());
        if mod_key(&mods, selected.into_iter().collect(), event, window, cx) {
            cx.stop_propagation();
        }
    }

    /// The name of the character with what can be done to it.
    fn title(&self, mods: &Entity<CharacterMods>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let state = self.state.read(cx);
        let (counts, _) = mods.read(cx).counts();
        let character = mods.read(cx).character().clone();
        let is_original = state.quick().characters.iter().any(|name| *name == *character);
        let is_busy = state.is_running(Action::Original);
        let is_filtered = mods.read(cx).is_filtered();
        let wardrobe = self.outfits.is_some();
        let efmr = cx.session().read(cx).game().is_some_and(|game| {
            game.mod_loaders.iter().any(|loader| loader.id == "efmr" && loader.primary && loader.enabled)
        });
        let outfit_owner = character.clone();
        div()
            .h(px(44.))
            .pl(px(14.))
            .pr(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_baseline()
                    .gap(px(8.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(theme::FONT_DISPLAY)
                            .text_size(text::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(character.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(tokens.fg2)
                            .child(format!("{}/{}", counts.enabled_count, counts.mod_count)),
                    ),
            )
            .when(efmr || wardrobe, |row| row.child(
                IconButton::new("outfits", Lucide::Layers, t!("desktop.overlay.outfit.title"))
                    .size(BUTTON)
                    .active(wardrobe)
                    .loading(state.is_running(Action::Outfit))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.outfits.take().is_none() {
                            let state = this.state.clone();
                            this.outfits = Some(cx.new(|cx| outfits::Outfits::new(state, outfit_owner.clone(), window, cx)));
                        }
                        cx.notify();
                    })),
            ))
            .when(!wardrobe, |row| row.child(
                IconButton::new("locate", Lucide::LocateFixed, match counts.enabled_count {
                    0 => t!("overlay.focus.noneEnabled"),
                    count => t!("overlay.focus.enabledCount", count = count),
                })
                .size(BUTTON)
                .disabled(counts.enabled_count == 0)
                .on_click({
                    let mods = mods.clone();
                    move |_, _, cx| mods.update(cx, |mods, cx| mods.reveal_next_enabled(cx))
                }),
            ))
            .child(
                IconButton::new(
                    "original",
                    Lucide::Shirt,
                    if is_original { t!("overlay.quick.characterRestore") } else { t!("overlay.quick.characterOriginal") },
                )
                .size(BUTTON)
                .active(is_original)
                .loading(is_busy)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.state.update(cx, |state, cx| state.toggle_original(character.clone(), window, cx));
                })),
            )
            .when(!wardrobe, |row| row.child(
                IconButton::new("search", Lucide::Search, t!("mods.search.placeholder"))
                    .size(BUTTON)
                    .active(self.searching)
                    .on_click(cx.listener(|this, _, window, cx| this.search(window, cx))),
            ).child(
                IconButton::new("view", Lucide::ListFilter, t!("desktop.overlay.view"))
                    .size(BUTTON)
                    .active(is_filtered && !self.searching)
                    .menu(view_menu(cx, |this, _, cx| this.view_menu(cx))),
            ))
    }

    /// The outfits, when there are several.
    fn sections(&self, mods: &Entity<CharacterMods>, cx: &App) -> Option<impl IntoElement + use<>> {
        let tokens = cx.tokens().clone();
        let shown = mods.read(cx);
        if shown.sections().len() < 2 {
            return None;
        }
        let open = shown.section().clone();
        let sections: Vec<_> = shown
            .sections()
            .iter()
            .zip(shown.section_counts())
            .map(|(section, counts)| {
                let name = shown.section_name(&section.section_id);
                (section.section_id.clone(), name, section.cover.clone(), counts.shown)
            })
            .collect();
        let tabs = sections.into_iter().map(|(id, name, cover, counts)| {
            let active = *id == *open;
            let color = if active { tokens.accent_text } else { tokens.fg };
            let mods = mods.clone();
            div()
                .id(ElementId::Name(id.clone().into()))
                .h(px(48.))
                .max_w(px(170.))
                .pl(px(5.))
                .pr(px(11.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .rounded(radius::CONTROL)
                .cursor_pointer()
                .bg(if active { tokens.accent_soft2 } else { tokens.control })
                .when(!active, |tab| tab.hover(|style| style.bg(tokens.control_hover)))
                .child(match cover {
                    Some(cover) => div()
                        .w(px(30.))
                        .h(px(38.))
                        .flex_none()
                        .child(Picture::source(&cover).rounded(radius::CHIP).focus(0.5, 0.))
                        .into_any_element(),
                    None => div()
                        .w(px(30.))
                        .flex()
                        .flex_none()
                        .justify_center()
                        .child(icon(Lucide::Shirt, px(18.), tokens.fg2))
                        .into_any_element(),
                })
                .child(
                    div()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(text::SMALL)
                                .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                                .text_color(color)
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .text_size(text::TINY)
                                .text_color(tokens.fg2)
                                .child(format!("{}/{}", counts.enabled_count, counts.mod_count)),
                        ),
                )
                .tooltip(qaqr_ui::label::tooltip(name))
                .on_click(move |_, _, cx| mods.update(cx, |mods, cx| mods.open_section(&id, cx)))
        });
        Some(
            div()
                .id("sections")
                .w_full()
                .flex()
                .flex_none()
                .gap(px(6.))
                .px(px(14.))
                .pb(px(8.))
                .overflow_x_scroll()
                .children(tabs),
        )
    }

    fn search_field(&self, mods: &Entity<CharacterMods>, cx: &App) -> impl IntoElement + use<> {
        let mods = mods.clone();
        div().px(px(14.)).pb(px(8.)).flex_none().child(
            SearchField::new("mod-search", mods.read(cx).query().clone())
                .placeholder(t!("mods.search.placeholder"))
                .on_change(move |query: &SharedString, _, cx| {
                    mods.update(cx, |mods, cx| mods.set_query(query.clone(), cx));
                }),
        )
    }

    /// Mods that wait until the user agrees to their conflicts.
    fn pending(&self, mods: &Entity<CharacterMods>, cx: &App) -> Option<impl IntoElement + use<>> {
        let count = mods.read(cx).pending_count();
        let confirm = mods.clone();
        (count > 0).then(|| {
            div().px(px(14.)).pb(px(8.)).flex_none().child(
                Notice::new(Tone::Warning, t!("mods.conflicts.pendingCount", count = count)).action(
                    Button::new("confirm-conflicts", t!("mods.conflicts.confirmTogether"))
                        .small()
                        .tooltip(t!("mods.conflicts.pendingHint"))
                        .loading(mods.read(cx).is_confirming())
                        .on_click(move |_, _, cx| confirm.update(cx, |mods, cx| mods.confirm_conflicts(cx))),
                ),
            )
        })
    }

    fn list(&self, mods: &Entity<CharacterMods>, cx: &mut Context<Self>) -> AnyElement {
        let shown = mods.read(cx);
        if let Some(error) = shown.error().filter(|_| !shown.is_loaded()) {
            let mods = mods.clone();
            return centered(
                EmptyState::new(Lucide::CloudAlert, error.clone()).action(
                    Button::new("again", t!("common.actions.retry"))
                        .on_click(move |_, _, cx| mods.update(cx, |mods, cx| mods.reload(cx))),
                ),
            );
        }
        if !shown.is_loaded() {
            return cards::placeholder(self.layout).into_any_element();
        }
        let count = shown.cards().len();
        if count == 0 {
            if shown.is_filtered() {
                let mods = mods.clone();
                return centered(
                    EmptyState::new(Lucide::SearchX, t!("mods.library.noMatchingMods")).action(
                        Button::new("clear", t!("mods.library.clearFilters"))
                            .on_click(move |_, _, cx| mods.update(cx, |mods, cx| mods.clear_filters(cx))),
                    ),
                );
            }
            return centered(EmptyState::new(Lucide::PackageOpen, t!("overlay.mods.empty")));
        }
        let keys = mods.clone();
        let key = move |card: usize, _: &mut Window, cx: &mut App| {
            keys.read(cx).card(card).map(|(item, _)| item.name.clone()).unwrap_or_default()
        };
        let current = shown.selected().and_then(|item| shown.position(&item.name));
        let select = cx.listener(|this, card: &usize, _, cx| {
            if let (Some(name), Some(mods)) = (this.name_of(*card, cx), &this.mods) {
                mods.update(cx, |mods, cx| mods.select(Some(name.into()), cx));
            }
        });
        let open = cx.listener(|this, card: &usize, _, cx| {
            if let Some(name) = this.name_of(*card, cx) {
                this.choose(&name, cx);
            }
        });
        let toggle = cx.listener(|this, card: &usize, _, cx| {
            if let (Some(name), Some(mods)) = (this.name_of(*card, cx), &this.mods) {
                mods.update(cx, |mods, cx| mods.switch(&name, cx));
            }
        });
        let bottom = DOCK + px(12.);
        match self.layout {
            Layout::Gallery => VirtualGrid::new("mods", &self.grid, count, cx.processor(|this, card, window, cx| this.card(card, window, cx)))
                .min_width(px(170.))
                .aspect(1.24)
                .gap(px(10.))
                .padding(px(14.))
                .top(px(2.))
                .bottom(bottom)
                .key(key)
                .current(current)
                .on_select(select)
                .on_open(open)
                .on_toggle(toggle)
                .into_any_element(),
            Layout::List => VirtualList::new("mod-rows", &self.grid, count, cx.processor(|this, card, window, cx| this.row(card, window, cx)))
                .item_height(px(66.))
                .gap(px(4.))
                .padding(px(10.))
                .top(px(2.))
                .bottom(bottom)
                .key(key)
                .current(current)
                .on_select(select)
                .on_open(open)
                .on_toggle(toggle)
                .into_any_element(),
        }
    }

    fn name_of(&self, card: usize, cx: &App) -> Option<String> {
        Some(self.mods.as_ref()?.read(cx).card(card)?.0.name.clone())
    }

    fn body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(mods) = self.mods.clone() {
            if let Some(outfits) = self.outfits.clone() {
                return div().flex_1().min_h_0().flex().flex_col()
                    .child(self.title(&mods, cx)).child(outfits).into_any_element();
            }
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(self.title(&mods, cx))
                .children(self.sections(&mods, cx))
                .when(self.searching || !mods.read(cx).query().is_empty(), |body| body.child(self.search_field(&mods, cx)))
                .children(self.pending(&mods, cx))
                .child(div().flex_1().min_h_0().child(self.list(&mods, cx)))
                .into_any_element();
        }
        let characters = self.characters.read(cx);
        let reload = characters.library().clone();
        let retry = Button::new("again", t!("common.actions.retry"))
            .on_click(move |_, _, cx| reload.update(cx, |library, cx| library.reload(cx)));
        match characters.load(cx) {
            LoadState::Loading => cards::placeholder(self.layout).into_any_element(),
            LoadState::Failed(error) => centered(EmptyState::new(Lucide::CloudAlert, error.clone()).action(retry)),
            LoadState::MissingFolder => centered(EmptyState::new(Lucide::FolderX, t!("desktop.overlay.noFolder"))),
            LoadState::Ready => centered(EmptyState::new(Lucide::UsersRound, t!("overlay.characters.noLoadedMods"))),
        }
    }
}

fn centered(state: EmptyState) -> AnyElement {
    div().flex_1().size_full().pb(DOCK).flex().items_center().justify_center().child(state).into_any_element()
}

fn now_in_milliseconds() -> i64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.map_or(0, |time| time.as_millis() as i64)
}

impl Render for ModsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = cx.session();
        let game = session.read(cx).game();
        let name = game.map(|game| game.name.clone()).unwrap_or_default();
        let picture = game.map(|game| GameIcon::new(game).rounded(px(8.)));
        let note = self.state.read(cx).activity_text();
        let all = IconButton::new("characters", Lucide::UsersRound, t!("overlay.characters.menu"))
            .size(BUTTON)
            .active(self.state.read(cx).side() == Some(Panel::Characters))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_characters(cx)));
        let body = self.body(cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .capture_any_mouse_down(cx.listener(|this, _, _, _| this.touched = true))
            .on_scroll(cx.listener(|this, _, _, _| this.touched = true))
            .capture_key_down(cx.listener(|this, _, _, _| this.touched = true))
            .on_key_down(cx.listener(Self::on_key))
            .child(chrome::header(div().size(px(30.)).flex_none().children(picture), name.into(), note.into(), &self.state, cx))
            .when(!self.characters.read(cx).is_empty(), |page| {
                page.child(characters::strip(&self.characters, &self.faces, all, cx))
            })
            .child(body)
    }
}
