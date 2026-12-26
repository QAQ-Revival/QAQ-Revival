//! Reading a source and unpacking what the user looks at. What is on the screen goes first; a few
//! things beside it are made ready afterwards.

use std::sync::Arc;

use qaqr_core::{
    api::arknights_preview::{
        ExtractRequest, ItemFiles, ItemKind, PreviewItem, PreviewListing, PreviewSource, Priority,
        arknights_preview_extract, arknights_preview_open,
    },
    error::{Error, Result},
    games::arknights::view::tree::{self, Shown},
    task,
};
use qaqr_ui::{
    prelude::*,
    viewer::ViewerState,
};

use super::{KEPT, Kept, Model, Place, Prepared, Previewer, portrait::Portrait};
use crate::library::ArknightsLibrary;

/// What one item is shown with.
pub(super) enum Stage {
    Picture { file: std::path::PathBuf, size: Option<Size<Pixels>> },
    Portrait(Portrait),
    Model(Box<Model>),
    Text { text: SharedString, note: Option<SharedString> },
}

/// What a worker makes ready of an item.
enum Made {
    Picture(std::path::PathBuf, Option<Size<Pixels>>),
    Portrait(Arc<ItemFiles>),
    Model { prepared: Box<Prepared>, borrowed: bool },
    Text { text: String, note: Option<String> },
}

fn size_text(bytes: u64) -> String {
    let bytes = bytes as f64;
    if bytes >= 1048576. {
        format!("{:.1} MB", bytes / 1048576.)
    } else {
        format!("{:.0} KB", (bytes / 1024.).round().max(1.))
    }
}

/// Unpacks items. A file that disappeared since is unpacked once more.
pub(super) fn extract(
    source: &PreviewSource,
    key: &str,
    ids: Vec<String>,
    priority: Priority,
) -> Result<Vec<Arc<ItemFiles>>> {
    let ask = |repair: bool| -> Result<Vec<ItemFiles>> {
        let request = ExtractRequest { priority, repair, ..ExtractRequest::new(source.clone(), key, ids.clone()) };
        let mut found = arknights_preview_extract(&request)?;
        Ok(ids.iter().map(|id| found.remove(id).unwrap_or_default()).collect())
    };
    let is_there = |files: &ItemFiles| {
        let names = [&files.image, &files.model, &files.audio, &files.text];
        let own = names.into_iter().flatten().chain(files.variants.iter().map(|variant| &variant.image));
        own.map(|name| files.path(name)).all(|path| path.exists())
    };
    let mut found = ask(false)?;
    if !found.iter().all(is_there) {
        found = ask(true)?;
        if !found.iter().all(is_there) {
            return Err(Error::msg(t!("arknights.preview.errors.unreadable")));
        }
    }
    Ok(found.into_iter().map(Arc::new).collect())
}

fn make(item: &PreviewItem, files: Arc<ItemFiles>) -> Result<Made> {
    if let Some(error) = &files.error {
        return Err(Error::msg(error.clone()));
    }
    let unreadable = || Error::msg(t!("arknights.preview.errors.unreadable"));
    Ok(match item.kind {
        ItemKind::Spine => {
            let file = files.model.as_ref().map(|name| files.path(name)).ok_or_else(unreadable)?;
            Made::Model { prepared: Prepared::read(&file, item.role)?, borrowed: files.origins.borrowed() }
        }
        ItemKind::Portrait if files.variants.is_empty() => return Err(unreadable()),
        ItemKind::Portrait => Made::Portrait(files),
        ItemKind::Text if files.binary => {
            let size = size_text(files.size);
            let text = if files.spine {
                t!("arknights.preview.spineData", size = size)
            } else {
                t!("arknights.preview.binary", size = size)
            };
            Made::Text { text: String::new(), note: Some(text) }
        }
        ItemKind::Text => {
            let file = files.text.as_ref().map(|name| files.path(name)).ok_or_else(unreadable)?;
            let text = String::from_utf8_lossy(&std::fs::read(file)?).into_owned();
            Made::Text { text, note: files.truncated.then(|| t!("arknights.preview.truncated")) }
        }
        ItemKind::Image | ItemKind::Audio => {
            let file = files.image_path().ok_or_else(unreadable)?;
            let size = picture_size(&file);
            Made::Picture(file, size)
        }
    })
}

fn picture_size(file: &std::path::Path) -> Option<Size<Pixels>> {
    let reader = image::ImageReader::open(file).ok()?.with_guessed_format().ok()?;
    let (width, height) = reader.into_dimensions().ok()?;
    Some(size(px(width as f32), px(height as f32)))
}

impl Stage {
    pub fn size(&self) -> Option<Size<Pixels>> {
        match self {
            Self::Picture { size, .. } => *size,
            Self::Portrait(portrait) => Some(portrait.size()),
            Self::Model(model) => Some(model.size(None)),
            Self::Text { .. } => None,
        }
    }

    fn new(made: Made) -> Self {
        match made {
            Made::Picture(file, size) => Self::Picture { file, size },
            Made::Portrait(files) => Self::Portrait(Portrait::new(files)),
            Made::Model { prepared, borrowed } => Self::Model(Box::new(Model::new(prepared, borrowed))),
            Made::Text { text, note } => Self::Text { text: text.into(), note: note.map(Into::into) },
        }
    }
}

impl Previewer {
    /// Reads the source again and keeps the tab that is open.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        let source = self.source.clone();
        self.opening = Some(cx.spawn(async move |this, cx| {
            let listing = task::attempt(move || arknights_preview_open(&source)).await;
            let _ = this.update(cx, |this, cx| this.receive(listing.map(Arc::new), cx));
        }));
    }

    pub(super) fn receive(&mut self, listing: Result<Arc<PreviewListing>>, cx: &mut Context<Self>) {
        self.opening = None;
        match listing {
            Ok(listing) => {
                let is_same = self.listing.as_ref().is_some_and(|known| known.key == listing.key);
                self.error = None;
                self.set_listing(listing);
                if !is_same {
                    self.kept.clear();
                    self.loading.clear();
                    self.failed.clear();
                    self.ahead = None;
                    self.sounds.stop();
                }
                self.show(cx);
            }
            Err(error) => {
                self.listing = None;
                self.selected = Shown::Nothing;
                self.error = Some(error.to_string().into());
            }
        }
        cx.notify();
    }

    /// Gets what the open tab shows.
    pub(super) fn show(&mut self, cx: &mut Context<Self>) {
        match self.shown() {
            Shown::Item(item) => self.load(item, None, cx),
            Shown::Sounds(sounds) => {
                let mut lines = tree::sound_lines(self.items(), &sounds);
                if let ([line], Some(name)) = (&mut lines[..], &self.options.sound) {
                    line.title = name.to_string();
                }
                self.sounds.set_lines(lines);
            }
            Shown::Nothing => {}
        }
    }

    pub(super) fn retry(&mut self, cx: &mut Context<Self>) {
        self.failed.clear();
        if self.listing.is_none() {
            self.open(cx)
        } else {
            self.show(cx)
        }
        cx.notify();
    }

    fn load(&mut self, item: usize, ready_files: Option<Arc<ItemFiles>>, cx: &mut Context<Self>) {
        let Some(listing) = self.listing.clone() else { return };
        if self.loading.contains_key(&item) || self.failed.contains_key(&item) || self.kept(item).is_some() {
            return;
        }
        let source = self.source.clone();
        let ready = cx.spawn(async move |this, cx| {
            let made = task::attempt(move || {
                let item = &listing.items[item];
                let files = match ready_files {
                    Some(files) => files,
                    None => extract(&source, &listing.key, vec![item.id.clone()], Priority::User)?.remove(0),
                };
                make(item, files)
            }).await;
            let _ = this.update(cx, |this, cx| {
                this.loading.remove(&item);
                match made {
                    Ok(made) => this.keep(item, Stage::new(made), cx),
                    Err(error) => {
                        log::debug!("preview: {error:#}");
                        this.failed.insert(item, error.to_string().into());
                    }
                }
                cx.notify();
            });
        });
        self.loading.insert(item, ready);
    }

    fn keep(&mut self, item: usize, stage: Stage, cx: &mut Context<Self>) {
        if self.kept.len() >= KEPT {
            let shown = self.shown();
            if let Some(old) = self.kept.iter().position(|kept| shown != Shown::Item(kept.item)) {
                self.kept.remove(old);
            }
        }
        self.measured = stage.size().or(self.measured);
        self.kept.push(Kept { item, stage, viewer: ViewerState::new(cx) });
        // The other side of a figure or the other picture of an outfit is one click away. A page
        // may hold a hundred figures, so only the nearest are made ready.
        if self.options.place == Place::Card && self.shown() == Shown::Item(item) && self.ahead.is_none() {
            let mut near = Vec::with_capacity(KEPT);
            self.tree.collect_items(&mut near, KEPT);
            near.retain(|at| *at != item && matches!(self.items()[*at].kind, ItemKind::Image | ItemKind::Spine));
            near.truncate(KEPT - 1);
            if near.is_empty() {
                return;
            }
            self.ahead = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
                // The tools process one request at a time. Unpack the adjacent items together,
                // leaving anything the user has since picked to its higher-priority request.
                let Ok(Some((source, key, ids))) = this.update(cx, |this, _| {
                    let listing = this.listing.as_ref()?;
                    near.retain(|at| !this.loading.contains_key(at)
                        && !this.kept.iter().any(|kept| kept.item == *at)
                        && !this.failed.contains_key(at));
                    if near.is_empty() {
                        return None;
                    }
                    let ids = near.iter().map(|at| listing.items[*at].id.clone()).collect();
                    Some((this.source.clone(), listing.key.clone(), ids))
                }) else { return };
                let Ok(files) = task::attempt(move || extract(&source, &key, ids, Priority::Prefetch)).await else { return };
                let _ = this.update(cx, |this, cx| {
                    for (other, files) in near.into_iter().zip(files) {
                        this.load(other, Some(files), cx);
                    }
                });
            }));
        }
    }

    /// Follows changes of the library: high resolution was switched, or files changed.
    pub fn follow_library(&mut self, cx: &mut Context<Self>) {
        let library = ArknightsLibrary::global(cx);
        cx.subscribe(&library, |this, _, event: &crate::library::ArknightsEvent, cx| {
            use crate::library::ArknightsEvent as Event;
            if *event == Event::Quality {
                // The same contents are unpacked with other pixels.
                this.kept.clear();
                this.loading.clear();
                this.ahead = None;
                this.show(cx);
            }
            let changed = match (event, &this.source) {
                (Event::Mods(None), _) => true,
                (Event::Mods(Some(name)), PreviewSource::Mod { character_name, .. }) => {
                    *character_name == name.as_ref()
                }
                (Event::Mods(Some(_)), source) => source.is_effective(),
                _ => false,
            };
            if changed {
                this.open(cx);
            }
        })
        .detach();
    }
}
