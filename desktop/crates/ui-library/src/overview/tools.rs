//! What can be done to a character and to the library as a whole, wherever its cards are shown.
//! The overview uses it, and so does the one of Arknights.

use std::path::{Path, PathBuf};

use qaqr_core::{
    api::{
        arknights,
        characters::{
            self, CharacterFiling, CharacterMenuAction, CharacterMenuEntry, CharacterMenuOptions, character_menu,
        },
        desktop, imports as import_api, presets,
    },
    error::Result,
    games::definitions::ARKNIGHTS,
    support::dialogs::{self, FileFilter, PickOptions},
    task,
    view::loaders::uses_pak,
};
use qaqr_ui::prelude::*;

use super::{cover, groups, hidden, organize};
use crate::{
    imports::{self, ImportTarget},
    library::{Library, LibraryExt as _},
};

const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];

fn is_picture(path: &Path) -> bool {
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
    PICTURES.iter().any(|known| extension.eq_ignore_ascii_case(known))
}

/// Work that must not run twice.
#[derive(Clone, Copy, Debug, Default)]
struct Running {
    refreshing: bool,
    updating: bool,
    fixing: bool,
    organizing: bool,
    hiding: bool,
}

pub struct LibraryTools {
    library: Entity<Library>,
    running: Running,
}

/// Does something with the disk and says in a message how it went. An empty text says nothing.
pub(crate) fn perform(work: impl FnOnce() -> Result<String> + Send + 'static, window: &mut Window, cx: &mut App) {
    report(cx.spawn(async move |_| task::attempt(work).await), window, cx);
}

/// Says in a message how some work went.
pub(crate) fn report(work: Task<Result<String>>, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            let result = work.await;
            let _ = cx.update(|window, cx| match result {
                Ok(text) if text.is_empty() => {}
                Ok(text) => Toast::new(text).success().show_in(window, cx),
                Err(error) => Toast::error(&error).show_in(window, cx),
            });
        })
        .detach();
}

fn succeed(text: String, window: &Window, cx: &mut App) {
    Toast::new(text).success().show_in(window, cx);
}

impl LibraryTools {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self { library: cx.library(), running: Running::default() }
    }

    pub fn is_busy(&self) -> bool {
        let Running { refreshing, updating, fixing, organizing, hiding } = self.running;
        refreshing || updating || fixing || organizing || hiding
    }

    fn game_id(&self, cx: &App) -> String {
        self.library.read(cx).game_id().to_owned()
    }

    fn is_arknights(&self, cx: &App) -> bool {
        self.library.read(cx).game_id() == ARKNIGHTS
    }

    /// Runs work the menus show as going on.
    fn run<T: Send + 'static>(
        &mut self,
        mark: fn(&mut Running) -> &mut bool,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(T, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if std::mem::replace(mark(&mut self.running), true) {
            return;
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = task::attempt(work).await;
            let _ = this.update_in(cx, |this, window, cx| {
                *mark(&mut this.running) = false;
                cx.notify();
                match result {
                    Ok(value) => done(value, window, cx),
                    Err(error) => Toast::error(&error).show_in(window, cx),
                }
            });
        })
        .detach();
    }

    // One character.

    /// Everything that can be done to a character.
    pub fn character_menu(&mut self, name: &SharedString, cx: &mut Context<Self>) -> Menu {
        let library = self.library.read(cx);
        let entries = character_menu(CharacterMenuOptions {
            pinned: library.preferences().is_pinned(name),
            filing: Some(CharacterFiling {
                current: library.character(name).and_then(|character| character.place.clone()),
                places: library.layout().places.clone(),
            })
            .filter(|filing| !filing.places.is_empty()),
            can_move: false,
            without_fixer: self.is_arknights(cx) || library.game().is_some_and(uses_pak),
            busy: self.is_busy(),
        });
        let mut menu = Menu::new();
        for entry in entries {
            menu = match entry {
                CharacterMenuEntry::Separator => menu.separator(),
                CharacterMenuEntry::Item { action, label, enabled } => {
                    let item = MenuItem::new(label).icon(symbol(&action)).disabled(!enabled);
                    let item = if action == CharacterMenuAction::Delete { item.danger() } else { item };
                    let menu = menu.item(self.on_click(item, name, action.clone(), cx));
                    if action == CharacterMenuAction::OpenFolder { menu.item(self.cover_item(name, cx)) } else { menu }
                }
                CharacterMenuEntry::Submenu { label, items } => {
                    let name = name.clone();
                    menu.item(MenuItem::new(label).icon(Lucide::Folder).submenu(view_menu(cx, move |this, _, cx| {
                        Menu::new().items(items.iter().map(|(action, label, checked)| {
                            this.on_click(MenuItem::choice(label.clone(), *checked), &name, action.clone(), cx)
                        }))
                    })))
                }
            };
        }
        menu
    }

    fn on_click(&self, item: MenuItem, name: &SharedString, action: CharacterMenuAction, cx: &mut Context<Self>) -> MenuItem {
        let name = name.clone();
        item.on_click(cx.listener(move |this, _, window, cx| this.act(&name, action.clone(), window, cx)))
    }

    fn cover_item(&self, name: &SharedString, cx: &mut Context<Self>) -> MenuItem {
        let name = name.clone();
        MenuItem::new(t!("desktop.library.changeCover"))
            .icon(Lucide::Image)
            .on_click(cx.listener(move |this, _, window, cx| this.choose_cover(name.clone(), window, cx)))
    }

    fn act(&mut self, name: &SharedString, action: CharacterMenuAction, window: &mut Window, cx: &mut Context<Self>) {
        let name = name.clone();
        match action {
            CharacterMenuAction::Pin => self.library.update(cx, |library, cx| {
                library.arrange(
                    |preferences| {
                        preferences.toggle_pinned(&name);
                    },
                    cx,
                );
            }),
            CharacterMenuAction::OpenFolder => {
                perform(move || desktop::open_character_folder(&name).map(|()| String::new()), window, cx);
            }
            CharacterMenuAction::Place(place) => {
                let moved = self.library.update(cx, |library, cx| library.set_place(&name, place, cx));
                report(cx.spawn(async move |_, _| moved.await.map(|()| String::new())), window, cx);
            }
            CharacterMenuAction::MoveHere => {}
            CharacterMenuAction::Fix => self.open_fixer(window, cx),
            CharacterMenuAction::ChangeFixer => self.choose_fixer(window, cx),
            CharacterMenuAction::ResetModIni => perform(
                move || {
                    let count = presets::reset_character_ini(&name)?;
                    Ok(if count > 0 {
                        t!("characters.fixer.iniReset", charName = name, restoredCount = count)
                    } else {
                        t!("characters.fixer.noIniToReset", charName = name)
                    })
                },
                window,
                cx,
            ),
            CharacterMenuAction::Rename => groups::rename(name, window, cx),
            CharacterMenuAction::Hide => {
                let hidden = name.clone();
                self.run(
                    |running| &mut running.hiding,
                    move || characters::set_character_hidden(&hidden, true, None),
                    move |change, window, cx| {
                        succeed(
                            t!("characters.hide.success", charName = name, disabledCount = change.disabled_count),
                            window,
                            cx,
                        );
                    },
                    window,
                    cx,
                );
            }
            CharacterMenuAction::Delete => groups::delete(name, window, cx),
        }
    }

    /// What dropping files on a character does: a picture becomes its cover, anything else is
    /// imported for it.
    pub fn drop_files(&mut self, name: &SharedString, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if !paths.is_empty() && paths.iter().all(|path| is_picture(path)) {
            cover::edit_character(name.clone(), paths[0].clone(), window, cx);
        } else {
            let target = ImportTarget { character: Some(name.clone()), ..Default::default() };
            imports::start(paths, target, window, cx);
        }
    }

    /// Whether these files are pictures, which only a single character has a use for.
    pub fn are_pictures(paths: &[PathBuf]) -> bool {
        !paths.is_empty() && paths.iter().all(|path| is_picture(path))
    }

    fn choose_cover(&mut self, name: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let options = PickOptions {
            title: t!("characters.cover.editAvatar"),
            filters: vec![FileFilter {
                name: t!("desktop.library.pictures"),
                extensions: PICTURES.map(str::to_owned).to_vec(),
            }],
            ..Default::default()
        };
        cx.spawn_in(window, async move |_, cx| {
            if let Some(picture) = task::run(move || dialogs::pick_file(&options)).await {
                let _ = cx.update(|window, cx| cover::edit_character(name, picture, window, cx));
            }
        })
        .detach();
    }

    // The library.

    /// Everything that concerns the whole library.
    pub fn library_menu(&mut self, cx: &mut Context<Self>) -> Menu {
        let library = self.library.read(cx);
        let hidden = library.hidden_count();
        let arknights = self.is_arknights(cx);
        let fixer = !arknights && !library.game().is_some_and(uses_pak);
        let busy = self.is_busy();
        let mut menu = Menu::new();
        if !arknights {
            menu = menu.item(
                MenuItem::new(t!("characters.categories.add"))
                    .icon(Lucide::Plus)
                    .on_click(cx.listener(|this, _, window, cx| this.add_group(window, cx))),
            );
        }
        let mut hidden_item = MenuItem::new(t!("characters.actions.hide"))
            .icon(Lucide::EyeOff)
            .on_click(|_, window, cx| hidden::open(window, cx));
        if hidden > 0 {
            hidden_item = hidden_item.trailing(hidden.to_string());
        }
        menu = menu
            .item(hidden_item)
            .separator()
            .item(
                MenuItem::new(t!("common.actions.refresh"))
                    .icon(Lucide::RefreshCw)
                    .shortcut("F5")
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, window, cx| this.refresh(window, cx))),
            )
            .item(
                MenuItem::new(t!("characters.catalog.update"))
                    .icon(Lucide::CloudDownload)
                    .description(t!("characters.catalog.updateHint"))
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, window, cx| this.update_catalog(window, cx))),
            )
            .item(
                MenuItem::new(t!("characters.organization.title"))
                    .icon(Lucide::FolderTree)
                    .description(t!("characters.organization.previewHint"))
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, window, cx| this.organize(window, cx))),
            )
            .separator();
        if arknights {
            return menu.item(
                MenuItem::new(t!("arknights.fit.title"))
                    .icon(Lucide::Wrench)
                    .description(t!("arknights.fit.hint"))
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, window, cx| this.fit_mods(window, cx))),
            );
        }
        if fixer {
            menu = menu
                .item(
                    MenuItem::new(t!("characters.fixer.title"))
                        .icon(Lucide::Wrench)
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, window, cx| this.open_fixer(window, cx))),
                )
                .item(
                    MenuItem::new(t!("backend.characterContextMenu.changeFixer"))
                        .icon(Lucide::FileCog)
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, window, cx| this.choose_fixer(window, cx))),
                );
        }
        menu
    }

    /// Asks for a new folder, on the tab that is open.
    fn add_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        groups::add(library.layout().place_for_new(library.tab()).cloned(), window, cx);
    }

    /// Reads the characters, their Mods and hotkeys from the disk again.
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.running.refreshing, true) {
            return;
        }
        let read = self.library.update(cx, |library, cx| library.refresh(cx));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.running.refreshing = false;
                cx.notify();
                match result {
                    Ok(()) => succeed(t!("characters.status.refreshed"), window, cx),
                    Err(error) => Toast::error(&error).show_in(window, cx),
                }
            });
        })
        .detach();
    }

    fn update_catalog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let game = self.game_id(cx);
        self.run(
            |running| &mut running.updating,
            move || characters::update_character_catalog(Some(&game)),
            |update, window, cx| {
                let text = if update.message.is_empty() {
                    t!("characters.status.catalogUpdated", added = update.added)
                } else {
                    update.message
                };
                succeed(text, window, cx);
            },
            window,
            cx,
        );
    }

    /// Fits the Mods of Arknights to the bundles the game has now.
    fn fit_mods(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run(
            |running| &mut running.fixing,
            arknights::arknights_prepare_loader,
            |prepared, window, cx| match prepared.notice {
                Some(notice) => Toast::new(notice).warning().show_in(window, cx),
                None => succeed(t!("arknights.fit.done"), window, cx),
            },
            window,
            cx,
        );
    }

    fn open_fixer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let game = self.game_id(cx);
        self.run(
            |running| &mut running.fixing,
            move || import_api::fix_run_all(&game),
            |opened, window, cx| {
                if opened.is_some() {
                    succeed(t!("characters.fixer.opened"), window, cx);
                }
            },
            window,
            cx,
        );
    }

    fn choose_fixer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let game = self.game_id(cx);
        self.run(
            |running| &mut running.fixing,
            move || import_api::fix_select_custom_exe(&game),
            |chosen, window, cx| {
                if let Some(program) = chosen {
                    let name = program.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    succeed(t!("characters.fixer.saved", fileName = name), window, cx);
                }
            },
            window,
            cx,
        );
    }

    /// Looks for folders that are not where they belong, and shows what could be moved.
    fn organize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run(
            |running| &mut running.organizing,
            characters::preview_character_organization,
            |preview, window, cx| {
                if !organize::open(preview, window, cx) {
                    succeed(t!("characters.organization.nothingToOrganize"), window, cx);
                }
            },
            window,
            cx,
        );
    }
}

fn symbol(action: &CharacterMenuAction) -> Lucide {
    match action {
        CharacterMenuAction::Pin => Lucide::Pin,
        CharacterMenuAction::OpenFolder => Lucide::FolderOpen,
        CharacterMenuAction::Place(_) => Lucide::Folder,
        CharacterMenuAction::MoveHere => Lucide::ArrowRight,
        CharacterMenuAction::Fix => Lucide::Wrench,
        CharacterMenuAction::ResetModIni => Lucide::RotateCcw,
        CharacterMenuAction::ChangeFixer => Lucide::FileCog,
        CharacterMenuAction::Rename => Lucide::Pencil,
        CharacterMenuAction::Hide => Lucide::EyeOff,
        CharacterMenuAction::Delete => Lucide::Trash,
    }
}
