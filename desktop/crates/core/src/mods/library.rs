//! A character's installed Mods: the list, the details of one, and what can be done to it.

use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap},
};

use super::{
    appearance::{SectionQuery, resolve_section_id},
    conflicts::{self, Conflict},
    hotkeys::{self, HotkeyGroup},
    ini_files,
    loaders::{self, CompanionMod, EffMod, LoaderInfo, PrimaryFields, Route},
    metadata::{self, Metadata},
    preview_gallery::{self, Gallery, PreviewOptions},
    selection::{
        self, Confirmed, QueueState, ReloadState, SwitchedMod, ToggleBatch, ToggleContext, ToggleRequest, ToggleState,
        Toggled,
    },
    source_links, store,
};
use crate::{
    characters::{
        catalog, directories, hidden,
        images::{self, ImageSource},
        inventory::ModFolder,
        library::library_of,
        skins::{self, AppearanceSection, BASE_APPEARANCE_SECTION_ID},
    },
    desktop::notifications::{
        ALL_CHARACTERS, ChangeReason, ModsChanged, PreviewChange, notify_character_list_changed, notify_mods_changed,
    },
    developer::marked,
    games::{
        arknights::{
            self,
            appearance::{AppearanceScope, ContentType},
        },
        definitions::{self, ARKNIGHTS, DISABLED_PREFIX},
        settings::{self, AddedTimes},
    },
    overlay::helper,
    persist::{
        service::{self as persist, PrepareOptions},
        tracking::is_persist_bridge_enabled,
    },
    prelude::*,
    support::{
        collate,
        logger::{self, Area, Level},
    },
    system::files,
};

/// The archive a Mod came from, kept when it needed a password.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArchiveInfo {
    pub file: String,
    pub password: String,
}

/// An installed Mod.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Mod {
    /// Names the Mod in every call: its folder without `DISABLED_`, for another loader's Mod
    /// perhaps with that loader's name behind it.
    pub name: String,
    pub display_name: String,
    /// The user or the author gave `display_name`; otherwise it is made from the folder.
    pub custom_display_name: bool,
    /// The folder's name on disk.
    pub original_name: String,
    pub enabled: bool,
    pub path: PathBuf,
    /// `None` also in a list too long to look for them, see [`ModList::covers_deferred`].
    pub preview: Option<ImageSource>,
    /// Milliseconds since 1970.
    pub added_at: i64,
    pub tags: Vec<String>,
    pub notes: String,
    pub hotkey_aliases: BTreeMap<String, String>,
    pub source_url: Option<String>,
    pub archive_info: Option<ArchiveInfo>,
    /// The loader's id and label while the game has several.
    pub loader: Option<String>,
    pub loader_label: Option<String>,
    /// Another loader's Mod: actions on scripts and saved variables do not apply.
    pub companion: bool,
    pub eff: Option<EffMod>,
    /// An Unreal package, which has no scripts.
    pub pak: bool,
    pub appearance_section_id: String,
    /// Arknights: what the version holds, by part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<AppearanceScope>,
    /// Arknights: why the last import could not convert it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub import_issue: Option<String>,
    /// Arknights: the package the version was cut from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_name: Option<String>,
    pub pinned: bool,
    /// The place among the pinned Mods.
    pub pinned_index: Option<usize>,
    /// Waits for the user to confirm its conflicts.
    pub pending_enabled: bool,
    pub conflicts: Vec<Conflict>,
    pub marked: bool,
}

impl Mod {
    pub fn has_conflict(&self) -> bool {
        !self.conflicts.is_empty()
    }
}

/// The Mods page of a character.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModList {
    pub mods: Vec<Mod>,
    pub sections: Vec<AppearanceSection>,
    pub enabled_section_ids: Vec<String>,
    pub toggle_queue: QueueState,
    pub loaders: Vec<LoaderInfo>,
    pub character_aliases: Vec<String>,
    /// The list is long: rows ask for their picture with [`mod_cover`] when they come into view.
    pub covers_deferred: bool,
}

/// The details of one Mod.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModDetails {
    pub gallery: Gallery,
    pub preview: Option<ImageSource>,
    pub hotkey_groups: Vec<HotkeyGroup>,
}

/// Where a Mod is and how its pictures are read.
#[derive(Clone)]
pub struct PreviewMod {
    pub path: PathBuf,
    /// Set for another loader's Mod.
    pub companion: Option<Route>,
    pub options: PreviewOptions,
}

/// The store field with the archive a Mod came from.
const ARCHIVE_INFO: &str = "archive-info";
/// The store field with the reason an Arknights import could not be converted.
const IMPORT_ISSUE: &str = "arknights-import-issue";

/// A character's Mods over all loaders of the current game.
pub fn list_mods(character_name: &str) -> Result<ModList> {
    let game_id = settings::active_game_id();
    let is_arknights = game_id == ARKNIGHTS;
    if is_arknights {
        arknights::service::ready()?;
    }
    let character = directories::resolve_character_folder(character_name, &game_id)
        .filter(|entry| entry.root.exists())
        .ok_or_else(|| Error::msg(t!("backend.ipc.characters.characterNotFound")))?;
    let keys = directories::CharacterKeys::new(character_name, &game_id, Some(&character));
    let character_dir = character.root;
    let folders = directories::mod_folders(&character_dir, &game_id);
    let definitions = skins::sections_for(&keys);
    let mut scopes = if is_arknights {
        let paths: Vec<PathBuf> = folders.iter().map(|folder| folder.path.clone()).collect();
        arknights::appearance::inspect_appearances(&paths, &definitions)?.into_iter().map(Some).collect()
    } else {
        vec![None; folders.len()]
    };
    scopes.resize_with(folders.len(), || None);

    let page = Page {
        game_id: &game_id,
        character_name,
        definitions: &definitions,
        fields: loaders::primary_fields(&game_id),
        // Pictures of a long list are only looked for once their rows come into view.
        covers_deferred: is_arknights && folders.len() > arknights::thumbnails::EAGER_LIMIT,
    };
    let rows = folders.iter().zip(scopes).map(|(folder, scope)| || page.own_mod(folder, scope)).collect();
    let mut mods = task::parallel(rows, 8);
    // The character's Mods of the other loaders sit in the same list, from their own folders.
    let taken: Vec<String> = mods.iter().map(|item| item.name.clone()).collect();
    let companions = loaders::companion_mods(&game_id, character_name, Some(&character_dir), taken);
    mods.extend(task::parallel(companions.into_iter().map(|item| || companion_mod(item)).collect(), 8));

    let mut added = AddedTimes::open(&game_id);
    for item in &mut mods {
        item.added_at = added.get(character_name, &item.name, &item.path).ms;
    }
    let mods = arrange(mods, &keys);
    let (mut mods, toggle_queue) = selection::for_listing(&game_id, &character_dir, &folders, mods);
    for item in &mut mods {
        item.marked = marked::is_mod_marked(&game_id, character_name, &item.name);
    }
    if let Err(error) = added.save() {
        warn!("times Mods were added: {error:#}");
    }

    let covers_deferred = page.covers_deferred;
    let sections = skins::count_sections(
        definitions,
        mods.iter().map(|item| (item.appearance_section_id.as_str(), item.enabled)),
    );
    Ok(ModList {
        enabled_section_ids: sections
            .iter()
            .filter(|section| section.enabled_count > 0)
            .map(|section| section.section_id.clone())
            .collect(),
        sections,
        toggle_queue,
        loaders: loaders::describe(&game_id),
        character_aliases: catalog::alias_candidates(character_name, &game_id, None),
        covers_deferred,
        mods,
    })
}

/// What every row of one list has in common.
struct Page<'a> {
    game_id: &'a str,
    character_name: &'a str,
    definitions: &'a [AppearanceSection],
    fields: PrimaryFields,
    covers_deferred: bool,
}

impl Page<'_> {
    /// A Mod of the current loader.
    fn own_mod(&self, folder: &ModFolder, scope: Option<AppearanceScope>) -> Mod {
        let owner = store::owner(&folder.path);
        let is_arknights = self.game_id == ARKNIGHTS;
        let metadata = metadata::read_mod_metadata(&folder.path);
        let split: Value = if is_arknights { store::json(&owner, arknights::filing::ORIGIN).unwrap_or_default() } else { Value::Null };
        let appearance_section_id = resolve_section_id(&SectionQuery {
            game_id: self.game_id,
            character_name: self.character_name,
            mod_name: &folder.mod_name,
            mod_dir: &folder.path,
            metadata: Some(&metadata),
            requested: None,
            ignore_stored: false,
            definitions: Some(self.definitions),
            resource_section: scope.as_ref().map(|scope| scope.scope.section_id.as_str()),
        });
        let mut item = described(&folder.mod_name, &folder.path, &metadata);
        if !item.custom_display_name {
            item.display_name = library_of(self.game_id).mod_label(&folder.mod_name).to_owned();
        }
        Mod {
            original_name: folder.name.clone(),
            enabled: folder.enabled,
            preview: if self.covers_deferred { None } else { cover(&folder.path, scope.as_ref()) },
            archive_info: store::json(&owner, ARCHIVE_INFO),
            loader: self.fields.loader.as_ref().map(|(id, _)| id.clone()),
            loader_label: self.fields.loader.as_ref().map(|(_, label)| label.clone()),
            pak: self.fields.pak,
            appearance_section_id,
            import_issue: scope.as_ref().and_then(|_| store::text(&owner, IMPORT_ISSUE).ok().flatten()),
            package_name: split["source"].as_str().filter(|name| !name.is_empty()).map(str::to_owned),
            scope,
            ..item
        }
    }
}

/// The fields that come from a Mod's metadata.
fn described(name: &str, dir: &Path, metadata: &Metadata) -> Mod {
    let title = metadata.display_name();
    Mod {
        name: name.to_owned(),
        display_name: if title.is_empty() { name } else { title }.to_owned(),
        custom_display_name: !title.is_empty(),
        path: dir.to_owned(),
        tags: metadata.tags(),
        notes: metadata.notes().to_owned(),
        hotkey_aliases: metadata.hotkey_aliases(),
        source_url: source_links::read_source_url(metadata),
        ..Default::default()
    }
}

fn companion_mod(companion: CompanionMod) -> Mod {
    let CompanionMod { name, loader_id, loader_label, item, .. } = companion;
    let options = loaders::preview_options(&loader_id, &item.path);
    Mod {
        original_name: name.clone(),
        enabled: item.enabled,
        preview: preview_gallery::find_preview_image(&item.path, &options),
        pak: loader_id == "pak",
        loader: Some(loader_id),
        loader_label: Some(loader_label),
        companion: true,
        eff: item.eff,
        appearance_section_id: BASE_APPEARANCE_SECTION_ID.to_owned(),
        ..described(&name, &item.path, &metadata::read_mod_metadata(&item.path))
    }
}

/// The picture of a card. A name card shows its own art unless the user chose something else.
fn cover(dir: &Path, scope: Option<&AppearanceScope>) -> Option<ImageSource> {
    let card = scope.filter(|scope| scope.content_types.contains(&ContentType::Namecard) && scope.bundles.len() == 1);
    card.and_then(|scope| {
        let part = &scope.bundles[0];
        let bundle = if part.bundle.is_empty() { &part.key } else { &part.bundle };
        ImageSource::file(arknights::art_cover::cover_file(dir, bundle, None).ok()??)
    })
    .or_else(|| preview_gallery::find_preview_image(dir, &PreviewOptions::default()))
}

/// Pinned Mods first, then the user's own order, then the order of the names.
fn arrange(mut mods: Vec<Mod>, keys: &directories::CharacterKeys<'_>) -> Vec<Mod> {
    let order = match keys.read(&["modOrders"]) {
        Ok((_, value)) => value.and_then(|value| Vec::<String>::deserialize(value).ok()).unwrap_or_default(),
        Err(error) => {
            warn!("order of Mods: {error:#}");
            Vec::new()
        }
    };
    if !order.is_empty() {
        let places: HashMap<&str, usize> = order.iter().enumerate().map(|(place, name)| (name.as_str(), place)).collect();
        mods.sort_by(|a, b| match (places.get(a.name.as_str()), places.get(b.name.as_str())) {
            (Some(a), Some(b)) => a.cmp(b),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => collate::compare(&a.name, &b.name),
        });
    }
    let names: Vec<&str> = mods.iter().map(|item| item.name.as_str()).collect();
    let pinned = metadata::pinned_mods_among(keys, &names);
    for item in &mut mods {
        item.pinned_index = pinned.iter().position(|name| *name == item.name);
        item.pinned = item.pinned_index.is_some();
    }
    // A stable sort, so the others keep their order.
    mods.sort_by_key(|item| item.pinned_index.unwrap_or(usize::MAX));
    mods
}

/// The picture of one Mod of the current game, whose row is in view. An Arknights Mod without one
/// has it drawn soon; the new picture arrives as a change with [`ChangeReason::Preview`].
pub fn mod_cover(character_name: &str, mod_name: &str) -> Result<Option<ImageSource>> {
    let game_id = settings::active_game_id();
    let found = resolve_preview_mod(character_name, mod_name, &game_id)?;
    if game_id == ARKNIGHTS {
        arknights::thumbnails::visible(&found.path, character_name, mod_name);
    }
    Ok(preview_gallery::find_preview_image(&found.path, &found.options))
}

/// The other loader's Mod a name means, if that is what it names.
pub(crate) fn loader_route(game_id: &str, character_name: &str, mod_name: &str) -> Option<Route> {
    let folder = directories::resolve_character_path(character_name, game_id);
    loaders::route(game_id, character_name, mod_name, folder.as_deref())
}

pub(crate) fn safe_character_name(name: &str) -> Result<String> {
    skins::assert_safe_path_segment(name, &t!("backend.validation.characterName"))
}

pub(crate) fn safe_mod_name(name: &str) -> Result<String> {
    skins::assert_safe_path_segment(name, &t!("backend.validation.modName"))
}

pub(crate) fn mod_not_found() -> Error {
    Error::msg(t!("backend.ipc.mods.modFolderNotFound"))
}

/// The Mod a page addresses, in whichever loader it is.
pub fn resolve_preview_mod(character_name: &str, mod_name: &str, game_id: &str) -> Result<PreviewMod> {
    preview_with_key(character_name, mod_name, game_id).map(|(found, _)| found)
}

/// Resolve the character once for the loader route, the Mod and the legacy preview folder.
fn preview_with_key(character_name: &str, mod_name: &str, game_id: &str) -> Result<(PreviewMod, String)> {
    let (character_name, mod_name) = (safe_character_name(character_name)?, safe_mod_name(mod_name)?);
    let character = directories::resolve_character_folder(&character_name, game_id);
    let root = character.as_ref().map(|entry| entry.root.as_path());
    if let Some(route) = loaders::route(game_id, &character_name, &mod_name, root) {
        let options = loaders::preview_options(&route.loader_id, &route.item.path);
        return Ok((PreviewMod { path: route.item.path.clone(), companion: Some(route), options }, character_name));
    }
    let character = character.ok_or_else(mod_not_found)?;
    let found = library_of(game_id)
        .find_mod(&character.root, &mod_name)
        .filter(|found| paths::is_inside(&found.path, &character.root))
        .ok_or_else(mod_not_found)?;
    let preview = PreviewMod { path: found.path, companion: None, options: PreviewOptions::default() };
    Ok((preview, character.display_name))
}

/// Tells the windows that a Mod shows another picture. `gallery_changed` when it has one more.
pub fn notify_preview_changed(
    character_name: &str,
    mod_name: &str,
    game_id: &str,
    image: &ImageSource,
    image_id: &str,
    gallery_changed: bool,
) {
    notify_mods_changed(ModsChanged {
        mod_name: Some(mod_name.to_owned()),
        reason: ChangeReason::Preview,
        resources_unchanged: true,
        preview: Some(PreviewChange { image: Some(image.clone()), image_id: Some(image_id.to_owned()), gallery_changed }),
        ..ModsChanged::of(game_id, character_name)
    });
}

/// The pictures and keys of a Mod. With `refresh` other windows read its keys again too.
pub fn mod_details(character_name: &str, mod_name: &str, refresh: bool, game_id: Option<&str>) -> Result<ModDetails> {
    let game_id = game_id.map_or_else(settings::active_game_id, str::to_owned);
    let (found, character_key) = preview_with_key(character_name, mod_name, &game_id)?;
    let gallery = preview_gallery::list_images(&found.path, &found.options);
    let preview = gallery.selected_image().cloned();
    // Another loader binds its own keys; the page shows them from the Mod. Packages have none.
    if found.companion.is_some() || definitions::is_pak_game(&game_id) {
        return Ok(ModDetails { gallery, preview, hotkey_groups: Vec::new() });
    }
    let preview = preview.or_else(|| old_preview(&character_key, mod_name));
    // The scripts are read again whenever the details open.
    let hotkey_groups = hotkey_groups(&found.path, mod_name)?;
    if refresh {
        hotkeys::notify_hotkeys_changed(&game_id, character_name, mod_name);
    }
    Ok(ModDetails { gallery, preview, hotkey_groups })
}

/// A picture the first managers kept in the profile, by the Mod's name.
fn old_preview(character_key: &str, mod_name: &str) -> Option<ImageSource> {
    let folder = images::images_dir().join(character_key);
    let name: String = mod_name.chars().map(|letter| if r#"<>:"/\|?*"#.contains(letter) { '_' } else { letter }).collect();
    let start = format!("{name}_preview");
    let file = std::fs::read_dir(folder).ok()?.flatten().map(|entry| entry.path()).find(|file| {
        let extension = file.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        file.file_name().is_some_and(|name| name.to_string_lossy().starts_with(&start))
            && ["png", "jpg", "jpeg", "webp", "gif"].contains(&extension.as_str())
    });
    ImageSource::file(file?)
}

/// The keys of a Mod by the folder of the script that binds them, the Mod's own menu first.
fn hotkey_groups(mod_dir: &Path, mod_name: &str) -> Result<Vec<HotkeyGroup>> {
    let mut groups: Vec<HotkeyGroup> = Vec::new();
    for script in ini_files::mod_scripts(mod_dir)? {
        let found = hotkeys::parse_hotkeys(&ini_files::read_script(&script)?);
        if found.is_empty() {
            continue;
        }
        let folder = script.file.parent().unwrap_or(mod_dir);
        let relative_path = folder.strip_prefix(mod_dir).unwrap_or(folder).to_string_lossy().replace('\\', "/");
        if let Some(group) = groups.iter_mut().find(|group| group.relative_path == relative_path) {
            group.hotkeys.extend(found);
            continue;
        }
        let name = if relative_path.is_empty() {
            mod_name.to_owned()
        } else {
            folder.file_name().unwrap_or_default().to_string_lossy().into_owned()
        };
        groups.push(HotkeyGroup { name, relative_path, hotkeys: found });
    }
    groups.sort_by(|a, b| collate::compare(&a.relative_path, &b.relative_path));
    let names: Vec<String> = groups.iter().map(|group| group.name.clone()).collect();
    for group in &mut groups {
        group.hotkeys = hotkeys::dedupe_hotkeys(std::mem::take(&mut group.hotkeys));
        group.hotkeys.sort_by_key(|hotkey| !hotkey.is_menu);
        if names.iter().filter(|name| **name == group.name).count() > 1 {
            group.name = if group.relative_path.is_empty() {
                t!("backend.ipc.mods.rootDirectoryLabel", name = group.name)
            } else {
                group.relative_path.clone()
            };
        }
    }
    Ok(groups)
}

/// One switch of a folder.
#[derive(Clone, Debug, Default)]
pub struct ModToggle {
    pub game_id: String,
    pub character_name: String,
    pub mod_name: String,
    pub enable: bool,
    pub auto_reload: bool,
}

/// Switches a Mod of the current loader. In a batch, refreshes and game reloads wait for
/// [`commit_toggle_batch`], which runs them once.
pub fn apply_mod_toggle(toggle: &ModToggle, batch: Option<&mut ToggleBatch>) -> Result<Toggled> {
    let ModToggle { game_id, enable, auto_reload, .. } = toggle;
    let character_name = safe_character_name(&toggle.character_name)?;
    let mod_name = safe_mod_name(&toggle.mod_name)?;
    if *enable {
        hidden::assert_character_visible(&character_name, game_id)?;
    }
    if game_id == ARKNIGHTS {
        let request = arknights::service::ToggleRequest {
            character_name,
            mod_name,
            enable: *enable,
            auto_reload: *auto_reload,
        };
        return match batch {
            Some(batch) => Ok(Toggled { ticket: Some(batch.stage_arknights(request)), ..Default::default() }),
            None => arknights::service::toggle_mod(&request).map(Toggled::from),
        };
    }
    let character_dir = directories::resolve_character_path(&character_name, game_id)
        .ok_or_else(|| Error::msg(t!("backend.imports.local.characterFolderNotFound")))?;
    let (on, off) = (character_dir.join(&mod_name), character_dir.join(format!("{DISABLED_PREFIX}{mod_name}")));
    let (current, target) = if *enable { (off, on) } else { (on, off) };
    if !current.exists() {
        ensure!(target.exists(), mod_not_found());
        return Ok(Toggled { state: ToggleState::AlreadyInState, ..Default::default() });
    }
    // What the game saved for this Mod has to be read before its folder has another name.
    let record = is_persist_bridge_enabled(game_id);
    if record && !enable {
        persist::prepare(game_id, PrepareOptions { publish: false, ..Default::default() })?;
    }
    let renamed = files::rename_mod_directory_with_retry(&current, &target);
    logger::event(
        Area::Mod,
        if renamed.is_ok() { Level::Info } else { Level::Error },
        format!("{} · {character_name} / {mod_name}", if *enable { "ON" } else { "OFF" }),
        json!({ "game": game_id, "from": current, "to": target, "error": renamed.as_ref().err().map(Error::to_string) }),
    );
    renamed?;
    conflicts::clear_conflict_cache(Some(&character_name), game_id);
    if record && *enable {
        persist::prepare(game_id, PrepareOptions::default())?;
    }
    let switched = SwitchedMod { game_id: game_id.clone(), character_name, mod_name };
    if let Some(batch) = batch {
        batch.changed.push(switched);
        let ticket = (*enable && *auto_reload).then(|| batch.defer_reload());
        return Ok(Toggled { ticket, ..Default::default() });
    }
    notify_switched(&[switched]);
    let reload = if *enable && *auto_reload { reload_game(game_id) } else { ReloadState::default() };
    Ok(Toggled { reload, ..Default::default() })
}

fn reload_game(game_id: &str) -> ReloadState {
    match helper::trigger_reload(Some(game_id)) {
        Ok(reload) => ReloadState { reloaded: true, error: None, report: reload.report().cloned() },
        Err(error) => ReloadState { reloaded: false, error: Some(error.to_string()), report: None },
    }
}

fn notify_switched(changed: &[SwitchedMod]) {
    let Some(first) = changed.first() else { return };
    let one_character = changed.iter().all(|item| item.character_name == first.character_name);
    let character = if one_character { &first.character_name } else { ALL_CHARACTERS };
    notify_character_list_changed(ModsChanged {
        mod_name: (changed.len() == 1).then(|| first.mod_name.clone()),
        // An Arknights library was deployed by its own batch.
        resources_unchanged: true,
        ..ModsChanged::of(&first.game_id, character)
    });
}

/// Deploys and reloads once for everything that was switched in the batch.
pub fn commit_toggle_batch(batch: &mut ToggleBatch) -> Result<()> {
    batch.commit_arknights();
    let game_id = batch.changed.first().map(|item| item.game_id.clone());
    if let Some(game_id) = &game_id
        && batch.wants_reload()
    {
        let reload = reload_game(game_id);
        batch.settle_reloads(&reload);
    }
    notify_switched(&batch.changed);
    Ok(())
}

/// One of several switches of a character's Mods.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModSwitch {
    pub mod_name: String,
    pub enable: bool,
    /// The enabled Mods it overlaps give way.
    pub displace: bool,
}

/// How a page, or the in-game window with `overlay`, switches the Mods of a character.
fn toggle_context(character_name: &str, overlay: bool) -> Result<ToggleContext> {
    let game_id = settings::active_game_id();
    let name = safe_character_name(character_name)?;
    let character_name = directories::resolve_character_folder(&name, &game_id).map_or(name, |entry| entry.display_name);
    let auto_reload = if overlay {
        config::read(|config| config.flag("overlayAutoReloadEnabled", false)) && !definitions::is_pak_game(&game_id)
    } else {
        game_id == ARKNIGHTS
    };
    Ok(ToggleContext { game_id, character_name, auto_reload })
}

/// Switches a Mod as a page or the in-game window (`overlay`) asks. With `displace` the enabled
/// Mods it overlaps give way.
pub fn toggle_mod(character_name: &str, mod_name: &str, enable: bool, overlay: bool, displace: bool) -> Result<Toggled> {
    let switch = ModSwitch { mod_name: mod_name.to_owned(), enable, displace };
    toggle_mods(character_name, vec![switch], overlay).pop().unwrap_or_else(|| Err(mod_not_found()))
}

/// Queues all switches at once, in this order, and waits for their batches. One result per switch.
pub fn toggle_mods(character_name: &str, switches: Vec<ModSwitch>, overlay: bool) -> Vec<Result<Toggled>> {
    let context = match toggle_context(character_name, overlay) {
        Ok(context) => context,
        Err(error) => return switches.iter().map(|_| Err(Error::msg(error.to_string()))).collect(),
    };
    let mut requests = Vec::new();
    // `None` stands for the next result of the queue.
    let direct: Vec<Option<Result<Toggled>>> = switches
        .into_iter()
        .map(|switch| match switch_companion(&context, &switch) {
            Ok(None) => {
                requests.push(ToggleRequest {
                    context: context.clone(),
                    mod_name: switch.mod_name.trim().to_owned(),
                    enable: switch.enable,
                    displace: switch.enable && switch.displace,
                });
                None
            }
            Ok(Some(toggled)) => Some(Ok(toggled)),
            Err(error) => Some(Err(error)),
        })
        .collect();
    let mut queued = selection::request_all(requests).into_iter();
    direct
        .into_iter()
        .map(|result| result.or_else(|| queued.next()).unwrap_or_else(|| Err(mod_not_found())))
        .collect()
}

/// Switches another loader's Mod. That loader reads its Mods when the game starts, so there is
/// nothing to queue, to compare or to reload. `None` for a Mod of the current loader.
fn switch_companion(context: &ToggleContext, switch: &ModSwitch) -> Result<Option<Toggled>> {
    let mod_name = safe_mod_name(&switch.mod_name)?;
    if switch.enable {
        hidden::assert_character_visible(&context.character_name, &context.game_id)?;
    }
    let Some(route) = loader_route(&context.game_id, &context.character_name, &mod_name) else { return Ok(None) };
    route.service.set_character_mod_enabled(&route.item, switch.enable)?;
    notify_mods_changed(ModsChanged {
        mod_name: Some(mod_name),
        reason: ChangeReason::Toggle,
        ..ModsChanged::of(&context.game_id, &context.character_name)
    });
    Ok(Some(Toggled { loader: Some(route.loader_id), ..Default::default() }))
}

/// Enables the pending Mods of a character in spite of their conflicts.
pub fn confirm_mod_conflicts(character_name: &str, overlay: bool) -> Result<Confirmed> {
    selection::confirm(&toggle_context(character_name, overlay)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        mods::actions::{move_mod_to_character, pin_mod, rename_mod, select_mod_preview},
        support::testing,
    };
    use std::{
        fs,
        sync::{Arc, Mutex},
    };

    const GAME: &str = "wuthering-waves";
    const CHARACTER: &str = "测试角色";

    fn names(list: &ModList) -> Vec<(String, bool, bool)> {
        list.mods.iter().map(|item| (item.name.clone(), item.enabled, item.pending_enabled)).collect()
    }

    fn row(name: &str, enabled: bool, pending: bool) -> (String, bool, bool) {
        (name.to_owned(), enabled, pending)
    }

    #[test]
    fn mods_are_listed_switched_named_and_moved_over_their_folders() {
        let _exclusive = testing::exclusive();
        let folder = tempfile::tempdir().unwrap();
        let mods = folder.path().join("Mods");
        for (name, text) in [
            ("测试角色/A/mod.ini", "[TextureOverrideBody]\nhash = 11112222\n[KeySwap]\nkey = F6\n$hair = 0,1\n"),
            ("测试角色/A/preview.png", "a"),
            ("测试角色/DISABLED_B/b.ini", "hash = 11112222\n"),
            ("测试角色/DISABLED_B/sub/c.ini", "[KeyMenu]\nkey = ctrl F7\n"),
            ("测试角色/DISABLED_B/sub/second.jpg", "b"),
            ("测试角色/C/c.ini", ""),
            ("另一角色/说明.txt", ""),
        ] {
            let file = mods.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        config::update(|config| {
            config.set("activeGameId", GAME);
            config.set("games", json!([{ "id": GAME, "name": "鸣潮", "modFolderPath": mods }]));
            for field in ["pinnedMods", "modOrders", "modAddedAt", "persistBridgeByGame"] {
                config.set(field, json!({}));
            }
            Ok(())
        })
        .unwrap();
        let applied = Arc::new(Mutex::new(Vec::new()));
        let _listening = selection::TOGGLE_QUEUE_CHANGED.listen({
            let applied = applied.clone();
            move |change| applied.lock().unwrap().extend(change.applied.iter().map(|item| item.mod_name.clone()))
        });

        let list = list_mods(CHARACTER).unwrap();
        assert_eq!(names(&list), [row("A", true, false), row("C", true, false), row("B", false, false)]);
        let own = &list.mods[0];
        assert!(matches!(&own.preview, Some(ImageSource::File { path, .. }) if path.ends_with("preview.png")));
        assert!(own.added_at > 0 && own.loader.is_none() && !own.companion);
        assert_eq!((list.sections[0].mod_count, list.enabled_section_ids.as_slice()), (3, &["base".to_owned()][..]));

        // B replaces the same buffer as A, so it waits; giving way lets it in.
        let waiting = toggle_mod(CHARACTER, "B", true, false, false).unwrap();
        assert_eq!((waiting.state, waiting.conflicts[0].mods.len()), (ToggleState::Pending, 2));
        assert!(list_mods(CHARACTER).unwrap().mods.iter().any(|item| item.name == "B" && item.pending_enabled));
        let switches = vec![
            ModSwitch { mod_name: "C".into(), enable: false, displace: false },
            ModSwitch { mod_name: "B".into(), enable: true, displace: true },
            ModSwitch { mod_name: "../x".into(), enable: true, displace: false },
        ];
        let results = toggle_mods(CHARACTER, switches, false);
        assert_eq!(results[1].as_ref().unwrap().displaced, ["A"]);
        assert!(results[0].is_ok() && results[2].is_err());
        assert!(mods.join("测试角色/DISABLED_A").exists() && mods.join("测试角色/B").exists());
        assert_eq!(*applied.lock().unwrap(), ["C", "B"]);
        assert_eq!(toggle_mod(CHARACTER, "B", true, false, false).unwrap().state, ToggleState::AlreadyInState);
        assert!(toggle_mod(CHARACTER, "gone", true, false, false).is_err());

        assert_eq!(rename_mod(CHARACTER, "C", "新的名字").unwrap(), "C", "presets know the folder's name");
        assert!(pin_mod(CHARACTER, "C", None).unwrap());
        select_mod_preview(CHARACTER, "B", "sub/second.jpg", None).unwrap();
        let list = list_mods(CHARACTER).unwrap();
        assert_eq!((list.mods[0].display_name.as_str(), list.mods[0].custom_display_name, list.mods[0].pinned), ("新的名字", true, true));

        let details = mod_details(CHARACTER, "B", false, None).unwrap();
        assert_eq!(details.gallery.selected.as_deref(), Some("sub/second.jpg"));
        let groups: Vec<_> = details.hotkey_groups.iter().map(|group| (group.name.as_str(), group.hotkeys.len())).collect();
        assert_eq!(groups, [("sub", 1)]);
        assert!(details.hotkey_groups[0].hotkeys[0].is_menu);

        let moved = move_mod_to_character(CHARACTER, "C", "另一角色", None).unwrap();
        assert_eq!((moved.path, moved.section_id.as_str()), (mods.join("另一角色").join("DISABLED_C"), "base"));
        assert!(move_mod_to_character(CHARACTER, "B", CHARACTER, None).is_err());
        let there = list_mods("另一角色").unwrap();
        assert_eq!((there.mods[0].display_name.as_str(), there.mods[0].pinned), ("新的名字", false), "the title goes along");
        assert_eq!(names(&list_mods(CHARACTER).unwrap()).len(), 2);
    }
}
