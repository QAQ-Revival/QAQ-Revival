//! The choices made in the review of an import.

use super::{
    ALL_CHARACTERS, ImportItem, ImportKind, ImportMode, ImportRequest, OTHER_CHARACTER, PreparedImport, PreparedStatus,
    strip_prefix,
};
use crate::{archives::extract::extension, prelude::*};

impl ImportItem {
    /// Reads a scanned folder another way.
    pub fn set_mode(&mut self, mode: ImportMode) {
        if self.plan.is_some() {
            self.mode = mode;
        }
    }

    /// Ticks one source. It can appear in several readings of a folder and is the same in all.
    pub fn set_selected(&mut self, path: &Path, selected: bool) {
        let Some(plan) = &mut self.plan else {
            self.selected = selected;
            return;
        };
        self.selected = true;
        let split = plan.split_options.iter_mut().flat_map(|option| &mut option.items);
        let integrated = plan.integrated_options.iter_mut().map(|option| &mut option.item);
        for entry in split.chain(integrated).chain([&mut plan.whole]).filter(|entry| entry.path == path) {
            entry.selected = selected;
        }
    }

    /// What this item stands for with the current choices.
    pub fn planned(&self) -> Vec<Self> {
        let Some(plan) = &self.plan else { return vec![self.placed("")] };
        let split = || plan.split_options.get(self.split_option.or(plan.default_split)?);
        let integrated = || plan.integrated_options.get(self.integrated_option.or(plan.default_integrated)?);
        let entries: Vec<&Self> = match self.mode {
            ImportMode::Single => Vec::new(),
            ImportMode::Multiple => split().map(|option| option.items.iter().collect()).unwrap_or_default(),
            ImportMode::Integrated => integrated().map(|option| vec![&option.item]).unwrap_or_default(),
        };
        let entries = if entries.is_empty() { vec![&plan.whole] } else { entries };
        let named = |mut entry: Self| {
            // The name typed for the source is the name of the Mod when it stays one.
            if self.mode == ImportMode::Single {
                entry.name.clone_from(&self.name);
            }
            entry.selected &= self.selected;
            entry
        };
        entries.into_iter().map(|entry| named(entry.placed(&plan.root_name))).collect()
    }

    /// Fills in where the item comes from.
    fn placed(&self, root_name: &str) -> Self {
        let mut item = self.clone();
        if item.display_path.is_empty() {
            let parts = [root_name, &item.relative_path].map(|part| part.replace('\\', "/"));
            let parts = parts.iter().map(|part| part.trim_matches('/').trim()).filter(|part| !part.is_empty());
            let path = parts.collect::<Vec<_>>().join("/");
            item.display_path = if path.is_empty() { item.name.clone() } else { path };
        }
        item
    }

    /// `zip`, `folder`, `pkg` and so on.
    pub fn type_label(&self) -> String {
        match self.kind {
            ImportKind::File => Some(extension(&self.path)).filter(|name| !name.is_empty()).unwrap_or("file".into()),
            ImportKind::Disguised => "disguised".into(),
            ImportKind::Folder | ImportKind::FolderPlan => "folder".into(),
            ImportKind::IntegratedPackage => "pkg".into(),
            ImportKind::PakFolder => "pak".into(),
        }
    }
}

/// The items to prepare. A loader chosen for a whole download applies to every Mod in it.
pub fn expand(items: &[ImportItem]) -> Vec<ImportItem> {
    let planned = items.iter().flat_map(|item| {
        item.planned().into_iter().map(|mut entry| {
            if !item.loader.is_empty() {
                entry.loader.clone_from(&item.loader);
            }
            entry
        })
    });
    planned.filter(|entry| entry.selected).collect()
}

/// A character a Mod can be matched to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CharacterTerms {
    pub name: String,
    pub search_terms: Vec<String>,
}

/// The character a Mod's name starts with, or else contains, or [`OTHER_CHARACTER`].
pub fn match_character(mod_name: &str, characters: &[CharacterTerms]) -> String {
    let normalize = |text: &str| -> String {
        text.to_lowercase().chars().filter(|char| !char.is_whitespace() && !matches!(char, '_' | '-' | '·')).collect()
    };
    let name = normalize(mod_name);
    let find = |fits: &dyn Fn(&str) -> bool| {
        characters.iter().find(|character| {
            let terms = std::iter::once(&character.name).chain(&character.search_terms);
            terms.map(|term| normalize(term)).any(|term| !term.is_empty() && fits(&term))
        })
    };
    let found = find(&|term| name.starts_with(term)).or_else(|| find(&|term| name.contains(term)));
    found.map_or_else(|| OTHER_CHARACTER.to_owned(), |character| character.name.clone())
}

/// A row of the review after the analysis.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReviewItem {
    pub selected: bool,
    /// The name of the chosen file.
    pub name: String,
    pub type_label: String,
    pub display_path: String,
    pub prepared: PreparedImport,
    /// The names for the current mode and for installing it as one Mod.
    pub mod_name: String,
    pub single_name: String,
    pub character_name: String,
    /// The outfit the user picked. It does not apply to an integrated pack.
    pub appearance_section_id: Option<String>,
    pub loader: String,
    pub mode: ImportMode,
    pub plan_root: Option<PathBuf>,
}

impl ReviewItem {
    /// Joins an item with the outcome of its analysis. `character` picks the character by name.
    pub fn new(item: &ImportItem, prepared: PreparedImport, character: impl FnOnce(&str) -> String) -> Self {
        let name = if prepared.name.is_empty() { &item.name } else { &prepared.name };
        let single_name = strip_prefix(name, &["DISABLED_"]).to_owned();
        let mut row = Self {
            selected: prepared.status == PreparedStatus::Ready,
            name: item.name.clone(),
            type_label: item.type_label(),
            display_path: item.placed("").display_path,
            character_name: if prepared.managed.is_some() { String::new() } else { character(&single_name) },
            single_name,
            loader: item.loader.clone(),
            plan_root: item.plan_root.clone(),
            prepared,
            ..Default::default()
        };
        let forced = item.mode == ImportMode::Integrated;
        let certain = row.prepared.integrated.is_some() && !row.prepared.integrated_ambiguous;
        row.set_mode(if forced || certain { ImportMode::Integrated } else { ImportMode::Single });
        row
    }

    pub fn set_mode(&mut self, mode: ImportMode) {
        self.mode = mode;
        self.mod_name = match (&self.prepared.managed, mode) {
            (Some(managed), _) => managed.content_type.label(),
            (None, ImportMode::Single) => self.single_name.clone(),
            (None, ImportMode::Multiple) => {
                t!("mods.import.multipleModCount", multiModCount = self.prepared.multi_mods.len())
            }
            (None, ImportMode::Integrated) => t!("characters.import.integratedPackage"),
        };
    }

    /// The steps this row adds to the progress of the install.
    pub fn steps(&self) -> usize {
        let counts = self.prepared.integrated.unwrap_or_default();
        let steps = match self.mode {
            ImportMode::Single => 1,
            ImportMode::Multiple => self.prepared.multi_mods.len(),
            ImportMode::Integrated => counts.items.max(counts.mods),
        };
        steps.max(1)
    }

    pub fn request(&self) -> ImportRequest {
        let character = self.character_name.trim();
        ImportRequest {
            source: self.prepared.source.clone(),
            prepared: self.prepared.prepared.clone(),
            character_name: match self.mode {
                ImportMode::Integrated => ALL_CHARACTERS.into(),
                _ if character.is_empty() => OTHER_CHARACTER.into(),
                _ => character.into(),
            },
            mod_name: self.mod_name.clone(),
            appearance_section_id: self
                .appearance_section_id
                .clone()
                .filter(|_| self.mode != ImportMode::Integrated),
            loader: self.loader.clone(),
            mode: self.mode,
            plan_root: self.plan_root.clone(),
            steps: self.steps(),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imports::{ImportPlan, IntegratedCounts, IntegratedOption, SplitOption};

    fn item(name: &str) -> ImportItem {
        ImportItem { name: name.into(), path: name.into(), ..Default::default() }
    }

    fn planned() -> ImportItem {
        let split = |names: &[&str]| SplitOption {
            items: names.iter().map(|name| ImportItem { relative_path: format!("in\\{name}"), ..item(name) }).collect(),
            ..Default::default()
        };
        ImportItem {
            kind: ImportKind::FolderPlan,
            mode: ImportMode::Multiple,
            split_option: Some(1),
            plan: Some(Box::new(ImportPlan {
                root_name: "Pack".into(),
                whole: item("Pack"),
                split_options: vec![split(&["A"]), split(&["A", "B"])],
                integrated_options: vec![IntegratedOption { item: item("Mods"), ..Default::default() }],
                default_integrated: Some(0),
                ..Default::default()
            })),
            ..item("Pack")
        }
    }

    #[test]
    fn a_folder_stands_for_what_the_chosen_reading_lists() {
        let names = |item: &ImportItem| item.planned().into_iter().map(|entry| entry.name).collect::<Vec<_>>();
        let mut folder = planned();
        assert_eq!(names(&folder), ["A", "B"]);
        assert_eq!(folder.planned()[1].display_path, "Pack/in/B");
        // A source that is in two readings is ticked in both.
        folder.set_selected(Path::new("A"), false);
        folder.loader = "efmi".into();
        let expanded = expand(std::slice::from_ref(&folder));
        assert_eq!(expanded.iter().map(|entry| (entry.name.as_str(), entry.loader.as_str())).collect::<Vec<_>>(), [("B", "efmi")]);
        folder.split_option = Some(0);
        assert!(expand(std::slice::from_ref(&folder)).is_empty());
        folder.set_mode(ImportMode::Integrated);
        assert_eq!(names(&folder), ["Mods"]);
        folder.set_mode(ImportMode::Single);
        folder.name = "My name".into();
        assert_eq!(names(&folder), ["My name"]);
        assert_eq!(item("a.zip").planned()[0].display_path, "a.zip");
    }

    #[test]
    fn a_name_that_starts_with_a_character_wins_over_one_that_contains_another() {
        let character = |name: &str, terms: &[&str]| CharacterTerms {
            name: name.into(),
            search_terms: terms.iter().map(|term| (*term).to_owned()).collect(),
        };
        let characters = [character("安可", &["Encore"]), character("今汐", &["Jin-hsi", "·"]), character("长离", &[])];
        let matched = |name: &str| match_character(name, &characters);
        assert_eq!(matched("安可_Normal"), "安可");
        assert_eq!(matched("Jin Hsi · encore dress"), "今汐");
        assert_eq!(matched("Summer ENCORE v2"), "安可");
        assert_eq!(matched("UnmappedImport"), "其他");
    }

    #[test]
    fn a_review_row_becomes_a_request() {
        let prepared = |integrated: Option<IntegratedCounts>, ambiguous: bool| PreparedImport {
            source: "a.zip".into(),
            name: "DISABLED_礼服".into(),
            integrated,
            integrated_ambiguous: ambiguous,
            multi_mods: vec!["A".into(), "B".into()],
            ..Default::default()
        };
        let counts = IntegratedCounts { characters: 2, mods: 3, items: 4 };
        let mut row = ReviewItem::new(&item("a"), prepared(Some(counts), true), |_| " 安可 ".into());
        assert_eq!((row.mode, row.mod_name.as_str(), row.steps()), (ImportMode::Single, "礼服", 1));
        assert_eq!(row.request().character_name, "安可");
        row.character_name.clear();
        row.appearance_section_id = Some("skin:1".into());
        assert_eq!(row.request().character_name, "其他");
        assert_eq!(row.request().appearance_section_id.as_deref(), Some("skin:1"));
        row.set_mode(ImportMode::Multiple);
        assert_eq!(row.steps(), 2);
        row.set_mode(ImportMode::Integrated);
        assert_eq!((row.request().character_name.as_str(), row.request().steps), ("__all__", 4));
        assert_eq!(row.request().appearance_section_id, None);
        // No doubt that it is a pack, or the user said so.
        assert_eq!(ReviewItem::new(&item("a"), prepared(Some(counts), false), |_| String::new()).mode, ImportMode::Integrated);
        let forced = ImportItem { mode: ImportMode::Integrated, ..item("a") };
        assert_eq!(ReviewItem::new(&forced, prepared(None, false), |_| String::new()).mode, ImportMode::Integrated);
    }
}
