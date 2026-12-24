//! What a page can do to versions: use them, give parts back to the game, and everything behind
//! a version's menu. One operation runs at a time; its questions come before anything is changed.

use std::{
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use qaqr_core::{
    api::{
        arknights::{
            ModName, UseOutcome, UsePart, UseVersions, VersionInfo, arknights_reload_mod, arknights_set_version_notes,
            arknights_use_part, arknights_use_versions, arknights_version,
        },
        desktop, mods,
    },
    error::Result,
    games::arknights::view::{
        parts::{Part, Version},
        relations::{Change, affected_stories},
    },
    task,
};
use qaqr_ui::prelude::*;

use crate::{library::ArknightsLibrary, page::Links, tools};

/// Names listed in a question before the rest is only counted.
const LISTED: usize = 8;
/// A menu that was not drawn for this long was closed.
const CLOSED: Duration = Duration::from_millis(400);

/// Switches versions for every page of Arknights.
#[derive(Default)]
pub struct Operations {
    /// What the running operation was started from: a version's id, a part's key.
    running: Option<SharedString>,
    details: HashMap<String, Details>,
}

struct Details {
    info: Option<Rc<VersionInfo>>,
    drawn: Instant,
}

struct Current(Entity<Operations>);

impl Global for Current {}

fn limited(lines: impl ExactSizeIterator<Item = String>) -> Vec<String> {
    let rest = lines.len().saturating_sub(LISTED);
    let mut shown: Vec<_> = lines.take(LISTED).collect();
    if rest > 0 {
        shown.push(t!("desktop.arknights.andMore", count = rest));
    }
    shown
}

impl Operations {
    pub fn global(cx: &mut App) -> Entity<Self> {
        if !cx.has_global::<Current>() {
            let operations = cx.new(|_| Self::default());
            cx.set_global(Current(operations));
        }
        cx.global::<Current>().0.clone()
    }

    pub fn is_busy(&self) -> bool {
        self.running.is_some()
    }

    /// Whether the running operation was started from here.
    pub fn is_running(&self, id: &str) -> bool {
        self.running.as_deref() == Some(id)
    }

    /// Takes a version into use, or releases it when it is. `None` gives the part back to the game.
    pub fn choose(&mut self, part: &Part, chosen: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let request = match part.request(chosen) {
            Ok(request) => request,
            Err(error) => return Toast::error(&error).show_in(window, cx),
        };
        let id = chosen.map_or_else(|| part.key.clone(), str::to_owned);
        let send = move |approval: Option<String>| arknights_use_part(UsePart { approval, ..request.clone() });
        self.switch(id.into(), part.changes(chosen), send, window, cx);
    }

    /// Gives parts back to the game in one step.
    pub fn release<'a>(
        &mut self,
        id: impl Into<SharedString>,
        parts: impl Iterator<Item = &'a Part> + Clone,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let used = parts.clone().flat_map(|part| part.versions.iter().filter(|version| version.enabled));
        let release: Vec<_> = used.map(|version| version.owner().clone()).collect();
        if release.is_empty() {
            return;
        }
        let changes = parts.flat_map(|part| part.changes(None)).collect();
        self.switch(id.into(), changes, use_versions(UseVersions { release, ..Default::default() }), window, cx);
    }

    /// Switches a Mod off that replaces something of the game.
    pub fn release_mod(&mut self, owner: ModName, key: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let change = Change { owner: owner.clone(), enable: false, parts: None, keys: key.map(|key| vec![key]) };
        let request = UseVersions { release: vec![owner.clone()], ..Default::default() };
        self.switch(owner.id().into(), vec![change], use_versions(request), window, cx);
    }

    /// Asks what has to be asked, then switches.
    fn switch(
        &mut self,
        id: SharedString,
        changes: Vec<Change>,
        send: impl Fn(Option<String>) -> Result<UseOutcome> + Clone + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        self.running = Some(id);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = Self::carry_out(changes, send, cx).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.running = None;
                cx.notify();
                if let Err(error) = result {
                    Toast::error(&error).show_in(window, cx);
                    // What the page showed was out of date.
                    ArknightsLibrary::global(cx).update(cx, |library, cx| library.read_again(None, cx));
                }
            });
        })
        .detach();
    }

    async fn carry_out(
        changes: Vec<Change>,
        send: impl Fn(Option<String>) -> Result<UseOutcome> + Clone + Send + 'static,
        cx: &mut AsyncWindowContext,
    ) -> Result<()> {
        if !Self::confirm_shared(changes, cx).await? {
            return Ok(());
        }
        let mut approval = None;
        loop {
            let (send, answer) = (send.clone(), approval.take());
            match task::attempt(move || send(answer)).await? {
                UseOutcome::Done { reload_error, .. } => {
                    if let Some(error) = reload_error {
                        let text = t!("arknights.reloadToggleFailed", error = error);
                        cx.update(|window, cx| Toast::new(text).warning().show_in(window, cx))?;
                    }
                    return Ok(());
                }
                UseOutcome::Confirm { approval: wanted, conflicts } => {
                    let agreed = cx.update(|window, cx| {
                        let lines = limited(conflicts.iter().map(|other| {
                            let owner = &other.name;
                            let name = format!("{} · {}", owner.character_name, owner.mod_name.replace('›', " · "));
                            if other.enabled {
                                t!("arknights.parts.willDisable", name = name)
                            } else {
                                t!("arknights.parts.willSkip", name = name)
                            }
                        }));
                        Question::new(t!("arknights.parts.conflictTitle"))
                            .detail(t!("arknights.parts.conflictHint"))
                            .lines(lines)
                            .warning()
                            .action(t!("arknights.parts.confirmSwitch"))
                            .confirm(window, cx)
                    })?;
                    if !agreed.await {
                        return Ok(());
                    }
                    approval = Some(wanted);
                }
            }
        }
    }

    /// A resource that several stories show changes in all of them. The user is told once.
    async fn confirm_shared(changes: Vec<Change>, cx: &mut AsyncWindowContext) -> Result<bool> {
        let is_story =
            |change: &Change| change.keys.as_ref().is_none_or(|keys| keys.iter().any(|key| key.starts_with("avg/")));
        if changes.is_empty() || !changes.iter().any(is_story) {
            return Ok(true);
        }
        let library = cx.update(|_, cx| ArknightsLibrary::global(cx))?;
        while !library.read_with(cx, |library, _| library.has_stories() || library.error().is_some()) {
            cx.background_executor().timer(Duration::from_millis(120)).await;
        }
        let stories = library.read_with(cx, |library, _| {
            let directory = library.directory();
            affected_stories(&directory.book, &directory.mods, &changes)
        });
        if stories.is_empty() {
            return Ok(true);
        }
        let first = changes[0].enable;
        let action = if changes.iter().any(|change| change.enable != first) {
            t!("common.actions.confirm")
        } else if first {
            t!("common.actions.enable")
        } else {
            t!("common.actions.disable")
        };
        let agreed = cx.update(|window, cx| {
            Question::new(t!("arknights.storyRelations.shared", count = stories.len()))
                .detail(t!("arknights.storyRelations.impact"))
                .lines(limited(stories.iter().map(|story| story.title.clone())))
                .action(action)
                .confirm(window, cx)
        })?;
        Ok(agreed.await)
    }

    /// Does something to a version that needs no question, and says how it went.
    fn run(
        &mut self,
        id: SharedString,
        work: impl FnOnce() -> Result<Option<String>> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        self.running = Some(id);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = task::attempt(work).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.running = None;
                this.details.clear();
                cx.notify();
                match result {
                    Ok(Some(text)) => Toast::new(text).success().show_in(window, cx),
                    Ok(None) => {}
                    Err(error) => Toast::error(&error).show_in(window, cx),
                }
            });
        })
        .detach();
    }

    /// Notes, tags and source of a version, read when its menu opens.
    fn details(&mut self, owner: &ModName, cx: &mut Context<Self>) -> Option<Rc<VersionInfo>> {
        let id = owner.id();
        let now = Instant::now();
        let opened = self.details.get(&id).is_none_or(|details| now - details.drawn > CLOSED);
        let details = self.details.entry(id.clone()).or_insert(Details { info: None, drawn: now });
        details.drawn = now;
        let known = details.info.clone();
        if opened {
            let owner = owner.clone();
            cx.spawn(async move |this, cx| {
                let info = task::attempt(move || arknights_version(&owner)).await;
                let _ = this.update(cx, |this, cx| {
                    if let (Some(details), Ok(info)) = (this.details.get_mut(&id), info) {
                        details.info = Some(Rc::new(info));
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        known
    }

    /// Everything that can be done with one version besides using it.
    pub fn menu(&mut self, part: &Part, version: &Version, links: &Links, cx: &mut Context<Self>) -> Menu {
        let owner = version.owner().clone();
        let title = SharedString::from(version.title().to_owned());
        let details = self.details(&owner, cx);
        let busy = self.is_busy();
        let mut menu = Menu::new().width(px(240.));
        if let Some(details) = &details {
            let tags = details.tags.iter().map(|tag| format!("#{tag}")).collect::<Vec<_>>().join(" ");
            let about =
                [tags, details.notes.clone()].into_iter().filter(|text| !text.trim().is_empty()).collect::<Vec<_>>();
            if !about.is_empty() {
                menu = menu.title(about.join("\n"));
            }
            let archive = details.archive_info.clone().unwrap_or_default();
            for (value, id) in [
                (archive.file, "arknights.version.archive.file"),
                (archive.password, "arknights.version.archive.password"),
            ] {
                if value.is_empty() {
                    continue;
                }
                menu = menu.item(MenuItem::new(t!(id, value = value)).icon(Lucide::Copy).on_click(
                    move |_, window, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                        Toast::new(t!("common.status.copied")).success().show_in(window, cx);
                    },
                ));
            }
            menu = menu.separator();
        }
        if version.enabled {
            let owner = owner.clone();
            menu = menu.item(MenuItem::new(t!("arknights.reloadMod")).icon(Lucide::RefreshCw).disabled(busy).on_click(
                cx.listener(move |this, _, window, cx| {
                    let (id, owner) = (owner_id(&owner), owner.clone());
                    let work = move || {
                        let done = arknights_reload_mod(&owner)?;
                        Ok(Some(t!("arknights.reloaded", bundleCount = done.bundle_count)))
                    };
                    this.run(id, work, window, cx);
                }),
            ));
        }
        let edit = |field: Field, text: String, owner: &ModName| {
            let (owner, title) = (owner.clone(), title.clone());
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                edit(field, owner.clone(), title.clone(), text.clone(), window, cx)
            }
        };
        menu = menu
            .item(MenuItem::new(t!("common.actions.rename")).icon(Lucide::Pencil).disabled(busy).on_click(edit(
                Field::Name,
                title.to_string(),
                &owner,
            )))
            .item(
                MenuItem::new(t!("arknights.version.notes"))
                    .icon(Lucide::StickyNote)
                    .disabled(busy || details.is_none())
                    .on_click(edit(
                        Field::Notes,
                        details.as_ref().map(|info| info.notes.clone()).unwrap_or_default(),
                        &owner,
                    )),
            )
            .item(MenuItem::new(t!("arknights.version.folder")).icon(Lucide::FolderOpen).on_click({
                let owner = owner.clone();
                move |_, window, cx| {
                    let owner = owner.clone();
                    quietly(move || desktop::open_mod_folder(&owner.character_name, &owner.mod_name), window, cx);
                }
            }));
        if let Some(address) =
            details.as_ref().map(|info| info.source_url.clone()).filter(|address| !address.is_empty())
        {
            menu = menu.item(MenuItem::new(t!("arknights.version.source")).icon(Lucide::ExternalLink).on_click(
                move |_, window, cx| {
                    let address = address.clone();
                    quietly(move || desktop::open_external_url(&address), window, cx);
                },
            ));
        }
        if let Some(open) = links.open_in_manager.clone() {
            let owner = owner.clone();
            menu = menu.item(
                MenuItem::new(t!("overlay.library.showManager"))
                    .icon(Lucide::AppWindow)
                    .on_click(move |_, window, cx| open(owner.clone(), window, cx)),
            );
        }
        menu = menu.item(MenuItem::new(t!("arknights.tools")).icon(Lucide::Wrench).disabled(busy).on_click({
            let (owner, title) = (owner.clone(), title.clone());
            move |_, window, cx| tools::open(owner.clone(), title.clone(), window, cx)
        }));
        let remove = MenuItem::new(t!("common.actions.delete")).icon(Lucide::Trash);
        menu.separator().item(if version.game_mod.bundles.len() > 1 {
            // A part's card is no authority to delete the other resources in the folder.
            remove.disabled(true).description(t!("arknights.version.shared"))
        } else {
            let key = version.holds.as_ref().map(|_| part.key.clone());
            remove.danger().disabled(busy).on_click(cx.listener(move |_, _, window, cx| {
                let (owner, key) = (owner.clone(), key.clone());
                let this = cx.entity();
                Question::new(t!("arknights.version.remove", name = title))
                    .detail(t!("mods.delete.recycleHint"))
                    .danger()
                    .action(t!("common.actions.recycle"))
                    .then(window, cx, move |window, cx| {
                        this.update(cx, |this, cx| {
                            let id = owner_id(&owner);
                            let work = move || {
                                mods::delete_mod(&owner.character_name, &owner.mod_name, key.as_deref())?;
                                Ok(Some(t!("mods.delete.recycled")))
                            };
                            this.run(id, work, window, cx);
                        });
                    });
            }))
        })
    }
}

fn use_versions(request: UseVersions) -> impl Fn(Option<String>) -> Result<UseOutcome> + Clone + Send + 'static {
    move |approval| arknights_use_versions(UseVersions { approval, ..request.clone() })
}

fn owner_id(owner: &ModName) -> SharedString {
    owner.id().into()
}

/// Does something whose success can be seen.
pub(crate) fn quietly(work: impl FnOnce() -> Result<()> + Send + 'static, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = task::attempt(work).await {
                let _ = cx.update(|window, cx| Toast::error(&error).show_in(window, cx));
            }
        })
        .detach();
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Name,
    Notes,
}

/// Asks for a new name or for notes.
fn edit(field: Field, owner: ModName, title: SharedString, text: String, window: &mut Window, cx: &mut App) {
    match field {
        Field::Name => {
            let state = cx.new(|cx| InputState::new(window, cx).default_value(text).placeholder(title));
            let focus = state.read(cx).focus_handle(cx);
            let shown = state.clone();
            Dialog::new(t!("arknights.version.rename"))
                .small()
                .focus(&focus)
                .body_with(move |_, _| TextField::of(&shown).max_length(160))
                .buttons(move |_, cx| {
                    let name = state.read(cx).value().trim().to_owned();
                    let owner = owner.clone();
                    vec![
                        DialogButton::cancel(),
                        DialogButton::new(t!("common.actions.save")).primary().disabled(name.is_empty()).on_click(
                            move |window, cx| {
                                let (owner, name) = (owner.clone(), name.clone());
                                let work = move || {
                                    mods::rename_mod(&owner.character_name, &owner.mod_name, &name).map(|_| None)
                                };
                                Operations::global(cx)
                                    .update(cx, |this, cx| this.run("rename".into(), work, window, cx));
                            },
                        ),
                    ]
                })
                .open(window, cx);
        }
        Field::Notes => {
            let state = cx.new(|cx| TextareaState::new(window, cx).default_value(text).placeholder(title));
            let focus = state.read(cx).focus_handle(cx);
            let shown = state.clone();
            Dialog::new(t!("arknights.version.notes"))
                .focus(&focus)
                .body_with(move |_, _| TextArea::new(&shown).rows(6).limit(4000))
                .buttons(move |_, cx| {
                    let notes = state.read(cx).value().trim().to_owned();
                    let owner = owner.clone();
                    vec![
                        DialogButton::cancel(),
                        DialogButton::new(t!("common.actions.save")).primary().on_click(move |window, cx| {
                            let (owner, notes) = (owner.clone(), notes.clone());
                            let work = move || arknights_set_version_notes(&owner, &notes).map(|_| None);
                            Operations::global(cx).update(cx, |this, cx| this.run("notes".into(), work, window, cx));
                        }),
                    ]
                })
                .open(window, cx);
        }
    }
}
