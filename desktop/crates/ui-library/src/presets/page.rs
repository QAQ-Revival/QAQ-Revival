//! The presets page: the sets at the left, what is in one and what it would change at the right.

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use qaqr_core::{
    api::{
        maintenance::{config_export, config_import},
        mods::{Mod, detect_mod_conflicts, get_mods, mod_cover},
        presets::{Preset, preset_current},
    },
    characters::images::ImageSource,
    desktop::notifications::{ALL_CHARACTERS, MODS_CHANGED, ModsChanged},
    games::{arknights::view::listed::Tab, definitions::ARKNIGHTS},
    task,
    view::presets::{self as view, Change, Contents, Entry},
};
use qaqr_ui::prelude::*;

use super::{Load, Presets, PresetsEvent, shared};
use crate::library::{Library, LibraryExt as _};

/// What the right side shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Shown {
    /// The Mods in use now.
    #[default]
    Current,
    Preset(SharedString),
}

/// Which Mods of a preset are listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Filter {
    /// Those that are on once it was used.
    #[default]
    Contents,
    On,
    Off,
}

/// The installed Mods of a character by the names presets use.
pub(super) type Installed = HashMap<String, Mod>;

/// The page. The window keeps it alive while another page is shown.
pub struct PresetsPage {
    pub(super) presets: Entity<Presets>,
    pub(super) library: Entity<Library>,
    pub(super) shown: Shown,
    pub(super) filter: Filter,
    pub(super) search: SharedString,
    /// The tab of the library whose Mods are listed, nothing for all of them.
    pub(super) tab: Option<SharedString>,
    /// What is enabled now, `Err` when it could not be read.
    pub(super) current: Option<Result<Rc<Preset>, SharedString>>,
    pub(super) contents: Rc<Contents>,
    /// The Mods listed, after filter and search, each after its character.
    pub(super) listed: Rc<Vec<(SharedString, Entry)>>,
    /// Read when a character comes into view. `None` while it is being read.
    installed: HashMap<String, Option<Arc<Installed>>>,
    covers: HashMap<(String, String), Option<ImageSource>>,
    /// Mods in use that replace the same thing as another, by character and name.
    pub(super) conflicts: HashSet<(String, String)>,
    pub(super) list: VirtualState,
    pub(super) grid: VirtualState,
    pub(super) busy: bool,
    /// Mods changed while another page was open.
    stale: bool,
    reading: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl PresetsPage {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let (presets, library, session) = (shared(cx), cx.library(), cx.session());
        let subscriptions = vec![
            cx.subscribe(&presets, |this, _, event, cx| match event {
                PresetsEvent::Created(id) => this.show(Shown::Preset(id.clone()), cx),
                PresetsEvent::Changed => this.sort_out(cx),
                PresetsEvent::Applied { .. } => this.read_current(cx),
            }),
            cx.observe(&presets, |_, _, cx| cx.notify()),
            cx.observe(&library, |_, _, cx| cx.notify()),
            cx.subscribe(&session, |this, _, event, cx| match event {
                SessionEvent::GameSwitched => {
                    this.forget();
                    this.tab = None;
                    this.show(Shown::Current, cx);
                    this.refresh(cx);
                }
                SessionEvent::GamesChanged => this.refresh(cx),
                SessionEvent::RouteChanged if this.stale => this.refresh(cx),
                _ => {}
            }),
        ];
        cx.spawn(async |this, cx| {
            let mut changes = MODS_CHANGED.stream();
            while let Some(change) = changes.next().await {
                if this.update(cx, |this, cx| this.mods_changed(&change, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut this = Self {
            presets,
            library,
            shown: Shown::Current,
            filter: Filter::Contents,
            search: SharedString::default(),
            tab: None,
            current: None,
            contents: Rc::default(),
            listed: Rc::default(),
            installed: HashMap::new(),
            covers: HashMap::new(),
            conflicts: HashSet::new(),
            list: VirtualState::new(cx),
            grid: VirtualState::new(cx),
            busy: false,
            stale: true,
            reading: None,
            _subscriptions: subscriptions,
        };
        this.refresh(cx);
        this
    }

    fn forget(&mut self) {
        self.current = None;
        self.installed.clear();
        self.covers.clear();
        self.conflicts.clear();
    }

    fn mods_changed(&mut self, change: &ModsChanged, cx: &mut Context<Self>) {
        if !change.game_id.is_empty() && !cx.session().read(cx).is_game(&change.game_id) {
            return;
        }
        if change.character_name == ALL_CHARACTERS || change.full_refresh {
            self.installed.clear();
            self.covers.clear();
        } else {
            self.installed.remove(&change.character_name);
            self.covers.retain(|(character, _), _| *character != change.character_name);
        }
        self.refresh(cx);
    }

    /// Reads what is enabled now, once the page is looked at.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.stale = *cx.session().read(cx).route() != Route::Presets;
        if !self.stale {
            self.read_current(cx);
        }
        cx.notify();
    }

    pub(super) fn read_current(&mut self, cx: &mut Context<Self>) {
        self.reading = Some(cx.spawn(async |this, cx| {
            // Mods change in groups; one reading serves them all.
            cx.background_executor().timer(Duration::from_millis(60)).await;
            let current = task::attempt(preset_current).await;
            let known = this.update(cx, |this, cx| {
                this.current = Some(match current {
                    Ok(preset) => Ok(Rc::new(preset)),
                    Err(error) => Err(format!("{error:#}").into()),
                });
                this.sort_out(cx);
            });
            if known.is_err() {
                return;
            }
            let conflicts = task::attempt(|| detect_mod_conflicts(None)).await;
            let _ = this.update(cx, |this, cx| {
                match conflicts {
                    Ok(found) => {
                        let mods = found.into_iter().flat_map(|item| {
                            let mods = item.conflicts.into_iter().flat_map(|conflict| conflict.mods);
                            mods.map(move |name| (item.character_name.clone(), name))
                        });
                        this.conflicts = mods.collect();
                    }
                    Err(error) => log::warn!("conflicts: {error:#}"),
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn now(&self) -> Option<&Rc<Preset>> {
        self.current.as_ref()?.as_ref().ok()
    }

    /// The preset at the right, none for the Mods in use.
    pub(super) fn preset<'a>(&self, cx: &'a App) -> Option<&'a Preset> {
        match &self.shown {
            Shown::Current => None,
            Shown::Preset(id) => self.presets.read(cx).get(id),
        }
    }

    /// The primary loader a preset is for, when that is not the one in use.
    pub(super) fn other_loader(&self, preset: &Preset, cx: &App) -> Option<(String, String)> {
        let primary = self.presets.read(cx).primary()?;
        let owner = preset.primary_loader.as_ref().filter(|owner| **owner != primary.id)?;
        Some((owner.to_uppercase(), primary.label.clone()))
    }

    pub(super) fn show(&mut self, shown: Shown, cx: &mut Context<Self>) {
        if self.shown != shown {
            self.shown = shown;
            self.filter = Filter::Contents;
            self.grid.scroll_to_top();
        }
        self.sort_out(cx);
    }

    /// Compares the shown preset with the present state and applies filter and search.
    pub(super) fn sort_out(&mut self, cx: &mut Context<Self>) {
        if matches!(self.shown, Shown::Preset(_)) && self.preset(cx).is_none() && *self.presets.read(cx).state() == Load::Ready
        {
            self.shown = Shown::Current;
        }
        self.contents = Rc::new(match self.preset(cx) {
            Some(preset) => {
                let comparable = self.other_loader(preset, cx).is_none();
                view::contents(preset, self.now().filter(|_| comparable).map(Rc::as_ref))
            }
            None => self.now().map(|now| view::contents(now, None)).unwrap_or_default(),
        });
        self.list_mods(cx);
        cx.notify();
    }

    /// Applies tab, filter and search. The built-in preset has only Mods to switch off.
    pub(super) fn list_mods(&mut self, cx: &App) {
        let query = self.search.trim().to_lowercase();
        if self.contents.keep + self.contents.on == 0 && self.contents.off > 0 {
            self.filter = Filter::Off;
        }
        let wanted: &[Change] = match self.filter {
            Filter::Contents => &[Change::Keep, Change::On],
            Filter::On => &[Change::On],
            Filter::Off => &[Change::Off],
        };
        let library = self.library.read(cx);
        let is_arknights = library.game_id() == ARKNIGHTS;
        let on_tab = |character: &str| {
            let Some(tab) = &self.tab else { return true };
            if is_arknights {
                return *Tab::of_folder(character).as_str() == **tab;
            }
            library.character(character).and_then(|found| found.place.as_ref()).is_some_and(|place| place.tab == **tab)
        };
        let fits = |character: &str, entry: &Entry| {
            let title = || self.installed_mod(character, &entry.mod_name).map(|item| item.display_name.to_lowercase());
            on_tab(character)
                && (query.is_empty()
                    || character.to_lowercase().contains(&query)
                    || entry.mod_name.to_lowercase().contains(&query)
                    || title().is_some_and(|title| title.contains(&query)))
        };
        let listed = self.contents.entries(wanted).filter(|(character, entry)| fits(character, entry));
        self.listed = Rc::new(listed.map(|(character, entry)| (character.to_owned().into(), entry.clone())).collect());
    }

    fn installed_mod(&self, character: &str, name: &str) -> Option<&Mod> {
        self.installed.get(character)?.as_ref()?.get(name)
    }

    /// The installed Mods of a character, read now if they are not known yet.
    pub(super) fn installed(&mut self, character: &str, cx: &mut Context<Self>) -> Option<Arc<Installed>> {
        if let Some(installed) = self.installed.get(character) {
            return installed.clone();
        }
        self.installed.insert(character.into(), None);
        let name = character.to_owned();
        cx.spawn(async move |this, cx| {
            let asked = name.clone();
            let mods = task::attempt(move || get_mods(&asked)).await;
            let _ = this.update(cx, |this, cx| {
                // Without an answer no Mod can be said to be missing.
                let Ok(list) = mods.inspect_err(|error| log::warn!("{name}: {error:#}")) else { return };
                let mods = list.mods.into_iter().map(|item| (item.name.clone(), item)).collect();
                this.installed.insert(name, Some(Arc::new(mods)));
                cx.notify();
            });
        })
        .detach();
        None
    }

    /// The picture of a Mod whose list came without pictures.
    pub(super) fn cover(&mut self, character: &str, item: &Mod, cx: &mut Context<Self>) -> Option<ImageSource> {
        if item.preview.is_some() {
            return item.preview.clone();
        }
        let key = (character.to_owned(), item.name.clone());
        if let Some(cover) = self.covers.get(&key) {
            return cover.clone();
        }
        self.covers.insert(key.clone(), None);
        cx.spawn(async move |this, cx| {
            let (character, name) = key.clone();
            if let Ok(Some(cover)) = task::attempt(move || mod_cover(&character, &name)).await {
                let _ = this.update(cx, |this, cx| {
                    this.covers.insert(key, Some(cover));
                    cx.notify();
                });
            }
        })
        .detach();
        None
    }

    pub(super) fn import(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.transfer(cx, || Ok(config_import()?.map(|_| t!("mods.presets.imported"))));
    }

    pub(super) fn export(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.transfer(cx, || Ok(config_export()?.map(|path| t!("mods.presets.exported", path = path.display()))));
    }

    /// Runs an import or export. Its answer is nothing when the user closed the file dialog.
    fn transfer(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> qaqr_core::error::Result<Option<String>> + Send + 'static,
    ) {
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(work).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                this.presets.update(cx, |presets, cx| presets.reload(cx));
                cx.notify();
                match result {
                    Ok(Some(text)) => Toast::new(text).success().show(cx),
                    Ok(None) => {}
                    Err(error) => Toast::error(&error).show(cx),
                }
            });
        })
        .detach();
    }
}

impl Render for PresetsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.render_list(window, cx).into_any_element();
        let content = self.render_content(window, cx).into_any_element();
        Panes::new("presets", "qaqr.panes.presets")
            .list_width(px(264.), px(200.), px(420.))
            .list(list)
            .content(content)
    }
}
