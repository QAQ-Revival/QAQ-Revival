//! Tags, notes and key names of a Mod, and copying them with its cover to another Mod.

use std::{
    collections::BTreeMap,
    sync::{Mutex, PoisonError},
};

use super::Cover;
use crate::{
    characters::images::ImageSource,
    mods::{metadata as store, preview_gallery},
    prelude::*,
};

/// The Mod to copy from.
#[derive(Clone, Debug, Default)]
pub struct CopyModInfo {
    pub mod_path: PathBuf,
    pub mod_name: String,
    pub character_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CopiedModInfo {
    pub source_mod_name: String,
    pub tags: Vec<String>,
    pub has_preview: bool,
    /// A description for the clipboard.
    pub summary: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportedModInfo {
    pub source_mod_name: String,
    pub tags: Vec<String>,
    /// The new cover, when one was copied.
    pub preview: Option<ImageSource>,
}

/// Changes to a Mod's metadata. A missing field stays as it is.
#[derive(Clone, Debug, Default)]
pub struct ModMetaPatch {
    pub tags: Option<Vec<String>>,
    pub notes: Option<String>,
    /// Changed names only; an empty name removes one.
    pub hotkey_aliases: Option<BTreeMap<String, String>>,
}

/// What [`copy_mod_info`] took, until the program ends or another Mod is copied.
struct Copied {
    source_mod_name: String,
    tags: Vec<String>,
    cover: Option<Cover>,
}

static COPIED: Mutex<Option<Copied>> = Mutex::new(None);

fn check_folder(mod_path: &Path) -> Result<()> {
    ensure!(!mod_path.as_os_str().is_empty(), t!("backend.developer.export.modFolderMissing"));
    ensure!(mod_path.exists(), t!("backend.developer.publish.modFolderMissing", resolvedModFolder = mod_path.display()));
    ensure!(mod_path.is_dir(), t!("backend.developer.metadata.invalidModFolder", modPath = mod_path.display()));
    Ok(())
}

/// Keeps the tags and the cover of a Mod for [`import_mod_info`].
pub fn copy_mod_info(source: &CopyModInfo) -> Result<CopiedModInfo> {
    check_folder(&source.mod_path)?;
    let tags = store::read_mod_tags(&source.mod_path);
    let cover = Cover::of(&source.mod_path)?;
    let source_mod_name = match source.mod_name.as_str() {
        "" => source.mod_path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        name => name.to_owned(),
    };
    let mut summary = vec![t!("backend.developer.metadata.infoCopied"), format!("Mod: {source_mod_name}")];
    if !source.character_name.is_empty() {
        summary.push(t!("backend.developer.metadata.characterInfo", characterName = source.character_name));
    }
    summary.push(format!("Tags: {}", if tags.is_empty() { t!("backend.common.none") } else { tags.join(", ") }));
    summary.push(match &cover {
        Some(cover) => t!("backend.developer.metadata.coverInfo", fileName = cover.file_name),
        None => t!("backend.developer.metadata.coverMissing"),
    });
    let copied = CopiedModInfo {
        source_mod_name: source_mod_name.clone(),
        tags: tags.clone(),
        has_preview: cover.is_some(),
        summary: summary.join("\n"),
    };
    *COPIED.lock().unwrap_or_else(PoisonError::into_inner) = Some(Copied { source_mod_name, tags, cover });
    Ok(copied)
}

/// Gives a Mod the tags and the cover that were copied.
pub fn import_mod_info(mod_path: &Path) -> Result<ImportedModInfo> {
    let copied = COPIED.lock().unwrap_or_else(PoisonError::into_inner);
    let copied = copied.as_ref().with_context(|| t!("backend.developer.metadata.clipboardEmpty"))?;
    check_folder(mod_path)?;
    let tags = store::write_mod_tags(mod_path, &copied.tags)?;
    let preview = match &copied.cover {
        Some(cover) => Some(preview_gallery::set_custom_image(mod_path, &cover.bytes, &cover.extension, None)?),
        None => None,
    };
    Ok(ImportedModInfo { source_mod_name: copied.source_mod_name.clone(), tags, preview })
}

/// The names of all keys after a change to some of them.
fn change_aliases(mut aliases: BTreeMap<String, String>, changes: BTreeMap<String, String>) -> BTreeMap<String, String> {
    const LONGEST: usize = 80;
    for (section, alias) in changes {
        match alias.trim() {
            "" => aliases.remove(&section),
            alias => aliases.insert(section, alias.chars().take(LONGEST).collect()),
        };
    }
    aliases
}

pub fn set_mod_meta(mod_path: &Path, patch: ModMetaPatch) -> Result<()> {
    ensure!(!mod_path.as_os_str().is_empty(), t!("backend.developer.metadata.modPathRequired"));
    let mut fields = Map::new();
    if let Some(mut tags) = patch.tags {
        tags.retain(|tag| !tag.is_empty());
        fields.insert("tags".into(), json!(tags));
    }
    if let Some(notes) = patch.notes {
        fields.insert("notes".into(), notes.into());
    }
    if let Some(changes) = patch.hotkey_aliases {
        let aliases = change_aliases(store::read_mod_metadata(mod_path).hotkey_aliases(), changes);
        fields.insert("hotkeyAliases".into(), json!(aliases));
    }
    store::update_metadata(mod_path, fields.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_key_name_removes_it_and_the_others_stay() {
        let map = |pairs: &[(&str, &str)]| -> BTreeMap<_, _> {
            pairs.iter().map(|(section, alias)| ((*section).to_owned(), (*alias).to_owned())).collect()
        };
        let long = "长".repeat(100);
        let changed = change_aliases(map(&[("KeyA", "裙子"), ("KeyB", "b")]), map(&[("KeyB", " "), ("KeyC", &long)]));
        assert_eq!(changed["KeyA"], "裙子");
        assert_eq!((changed.contains_key("KeyB"), changed["KeyC"].chars().count()), (false, 80));
    }

    #[test]
    fn copied_tags_and_cover_arrive_at_another_mod() {
        let _exclusive = crate::support::testing::exclusive();
        let folder = tempfile::tempdir().unwrap();
        let (source, target) = (folder.path().join("A"), folder.path().join("B"));
        for path in [&source, &target] {
            std::fs::create_dir(path).unwrap();
        }
        assert!(import_mod_info(&folder.path().join("missing")).is_err());
        std::fs::write(source.join("tags.json"), r#"{"tags":["黑色",{"name":"Red"}],"notes":"n"}"#).unwrap();
        std::fs::write(source.join("cover.png"), b"picture").unwrap();
        let copied = copy_mod_info(&CopyModInfo { mod_path: source, character_name: "C".into(), ..Default::default() }).unwrap();
        assert_eq!((copied.source_mod_name.as_str(), copied.has_preview), ("A", true));
        assert!(copied.summary.starts_with(&t!("backend.developer.metadata.infoCopied")) && copied.summary.contains("黑色, Red"));
        let imported = import_mod_info(&target).unwrap();
        assert_eq!(imported.tags, ["黑色", "Red"]);
        assert_eq!(store::read_mod_tags(&target), ["黑色", "Red"]);
        assert_eq!(Cover::of(&target).unwrap().unwrap().bytes, b"picture");
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0, "a Mod's folder is never written to");

        let aliases = BTreeMap::from([("KeyA".to_owned(), " 裙子 ".to_owned())]);
        let patch = ModMetaPatch { notes: Some("later".into()), hotkey_aliases: Some(aliases), ..Default::default() };
        set_mod_meta(&target, patch).unwrap();
        let metadata = store::read_mod_metadata(&target);
        assert_eq!((metadata.notes(), metadata.hotkey_aliases()["KeyA"].as_str()), ("later", "裙子"));
        assert_eq!(metadata.tags().len(), 2, "what is not in the patch stays");
    }
}
