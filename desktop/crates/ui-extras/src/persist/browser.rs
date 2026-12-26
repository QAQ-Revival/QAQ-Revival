//! All remembered values: games, characters, Mods, variables.

use std::{collections::HashMap, sync::Arc};

use qaqr_core::{
    api::{
        characters::{ImageSource, get_characters},
        presets::{
            self as api, ListOptions, PersistGame, RemovedStates, SavedState, StateList, persist_bridge_games,
            persist_bridge_list, persist_bridge_mod,
        },
    },
    error::Result,
    task,
    view::{
        dates,
        saved_states::{self, Group},
    },
};
use qaqr_ui::{prelude::*, session::LibraryTarget};

use super::{PersistTarget, Requested, variables};

/// Rows shown before the button that shows more.
const PAGE: usize = 60;

/// How deep the browser is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Place {
    game: Option<SharedString>,
    /// `Some(None)` are the values of no installed Mod.
    character: Option<Option<SharedString>>,
    game_mod: Option<SharedString>,
    /// The states listed under a name no installed Mod has.
    ids: Option<Vec<String>>,
}

#[derive(Clone)]
enum Found {
    Games(Vec<PersistGame>),
    States { list: Arc<StateList>, mod_exists: bool },
}

/// Everything below the title of the settings section. It fills the width it is given and grows
/// in height, so the page around it scrolls.
pub struct PersistBrowser {
    at: Place,
    found: Option<Result<Found, SharedString>>,
    /// The characters of the current game; others are listed without pictures.
    covers: HashMap<String, ImageSource>,
    search: SharedString,
    limit: usize,
    busy: bool,
    reading: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl PersistBrowser {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let session = cx.session();
        let subscriptions = vec![
            cx.observe_global::<Requested>(|this, cx| this.follow_request(cx)),
            cx.subscribe(&session, |this, _, event, cx| {
                if matches!(event, SessionEvent::GamesChanged | SessionEvent::GameSwitched) {
                    this.read(false, cx);
                    this.read_covers(cx);
                }
            }),
        ];
        let mut this = Self {
            at: Place::default(),
            found: None,
            covers: HashMap::new(),
            search: SharedString::default(),
            limit: PAGE,
            busy: false,
            reading: None,
            _subscriptions: subscriptions,
        };
        this.read_covers(cx);
        this.follow_request(cx);
        if this.reading.is_none() {
            this.read(false, cx);
        }
        this
    }

    /// Goes to the Mod another page asked for.
    fn follow_request(&mut self, cx: &mut Context<Self>) {
        let wanted = cx.try_global::<Requested>().and_then(|requested| requested.0.clone());
        if let Some(PersistTarget { game_id, character, name }) = wanted {
            cx.set_global(Requested(None));
            let place = Place { game: Some(game_id), character: Some(Some(character)), game_mod: Some(name), ids: None };
            self.go(place, cx);
        }
    }

    fn go(&mut self, place: Place, cx: &mut Context<Self>) {
        if !self.busy {
            self.at = place;
            self.found = None;
            self.search = SharedString::default();
            self.limit = PAGE;
            self.read(false, cx);
            cx.notify();
        }
    }

    fn read(&mut self, refresh: bool, cx: &mut Context<Self>) {
        let at = self.at.clone();
        self.reading = Some(cx.spawn(async move |this, cx| {
            let found = task::attempt(move || {
                let Some(game) = &at.game else { return Ok(Found::Games(persist_bridge_games()?)) };
                if let (Some(name), Some(Some(character))) = (&at.game_mod, &at.character) {
                    let states = persist_bridge_mod(game, character, name, refresh)?;
                    return Ok(Found::States { list: Arc::new(states.list), mod_exists: states.mod_exists });
                }
                let options = ListOptions { metadata_only: at.game_mod.is_none(), ids: at.ids, refresh };
                let list = persist_bridge_list(game, &options)?;
                Ok(Found::States { list: Arc::new(list), mod_exists: false })
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.found = Some(found.map_err(|error| format!("{error:#}").into()));
                cx.notify();
            });
        }));
    }

    fn read_covers(&mut self, cx: &mut Context<Self>) {
        self.covers.clear();
        cx.spawn(async |this, cx| {
            let Ok(found) = task::attempt(get_characters).await else { return };
            let covers = found.characters.into_iter().filter_map(|character| Some((character.name, character.cover?)));
            let _ = this.update(cx, |this, cx| {
                this.covers = covers.collect();
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether the shown game is the current one, whose Mods and characters can be opened.
    fn is_current(&self, cx: &App) -> bool {
        self.at.game.as_deref().is_some_and(|game| cx.session().read(cx).is_game(game))
    }

    /// Runs a change and reads the place again.
    fn act(&mut self, done: String, cx: &mut Context<Self>, work: impl FnOnce() -> Result<()> + Send + 'static) {
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(work).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(()) => Toast::new(done).success().show(cx),
                    Err(error) => Toast::error(&error).show(cx),
                }
                this.read(false, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn set_enabled(&mut self, game: String, enabled: bool, cx: &mut Context<Self>) {
        self.act(t!("settings.persist.savedRestart"), cx, move || api::persist_bridge_set_enabled(&game, enabled));
    }

    /// Asks and removes states, all of the game without `ids`.
    fn remove(&mut self, ids: Option<Vec<String>>, label: String, count: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(game) = self.at.game.clone() else { return };
        let this = cx.entity().downgrade();
        Question::new(t!("common.dialog.confirmDelete"))
            .detail(t!("settings.persist.confirmDelete", label = label, count = count))
            .action(t!("common.actions.delete"))
            .danger()
            .then(window, cx, move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.act(t!("settings.persist.deletedRestart"), cx, move || {
                        match ids {
                            Some(ids) => api::persist_bridge_delete(&game, &ids),
                            None => api::clear_persist_cache(&game),
                        }
                        .map(|_| ())
                    });
                });
            });
    }

    fn restore(&mut self, backup: &RemovedStates, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(game), id) = (self.at.game.clone(), backup.id) else { return };
        let this = cx.entity().downgrade();
        Question::new(t!("settings.persist.restore"))
            .detail(t!("settings.persist.restoreHint", count = backup.count))
            .action(t!("settings.persist.restore"))
            .then(window, cx, move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.act(t!("settings.persist.restored"), cx, move || {
                        api::persist_bridge_restore(&game, id).map(|_| ())
                    });
                });
            });
    }

    fn games(&self, games: &[PersistGame], cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let session = cx.session();
        let visible: Vec<_> = session.read(cx).games().map(|game| game.id.clone()).collect();
        let known = visible.iter().filter_map(|id| games.iter().find(|game| game.id == *id));
        let mut hint = t!("settings.persist.storageHint");
        if known.clone().any(|game| game.count.is_none()) {
            hint.push_str(&format!("。{}", t!("settings.persist.notIndexed")));
        }
        let rows: Vec<_> = known
            .map(|game| {
                let summary = game.count.map(|count| {
                    let enabled = if game.enabled { "common.status.enabled" } else { "settings.persist.notEnabled" };
                    t!("settings.persist.configurationSummary", status = t!(enabled), count = count)
                });
                let missing = (!game.configured).then(|| t!("settings.persist.modsFolderUnset"));
                let summary = summary.into_iter().chain(missing).collect::<Vec<_>>().join(" · ");
                let (id, open) = (game.id.clone(), SharedString::from(game.id.clone()));
                let row = SettingRow::new(SharedString::from(game.id.clone()), game.name.clone());
                row.when(!summary.is_empty(), |row| row.description(summary)).control(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(
                            Button::new("view", t!("common.actions.view")).small().ghost().trailing(Lucide::ChevronRight).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.go(Place { game: Some(open.clone()), ..Default::default() }, cx);
                                }),
                            ),
                        )
                        .child(Switch::new("enabled", game.enabled).disabled(self.busy).on_change(cx.listener(
                            move |this, enabled: &bool, _, cx| this.set_enabled(id.clone(), *enabled, cx),
                        ))),
                )
            })
            .collect();
        SettingGroup::new(t!("settings.persist.toggle")).description(hint).children(rows)
    }

    /// The way here, every step a button.
    fn path(&self, game: String, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let at = self.at.clone();
        let mut steps = vec![(t!("settings.persist.allGames"), Some(Place::default()))];
        let top = Place { game: at.game.clone(), ..Default::default() };
        steps.push((game, at.character.is_some().then_some(top)));
        if let Some(character) = &at.character {
            let name = character.as_ref().map_or_else(|| t!("settings.persist.unlinked"), |name| name.to_string());
            let place = Place { game: at.game.clone(), character: Some(character.clone()), ..Default::default() };
            steps.push((name, at.game_mod.is_some().then_some(place)));
        }
        if let Some(name) = &at.game_mod {
            steps.push((name.to_string(), None));
        }
        let steps: Vec<_> = steps
            .into_iter()
            .enumerate()
            .map(|(index, (label, place))| {
                let step = div()
                    .id(index)
                    .min_w_0()
                    .truncate()
                    .rounded(radius::CHIP)
                    .px(px(6.))
                    .py(px(3.))
                    .text_color(if place.is_some() { tokens.fg2 } else { tokens.fg })
                    .child(label);
                let step = match place {
                    Some(place) => step
                        .cursor_pointer()
                        .hover(|style| style.bg(tokens.hover).text_color(tokens.fg))
                        .on_click(cx.listener(move |this, _, _, cx| this.go(place.clone(), cx))),
                    None => step.font_weight(FontWeight::SEMIBOLD),
                };
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(2.))
                    .when(index > 0, |part| part.child(icon(Lucide::ChevronRight, px(13.), tokens.fg3)))
                    .child(step)
            })
            .collect();
        div().flex().items_center().gap(px(2.)).ml(px(-6.)).children(steps)
    }

    fn tools(&self, list: &Arc<StateList>, mod_exists: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let at = self.at.clone();
        let busy = self.busy;
        let hint = match (&at.character, &at.game_mod) {
            (_, Some(_)) => "settings.persist.searchVariablesPlaceholder",
            (Some(_), None) => "settings.persist.searchModsPlaceholder",
            (None, None) => "settings.persist.searchCharactersPlaceholder",
        };
        let target = LibraryTarget {
            character: at.character.clone().flatten(),
            game_mod: at.game_mod.clone(),
            ..Default::default()
        };
        let same_game = self.is_current(cx);
        let menu = (at.character.is_none() || at.game_mod.is_some()).then(|| {
            let (list, at) = (list.clone(), at.clone());
            let build = view_menu(cx, move |_: &mut Self, _, cx: &mut Context<Self>| {
                let mut menu = Menu::new();
                let empty = list.entries.is_empty();
                if at.game_mod.is_none() {
                    if list.archived > 0 {
                        menu = menu.item(
                            MenuItem::new(t!("settings.persist.exportLegacy")).icon(Lucide::Archive).on_click(
                                cx.listener(|this, _, _, cx| {
                                    let Some(game) = this.at.game.clone() else { return };
                                    this.act(t!("settings.persist.exported"), cx, move || {
                                        api::persist_bridge_export_legacy(&game).map(|_| ())
                                    });
                                }),
                            ),
                        );
                    }
                    let (name, count) = (list.game.name.clone(), list.entries.len());
                    menu.separator().item(
                        MenuItem::new(t!("settings.persist.clearGame"))
                            .icon(Lucide::Trash)
                            .danger()
                            .disabled(empty)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.remove(None, name.clone(), count, window, cx);
                            })),
                    )
                } else {
                    let ids: Vec<_> = list.entries.iter().map(|entry| entry.id.clone()).collect();
                    let name = at.game_mod.clone().unwrap_or_default().to_string();
                    menu.item(
                        MenuItem::new(t!("settings.persist.deleteModSave"))
                            .icon(Lucide::Trash)
                            .danger()
                            .disabled(empty)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.remove(Some(ids.clone()), name.clone(), ids.len(), window, cx);
                            })),
                    )
                }
            });
            IconButton::new("more", Lucide::Ellipsis, t!("common.actions.more")).disabled(busy).menu(build)
        });
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div().flex_1().min_w_0().child(
                    SearchField::new("search", self.search.clone()).placeholder(t!(hint)).on_change(cx.listener(
                        |this, text: &SharedString, _, cx| {
                            this.search = text.clone();
                            this.limit = PAGE;
                            cx.notify();
                        },
                    )),
                ),
            )
            .when(mod_exists && same_game, |tools| {
                tools.child(
                    Button::new("open-mod", t!("settings.persist.openModDetails"))
                        .icon(Lucide::ArrowUpRight)
                        .on_click(move |_, _, cx| session::open(Route::Library(target.clone()), cx)),
                )
            })
            .child(
                IconButton::new("refresh", Lucide::RefreshCw, t!("common.actions.refresh"))
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.found = None;
                        this.read(true, cx);
                        cx.notify();
                    })),
            )
            .children(menu)
    }

    /// Characters, or the Mods of one.
    fn groups(&self, list: &StateList, cx: &mut Context<Self>) -> (Vec<AnyElement>, usize) {
        let tokens = cx.tokens().clone();
        let groups = match &self.at.character {
            None => saved_states::by_character(&list.entries),
            Some(character) => saved_states::by_mod(&list.entries, character.as_deref()),
        };
        let found: Vec<Group> =
            groups.into_iter().filter(|group| saved_states::group_matches(group, &self.search)).collect();
        let total = found.len();
        let pictures = self.at.character.is_none() && self.is_current(cx);
        let rows = found.into_iter().take(self.limit).enumerate().map(|(index, group)| {
            let count = group.entries.len();
            let (note, place) = match &self.at.character {
                None => (
                    t!("settings.persist.modSummary", size = group.mods.len(), entriesCount = count),
                    Place {
                        game: self.at.game.clone(),
                        character: Some(group.name.clone().map(SharedString::from)),
                        ..Default::default()
                    },
                ),
                Some(character) => (
                    t!("settings.persist.entrySummary", entriesCount = count, status = ""),
                    Place {
                        game: self.at.game.clone(),
                        character: Some(character.clone()),
                        game_mod: group.name.clone().map(SharedString::from),
                        ids: character
                            .is_none()
                            .then(|| group.entries.iter().map(|entry| list.entries[*entry].id.clone()).collect()),
                    },
                ),
            };
            let active = group.active && self.at.character.is_some();
            let cover = group.name.as_ref().filter(|_| pictures).and_then(|name| self.covers.get(name));
            let picture = pictures.then(|| match cover {
                Some(cover) => Picture::source(cover),
                None => Picture::maybe(None::<&str>),
            });
            div()
                .id(("group", index))
                .min_h(px(44.))
                .px(px(10.))
                .mx(px(-10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(radius::CONTROL)
                .cursor_pointer()
                .hover(|style| style.bg(tokens.hover))
                .children(picture.map(|picture| {
                    div().size(px(28.)).flex_none().child(picture.rounded(px(8.)).focus(0.5, 0.1))
                }))
                .child(div().min_w_0().truncate().child(group.title()))
                .when(active, |row| row.child(Badge::new(t!("common.status.enabled")).tone(Tone::Accent)))
                .child(div().flex_1())
                .child(div().flex_none().text_size(text::SMALL).text_color(tokens.fg3).child(note))
                .child(icon(Lucide::ChevronRight, px(15.), tokens.fg3))
                .on_click(cx.listener(move |this, _, _, cx| this.go(place.clone(), cx)))
                .into_any_element()
        });
        (rows.collect(), total)
    }

    fn scripts(&self, list: &StateList, cx: &mut Context<Self>) -> (Vec<AnyElement>, usize) {
        let tokens = cx.tokens().clone();
        let found: Vec<&SavedState> =
            list.entries.iter().filter(|state| saved_states::state_matches(state, &self.search)).collect();
        let (total, open) = (found.len(), found.len() == 1);
        let rows = found.into_iter().take(self.limit).map(|state| {
            let (id, label) = (state.id.clone(), state.ini_path.clone());
            let delete = IconButton::new("delete", Lucide::Trash, t!("settings.persist.deleteItem"))
                .small()
                .danger()
                .disabled(self.busy)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.remove(Some(vec![id.clone()]), label.clone(), 1, window, cx);
                }));
            variables::script(state, open, Some(delete.into_any_element()), &tokens).into_any_element()
        });
        (rows.collect(), total)
    }

    fn backups(&self, list: &StateList, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let tokens = cx.tokens().clone();
        if list.backups.is_empty() {
            return None;
        }
        let rows: Vec<_> = list
            .backups
            .iter()
            .map(|backup| {
                let text = t!("settings.persist.snapshot", date = dates::from_millis(backup.created), count = backup.count);
                let restored = backup.clone();
                div()
                    .id(("backup", backup.id as u64))
                    .min_h(px(38.))
                    .pl(px(23.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(div().flex_1().min_w_0().truncate().text_color(tokens.fg2).child(text))
                    .child(
                        Button::new("restore", t!("settings.persist.restore")).small().disabled(self.busy).on_click(
                            cx.listener(move |this, _, window, cx| this.restore(&restored, window, cx)),
                        ),
                    )
            })
            .collect();
        Some(Disclosure::new("backups", t!("settings.persist.history", count = list.backups.len())).children(rows))
    }

    fn states(&mut self, list: &Arc<StateList>, mod_exists: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let top = self.at.character.is_none();
        let in_mod = self.at.game_mod.is_some();
        let (rows, total) = if in_mod { self.scripts(list, cx) } else { self.groups(list, cx) };
        let more = total.saturating_sub(rows.len());
        let game = list.game.clone();
        let empty = rows.is_empty().then(|| {
            let searching = !self.search.trim().is_empty();
            let text = match (searching, in_mod) {
                (true, _) => t!("settings.persist.noMatches"),
                (false, true) => t!("mods.persist.noSavedConfiguration"),
                (false, false) => t!("settings.persist.empty"),
            };
            EmptyState::new(if searching { Lucide::SearchX } else { Lucide::Archive }, text)
        });
        let toggle = top.then(|| {
            let id = game.id.clone();
            SettingRow::new("record", t!("settings.persist.toggle")).control(
                Switch::new("record", game.enabled).disabled(self.busy).on_change(cx.listener(
                    move |this, enabled: &bool, _, cx| this.set_enabled(id.clone(), *enabled, cx),
                )),
            )
        });
        let conflicts = (list.conflicts > 0)
            .then(|| Notice::new(Tone::Danger, t!("settings.persist.conflicts", count = list.conflicts)));
        let unlinked = (self.at.character == Some(None)).then(|| {
            div().text_size(text::SMALL).text_color(tokens.fg3).child(t!("settings.persist.unlinkedHint"))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .children(toggle)
            .children(conflicts)
            .children(unlinked)
            .child(self.tools(list, mod_exists, cx))
            .child(div().flex().flex_col().children(rows))
            .children(empty)
            .when(more > 0, |page| {
                page.child(div().flex().justify_center().child(
                    Button::new("more-rows", t!("desktop.persist.more", count = more)).small().on_click(cx.listener(
                        |this, _, _, cx| {
                            this.limit += PAGE * 2;
                            cx.notify();
                        },
                    )),
                ))
            })
            .children(self.backups(list, cx).filter(|_| top))
    }
}

impl Render for PersistBrowser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let page = div().w_full().flex().flex_col().gap(px(14.));
        let name = match &self.found {
            Some(Ok(Found::States { list, .. })) if !list.game.name.is_empty() => list.game.name.clone(),
            _ => {
                let session = cx.session();
                let games = session.read(cx).all_games();
                let game = games.iter().find(|game| Some(game.id.as_str()) == self.at.game.as_deref());
                game.map_or_else(|| t!("settings.persist.game"), |game| game.name.clone())
            }
        };
        let page = if self.at.game.is_some() { page.child(self.path(name, cx)) } else { page };
        match self.found.clone() {
            None => page.child(
                div()
                    .py(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .text_color(tokens.fg3)
                    .child(Spinner::new().color(tokens.fg3))
                    .child(t!("settings.persist.loadingSaved")),
            ),
            Some(Err(error)) => {
                let this = cx.entity().downgrade();
                page.child(InlineError::new(error).on_retry(move |_, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.found = None;
                        this.read(false, cx);
                        cx.notify();
                    });
                }))
            }
            Some(Ok(Found::Games(games))) => page.child(self.games(&games, cx)),
            Some(Ok(Found::States { list, mod_exists })) => page.child(self.states(&list, mod_exists, cx)),
        }
    }
}
