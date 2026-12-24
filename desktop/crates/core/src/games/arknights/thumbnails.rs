//! The cover pictures of Mods that bring none, drawn from their own resources.
//!
//! The store remembers in `arknightsPreview` which version of the drawing a cover is from, or
//! that the Mod was looked at and keeps its own. The author's covers and the user's choices are
//! never replaced.

use std::{
    collections::{HashSet, VecDeque},
    fs,
    io::Cursor,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use regex::Regex;

use super::{
    GAME, files, layout,
    preview::{self, ExtractRequest, ItemCategory, ItemFiles, ItemKind, PreviewItem, PreviewListing, PreviewSource, Priority, Role},
    service,
    view::spine::{self, SpineModel},
};
use crate::{
    characters::{catalog, directories},
    desktop::notifications::{ChangeReason, ModsChanged, PreviewChange, notify_mods_changed},
    mods::{preview_gallery as gallery, store},
    prelude::*,
    support::jobs::{self, JobHandle, JobProgress, JobSpec},
};

/// The version of the drawing. 5 combines masks of older illustrations with their colours.
const VERSION: f64 = 5.;
const MARK: &str = "arknightsPreview";
/// The mark of a Mod that was looked at and has nothing to draw.
const KEPT: &str = "kept:5";
/// The longer side of a cover.
const SIDE: u32 = 960;
/// A character with more Mods asks for the cards on screen one by one instead of all at once.
pub const EAGER_LIMIT: usize = 8;
/// Cards that wait because they were scrolled past.
const VISIBLE_LIMIT: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Card {
    folder: PathBuf,
    character_name: String,
    mod_name: String,
    /// Just imported: its folder can have the name of one that was deleted.
    imported: bool,
    /// Asked for by a card on screen.
    visible: bool,
}

#[derive(Default)]
struct Queue {
    cards: VecDeque<Card>,
    current: Option<PathBuf>,
    running: bool,
}

static QUEUE: LazyLock<Mutex<Queue>> = LazyLock::new(Mutex::default);

fn queue() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a cover may be missing, by what the store knows. Files are only opened for one Mod at
/// a time, when it is drawn.
fn is_pending(folder: &Path, imported: bool) -> Result<bool> {
    static OLD_MASK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)__texture_char_[^"\\]+(?:\[alph[ae]\]|_alpha)\.png"#).expect("a valid pattern")
    });
    let owner = store::owner(folder);
    let mark = store::get(&owner, MARK)?;
    let (drawn, kept) = (mark.as_ref().and_then(|mark| mark.as_number()), mark.as_ref().and_then(|mark| mark.as_text()));
    if !imported && (drawn == Some(VERSION) || kept == Some(KEPT)) {
        return Ok(false);
    }
    if !imported && (drawn == Some(4.) || kept == Some("kept:4")) {
        // Nothing but separate masks looks different since.
        let bindings = store::text(&owner, files::BINDING_FIELD)?.unwrap_or_default();
        if !bindings.is_empty() && !OLD_MASK.is_match(&bindings) {
            return Ok(false);
        }
    }
    Ok(match store::text(&owner, "selection")?.filter(|selection| !selection.is_empty()) {
        // A picture the user set has no version of ours.
        Some(selection) if selection == gallery::CUSTOM => drawn.is_some(),
        // Older imports guessed a picture. One the user picked stays.
        Some(_) => store::get(&owner, "previewPicked")?.is_none(),
        None => true,
    })
}

/// Whether the cover may be replaced now that the contents are known.
fn is_replaceable(folder: &Path, listing: &PreviewListing, imported: bool) -> Result<bool> {
    if !is_pending(folder, imported)? {
        return Ok(false);
    }
    let owner = store::owner(folder);
    let selection = store::text(&owner, "selection")?.filter(|selection| !selection.is_empty());
    if selection.as_deref() == Some(gallery::CUSTOM) {
        return Ok(true);
    }
    if selection.as_deref().is_some_and(|selection| gallery::image_path(folder, selection).is_none()) {
        return Ok(true);
    }
    if gallery::has_legacy_choice(folder, selection.as_deref()) {
        return Ok(false);
    }
    // An import can have picked a page of a model or a mask. Without a choice the ranked list
    // decides, not a picture at the top of the folder.
    Ok(selection.is_none_or(|selection| {
        let lower = selection.to_ascii_lowercase();
        listing.atlas_files.contains(&selection)
            || ["[alpha].png", "[alphe].png", "_alpha.png"].iter().any(|mark| lower.ends_with(mark))
    }))
}

/// The items to try as a cover, best first.
fn candidates(listing: &PreviewListing) -> Vec<&PreviewItem> {
    const ROLES: [Role; 5] = [Role::Dynamic, Role::Front, Role::Build, Role::Other, Role::Back];
    if let Some(ranked) = &listing.card_items {
        let shown = |item: &&PreviewItem| matches!(item.kind, ItemKind::Spine | ItemKind::Image | ItemKind::Portrait);
        return ranked.iter().filter_map(|id| listing.item(id)).filter(shown).collect();
    }
    // Lists without a ranking: the moving model, artwork and whole portraits before small
    // figures. Never a loose mask or a page of a model.
    let place = |item: &PreviewItem| ROLES.iter().position(|role| Some(*role) == item.role);
    let models = listing.items.iter().filter(|item| item.kind == ItemKind::Spine && place(item).is_some());
    let model = models.min_by_key(|item| place(item));
    let is_art = |item: &&PreviewItem| match item.kind {
        ItemKind::Portrait => true,
        ItemKind::Image => {
            !listing.atlas_files.contains(&item.source)
                && !preview::is_mask(&item.name)
                && !item.name.to_ascii_lowercase().contains("__page")
                && match item.category {
                    Some(
                        ItemCategory::Illustration | ItemCategory::StoryPortrait | ItemCategory::Cg | ItemCategory::Background,
                    ) => true,
                    None | Some(ItemCategory::Other) => model.is_none(),
                    Some(_) => false,
                }
        }
        _ => false,
    };
    let art = listing.items.iter().filter(is_art);
    match model {
        Some(model) if model.role == Some(Role::Dynamic) => std::iter::once(model).chain(art).collect(),
        model => art.chain(model).collect(),
    }
}

/// The cover of an unpacked item as a PNG file.
fn draw(item: &PreviewItem, files: &ItemFiles) -> Result<Option<Vec<u8>>> {
    let picture = if item.kind == ItemKind::Spine {
        spine::draw_model(SpineModel::load(files, item.role)?, SIDE, true)?
    } else {
        let figure = files.variants.first();
        let (name, width, height) = match (&files.image, figure) {
            (Some(name), _) => (name, files.width, files.height),
            (None, Some(figure)) => (&figure.image, figure.width, figure.height),
            (None, None) => return Ok(None),
        };
        let file = files.path(name);
        if width.max(height) <= SIDE {
            return Ok(Some(fs::read(file)?));
        }
        // Only a picture of a card's size goes into the store. The whole one stays unpacked.
        spine::shrink(&file, SIDE)?
    };
    let mut bytes = Cursor::new(Vec::new());
    picture.write_to(&mut bytes, image::ImageFormat::Png)?;
    Ok(Some(bytes.into_inner()))
}

fn refresh(card: &Card) -> Result<()> {
    if !is_pending(&card.folder, card.imported)? {
        return Ok(());
    }
    let source = PreviewSource::Mod { character_name: card.character_name.clone(), mod_name: card.mod_name.clone() };
    let listing = preview::open_for(&source, Priority::Background, false)?;
    let items = candidates(&listing);
    if items.is_empty() || !is_replaceable(&card.folder, &listing, card.imported)? {
        if is_pending(&card.folder, card.imported)? {
            let owner = store::owner(&card.folder);
            let drawn = store::get(&owner, MARK)?.is_some_and(|mark| mark.as_number().is_some());
            if drawn { store::set(&owner, MARK, VERSION)? } else { store::set(&owner, MARK, KEPT)? }
        }
        return Ok(());
    }
    let mut failure = None;
    for item in items {
        let mut request = ExtractRequest::new(source.clone(), listing.key.clone(), vec![item.id.clone()]);
        request.priority = Priority::Background;
        let drawn = preview::extract(&request).and_then(|mut results| match results.remove(&item.id) {
            Some(files) if files.error.is_none() => draw(item, &files),
            _ => Ok(None),
        });
        // The user can have picked or pasted a picture meanwhile.
        if !is_pending(&card.folder, card.imported)? {
            return Ok(());
        }
        match drawn {
            Ok(Some(bytes)) if !bytes.is_empty() => {
                let image = gallery::set_custom_image(&card.folder, &bytes, ".png", Some(VERSION))?;
                notify_mods_changed(ModsChanged {
                    mod_name: Some(card.mod_name.clone()),
                    reason: ChangeReason::Preview,
                    resources_unchanged: true,
                    preview: Some(PreviewChange {
                        image: Some(image),
                        image_id: Some(gallery::CUSTOM.to_owned()),
                        gallery_changed: true,
                    }),
                    ..ModsChanged::of(GAME, &card.character_name)
                });
                return Ok(());
            }
            Ok(_) => {}
            Err(error) => failure = Some(error),
        }
    }
    // Something that could not be read is tried again another time, not remembered as empty.
    failure.map_or(Ok(()), Err)
}

/// Draws what waits, one after another, shown as one task.
fn drain(job: &JobHandle, cancel: &task::CancelToken) -> Result<()> {
    let mut done = 0;
    loop {
        // Builds and switches go first.
        while service::is_busy() && cancel.sleep(Duration::from_secs(2)) {}
        let mut queue = queue();
        queue.current = None;
        if cancel.is_canceled() {
            queue.cards.clear();
            return Err(crate::error::canceled());
        }
        let Some(card) = queue.cards.pop_front() else { return Ok(()) };
        let total = done + queue.cards.len() as u64 + 1;
        queue.current = Some(card.folder.clone());
        drop(queue);
        job.progress(JobProgress::phase("downloads.jobs.phases.thumbnail").of(done, total));
        if let Err(error) = refresh(&card) {
            job.log(&format!("{}/{}: {error:#}", card.character_name, card.mod_name));
        }
        done += 1;
    }
}

fn start() {
    let mut own = queue();
    if own.running || own.cards.is_empty() {
        return;
    }
    own.running = true;
    drop(own);
    task::detach("arknights-covers", || {
        loop {
            let cancel = task::CancelToken::new();
            let spec = JobSpec::new("arknights-previews", "downloads.jobs.kinds.arknightsPreviews").cancel(&cancel);
            let _ = jobs::track(spec, |job| drain(job, &cancel));
            let mut own = queue();
            own.current = None;
            if own.cards.is_empty() {
                own.running = false;
                return;
            }
        }
    });
}

/// The Mods of a character or of the whole library, by their folders alone.
fn cards(character_name: Option<&str>) -> Result<Vec<Card>> {
    let card = |character_name: &str, folder: PathBuf, mod_name: String| Card {
        folder,
        character_name: character_name.to_owned(),
        mod_name,
        imported: false,
        visible: false,
    };
    if let Some(name) = character_name {
        let Some(entry) = directories::resolve_character_folder(name, GAME) else { return Ok(Vec::new()) };
        let mods = directories::mod_folders(&entry.root, GAME);
        return Ok(mods.into_iter().map(|own| card(&entry.display_name, own.path, own.mod_name)).collect());
    }
    let library = service::paths().library;
    if !library.exists() {
        return Ok(Vec::new());
    }
    let mut found = directories::read_character_inventory(&library, GAME)?;
    let mut cards = Vec::new();
    for entry in &found.entries {
        let mods = found.listings.remove(&entry.root).unwrap_or_default().mods;
        cards.extend(mods.into_iter().map(|own| card(&entry.display_name, own.path, own.mod_name)));
    }
    Ok(cards)
}

fn supported() -> bool {
    service::supports_capability("preview-serve-v1")
}

/// Runs work a page does not wait for. What fails is tried again by the next sweep.
fn background(work: impl FnOnce() -> Result<()> + Send + 'static) {
    task::detach("arknights-cover-list", move || {
        if !supported() {
            return;
        }
        match work() {
            Ok(()) => start(),
            Err(error) => warn!("covers of Arknights Mods: {error:#}"),
        }
    });
}

/// Draws the missing covers of the whole library in the background.
pub fn sweep() {
    background(|| {
        let cards = cards(None)?;
        let queued: HashSet<PathBuf> = queue().cards.iter().map(|card| card.folder.clone()).collect();
        for card in cards {
            if !queued.contains(&card.folder) && is_pending(&card.folder, false)? {
                queue().cards.push_back(card);
            }
        }
        Ok(())
    });
}

/// Draws the covers of a character next, for the page the user is looking at.
pub fn prioritize(character_name: &str) {
    let name = character_name.to_owned();
    background(move || {
        let cards = cards(Some(&name))?;
        // A large group asks for the cards on screen instead.
        if cards.len() > EAGER_LIMIT {
            return Ok(());
        }
        for card in cards.into_iter().rev() {
            if is_pending(&card.folder, false)? {
                queue().put_first(card);
            }
        }
        Ok(())
    });
}

/// Draws the cover of a Mod that is on screen next.
pub fn visible(folder: &Path, character_name: &str, mod_name: &str) {
    if queue().current.as_deref() == Some(folder) || !supported() || !is_pending(folder, false).unwrap_or(false) {
        return;
    }
    let mut own = queue();
    own.put_first(Card {
        folder: folder.to_owned(),
        character_name: character_name.to_owned(),
        mod_name: mod_name.to_owned(),
        imported: false,
        visible: true,
    });
    // Cards that were scrolled past are given up. What was imported is not.
    let mut seen = 0;
    own.cards.retain(|card| {
        seen += usize::from(card.visible);
        !card.visible || seen <= VISIBLE_LIMIT
    });
    drop(own);
    start();
}

/// Draws the cover of a version that was just imported or converted, even when an earlier one of
/// the same name had a cover.
pub fn schedule(folder: &Path) {
    let folder = folder.to_owned();
    background(move || {
        let Some(found) = layout::identify(&service::paths().library, &folder) else { return Ok(()) };
        if is_pending(&folder, true)? {
            let mut queue = queue();
            queue.cards.retain(|card| card.folder != folder);
            queue.cards.push_front(Card {
                folder,
                character_name: catalog::display_name(&found.name.character_name, GAME),
                mod_name: found.name.mod_name,
                imported: true,
                visible: false,
            });
        }
        Ok(())
    });
}

impl Queue {
    /// Puts a card in front, or the one that already waits for the same Mod.
    fn put_first(&mut self, card: Card) {
        let waiting = self.cards.iter().position(|other| other.folder == card.folder);
        let card = waiting.and_then(|at| self.cards.remove(at)).unwrap_or(card);
        self.cards.push_front(card);
    }
}
