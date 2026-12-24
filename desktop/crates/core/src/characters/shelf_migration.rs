//! Sorts a library of the older flat layout, `Mods/<Item>/<Mod>`, into tabs on disk
//! ([`shelves`]). It runs by itself when the manager starts or first opens such a library, while
//! its game is closed: a runtime that is running still knows every script by its old path and
//! would write the options back under that.
//!
//! Folders are only renamed within the library, never copied. They gather in a staging folder
//! first, because an item can have the name of its tab (`武器/武器`). The staging folder holds a
//! journal: an interrupted run goes on where it stopped, and one that fails puts everything back,
//! so the flat library goes on working until the next start. The Electron manager writes the same
//! journal, and either manager finishes what the other began.
//!
//! What is kept by path must follow exactly once: `武器` moves to `武器/武器`, and a second time would
//! lead one level further. The database keeps the journal's id with what it changed, and the staging
//! folder keeps the files as they were ([`Repeatable`]).

use std::{fs, io};

use indexmap::IndexMap;

use super::{
    inventory::{Entry, EntryKind},
    item_moves::{self, Move, Repeatable},
    script_paths::{self, Found},
    shelves::{self, Arrangement, Place},
};
use crate::{install::mi_forks::write_atomic, prelude::*};

pub(super) const STAGING: &str = ".qaqr-sorting";
const JOURNAL: &str = "journal.json";
const REMOVED: &str = ".removed";
const ORIGINALS: &str = ".originals";

/// An item and the folder it goes to, relative to the library with forward slashes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PlannedItem {
    name: String,
    to: String,
}

/// The plan, then how far it was carried out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Journal {
    /// Names this run. Journals of older managers have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    items: Vec<PlannedItem>,
    /// Folders that only stood for what is a tab now.
    removed: Vec<String>,
    /// The tabs and kinds the library gets.
    folders: Vec<String>,
    found: Found,
    /// Every folder is in the staging folder, or past it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    staged: bool,
    /// What is kept by path has followed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    carried: bool,
}

/// What the sorting has to know about a game.
pub(super) struct Sorting<'a> {
    pub game_id: &'a str,
    pub roster: &'a [String],
    /// Whether the game's catalogue knows a name.
    pub is_item: &'a dyn Fn(&str) -> bool,
    /// What the scripts name by path, when that was read beforehand. It is the slow part.
    pub found: Option<Found>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Sorted {
    pub items: usize,
    pub removed: Vec<String>,
}

/// A folder a cleanup made for loose files. It is no item and stays where it is.
fn is_set_aside(name: &str) -> bool {
    name.to_lowercase().starts_with("disabled_loose-")
}

fn is_cover(entry: &Entry) -> bool {
    let name = entry.name.to_lowercase();
    let kinds = [".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp"];
    entry.kind == EntryKind::File
        && (kinds.iter().any(|kind| name.ends_with(kind)) || name == "desktop.ini" || name == "thumbs.db")
}

/// Of the names nobody knows, a folder with a Mod's files at its top is a Mod someone dropped in:
/// it stays, for the cleanup to file.
fn plan(mods_path: &Path, sorting: &Sorting, found: Found) -> Result<Journal> {
    let mut items: Vec<(String, Place)> = Vec::new();
    let mut removed = Vec::new();
    for folder in shelves::folders(&shelves::read(mods_path)?) {
        let name = &folder.name;
        if is_set_aside(name) {
            continue;
        }
        let entries = shelves::read(&folder.path)?;
        let place = shelves::place_of_name(name);
        if place.is_some() && entries.iter().all(is_cover) {
            removed.push(name.clone());
            continue;
        }
        let mut is_item = place.is_some() || (sorting.is_item)(name) || !shelves::is_mod(&entries);
        for child in shelves::folders(&entries) {
            is_item = is_item || shelves::is_mod(&shelves::read(&child.path)?);
        }
        if is_item {
            items.push((name.clone(), place.unwrap_or_else(|| shelves::default_place(name))));
        }
    }
    let places: Vec<Place> = items.iter().map(|(_, place)| place.clone()).collect();
    let arrangement = Arrangement::new(sorting.roster, &places);
    let planned =
        |(name, place): (String, Place)| PlannedItem { to: format!("{}/{name}", arrangement.folder_of(&place)), name };
    Ok(Journal {
        id: Some(uuid::Uuid::new_v4().to_string()),
        items: items.into_iter().map(planned).collect(),
        removed,
        folders: arrangement.folders().map(str::to_owned).collect(),
        found,
        ..Default::default()
    })
}

type CarryAlong<'a> = dyn Fn(&str, &Path, &[Move], &Found, Option<&Repeatable>) -> Result<()> + 'a;

/// How folders are renamed and what is kept by their path follows; tests cut both off.
struct Steps<'a> {
    rename: &'a dyn Fn(&Path, &Path) -> io::Result<()>,
    carry_along: &'a CarryAlong<'a>,
}

struct Run<'a> {
    mods_path: &'a Path,
    staging: PathBuf,
    journal: Journal,
    steps: Steps<'a>,
}

impl Run<'_> {
    fn save(&self) -> Result<()> {
        write_atomic(&self.staging.join(JOURNAL), Some(&serde_json::to_vec(&self.journal)?))
    }

    /// Does nothing when an earlier run did it already.
    fn rename(&self, from: &Path, to: &Path) -> Result<()> {
        if !from.exists() {
            return Ok(());
        }
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder)?;
        }
        (self.steps.rename)(from, to).with_context(|| from.display().to_string())
    }

    /// Every folder that moves with its place in the staging folder.
    fn moves(&self) -> Vec<(PathBuf, PathBuf)> {
        let items = self.journal.items.iter().map(|item| (item.name.as_str(), item.to.clone()));
        let removed = self.journal.removed.iter().map(|name| (name.as_str(), format!("{REMOVED}/{name}")));
        items.chain(removed).map(|(name, to)| (self.mods_path.join(name), join(&self.staging, &to))).collect()
    }

    /// The folders at the top of the library the items go to.
    fn tabs(&self) -> Vec<&str> {
        let mut tabs: Vec<&str> = Vec::new();
        for item in &self.journal.items {
            let tab = item.to.split('/').next().unwrap_or_default();
            if !tabs.contains(&tab) {
                tabs.push(tab);
            }
        }
        tabs
    }

    fn sort(&mut self, game_id: &str) -> Result<()> {
        if !self.journal.staged {
            for (from, to) in self.moves() {
                self.rename(&from, &to)?;
            }
            self.journal.staged = true;
            self.save()?;
        }
        for tab in self.tabs() {
            self.rename(&self.staging.join(tab), &self.mods_path.join(tab))?;
        }
        if !self.journal.carried {
            let step =
                |item: &PlannedItem| Move { from: self.mods_path.join(&item.name), to: join(self.mods_path, &item.to) };
            let moves: Vec<Move> = self.journal.items.iter().map(step).collect();
            let run = Repeatable { id: self.journal.id.as_deref(), originals: &self.staging.join(ORIGINALS) };
            (self.steps.carry_along)(game_id, self.mods_path, &moves, &self.journal.found, Some(&run))?;
            self.journal.carried = true;
            self.save()?;
        }
        for folder in &self.journal.folders {
            fs::create_dir_all(join(self.mods_path, folder))?;
        }
        let moved: IndexMap<String, String> =
            self.journal.items.iter().map(|item| (item.name.clone(), item.to.clone())).collect();
        Ok(shelves::write_marker(self.mods_path, Some(&moved))?)
    }

    fn put_back(&self) -> Result<()> {
        if self.journal.staged {
            for tab in self.tabs().into_iter().filter(|tab| !self.staging.join(tab).exists()) {
                self.rename(&self.mods_path.join(tab), &self.staging.join(tab))?;
            }
        }
        for (from, to) in self.moves() {
            self.rename(&to, &from)?;
        }
        Ok(fs::remove_dir_all(&self.staging)?)
    }
}

/// A relative path with forward slashes below a folder.
fn join(folder: &Path, relative: &str) -> PathBuf {
    relative.split('/').fold(folder.to_path_buf(), |path, level| path.join(level))
}

/// Nothing when the library is sorted already.
pub(super) fn sort_library(mods_path: &Path, sorting: Sorting) -> Result<Option<Sorted>> {
    let rename = |from: &Path, to: &Path| fs::rename(from, to);
    sort_with(mods_path, sorting, Steps { rename: &rename, carry_along: &item_moves::carry_along })
}

fn sort_with(mods_path: &Path, mut sorting: Sorting, steps: Steps) -> Result<Option<Sorted>> {
    let staging = mods_path.join(STAGING);
    let file = staging.join(JOURNAL);
    if shelves::is_sorted(mods_path) {
        // The library was done, only its staging folder was not cleared away.
        if staging.exists() {
            item_moves::forget(sorting.game_id, mods_path)?;
            fs::remove_dir_all(&staging)?;
        }
        return Ok(None);
    }
    let journal = match fs::read(&file) {
        Ok(text) => Some(serde_json::from_slice(&text).with_context(|| file.display().to_string())?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let is_new = journal.is_none();
    let journal = match journal {
        Some(journal) => journal,
        None => {
            let found = match sorting.found.take() {
                Some(found) => found,
                None => script_paths::scan(mods_path, mods_path)?,
            };
            plan(mods_path, &sorting, found)?
        }
    };
    let mut run = Run { mods_path, staging, journal, steps };
    if is_new {
        fs::create_dir_all(&run.staging)?;
        run.save()?;
    }
    if let Err(error) = run.sort(sorting.game_id) {
        // Once the options have followed, the next start only finishes the rest.
        if !run.journal.carried
            && let Err(failure) = run.put_back()
        {
            warn!("the folders of {} are put back at the next start: {failure:#}", mods_path.display());
        }
        return Err(error);
    }
    item_moves::forget(sorting.game_id, mods_path)?;
    fs::remove_dir_all(&run.staging)?;
    Ok(Some(Sorted { items: run.journal.items.len(), removed: run.journal.removed }))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::{super::item_moves::move_item, *};
    use crate::{mods::store, persist::relocate::scope_of};

    const GAME: &str = "wuthering-waves";

    /// `<folder>/WWMI/Mods` with these files, or folders for names that end with a slash.
    struct Library {
        _folder: tempfile::TempDir,
        root: PathBuf,
        mods: PathBuf,
        roster: Vec<String>,
    }

    impl Library {
        fn new(files: &[&str]) -> Self {
            let folder = tempfile::tempdir().unwrap();
            let root = folder.path().join("WWMI");
            let roster = ["今汐", "千咲", "NPC", "UI", "武器", "大世界", "滑翔翼", "载具", "功能"];
            let library =
                Self { mods: root.join("Mods"), root, _folder: folder, roster: roster.map(str::to_owned).to_vec() };
            files.iter().for_each(|file| drop(library.write(file, file)));
            library
        }

        fn write(&self, file: &str, text: &str) -> PathBuf {
            let path = join(&self.mods, file.trim_end_matches('/'));
            if file.ends_with('/') {
                fs::create_dir_all(&path).unwrap();
            } else {
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, text).unwrap();
            }
            path
        }

        fn sort(&self) -> Result<Option<Sorted>> {
            self.sort_with(None)
        }

        fn sort_with(&self, steps: Option<Steps>) -> Result<Option<Sorted>> {
            let is_item = |name: &str| name == "今汐";
            let sorting = Sorting { game_id: GAME, roster: &self.roster, is_item: &is_item, found: None };
            match steps {
                Some(steps) => super::sort_with(&self.mods, sorting, steps),
                None => sort_library(&self.mods, sorting),
            }
        }

        fn tree(&self) -> Vec<String> {
            fn walk(folder: &Path, relative: &str, found: &mut Vec<String>) {
                for entry in fs::read_dir(folder).unwrap().flatten() {
                    let name = format!("{relative}{}", entry.file_name().to_string_lossy());
                    if !entry.path().is_dir() {
                        found.push(name);
                    } else if fs::read_dir(entry.path()).unwrap().next().is_none() {
                        found.push(format!("{name}/"));
                    } else {
                        walk(&entry.path(), &format!("{name}/"), found);
                    }
                }
            }
            let mut found = Vec::new();
            walk(&self.mods, "", &mut found);
            found.sort();
            found
        }

        fn user_file(&self) -> PathBuf {
            self.root.join("d3dx_user.ini")
        }
    }

    fn sorted(names: &[&str]) -> Vec<String> {
        let mut names: Vec<_> = names.iter().map(|name| (*name).to_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn an_older_library_is_sorted_and_what_is_kept_by_path_comes_along() {
        let library = Library::new(&[
            "今汐/_cover.png",
            "今汐/A/mod.ini",
            "今汐/DISABLED_B/mod.ini",
            "千咲/",
            "武器/_cover.png",
            "NPC/",
            "功能/desktop.ini",
            "UI/_cover.webp",
            "UI/小地图/ui.ini",
            "滑翔翼/云海/glider.ini",
            "ModularFollow/ModularFollow/m.ini",
            "自建/X/mod.ini",
            "散落的 Mod/mod.ini",
            "说明.md",
            ".mcp.json",
        ]);
        let mods = &library.mods;
        let user = "; AUTOMATICALLY GENERATED\r\n$\\mods\\今汐\\a\\mod.ini\\swap = 2\r\n$\\mods\\UI\\小地图\\ui.ini\\on = 1\r\n$\\pack\\hair = 4\r\n$\\mods\\散落的 mod\\mod.ini\\x = 3\r\n";
        fs::write(library.user_file(), user).unwrap();
        let (scope, owner) = (scope_of(GAME, mods), store::owner(&mods.join("今汐").join("A")));
        store::set(&owner, "selection", "one.png").unwrap();
        store::with(|db| {
            let (name, id) = (r"今汐\a\mod.ini", r"local:mods\今汐\a\mod.ini");
            let namespace = r"mods\今汐\a\mod.ini";
            db.execute(
                "INSERT INTO states(scope,id,kind,name,ns,defaults,modified,removed) VALUES(?,?,'local',?,?,'{}',1,0)",
                [scope.as_str(), id, name, namespace],
            )?;
            db.execute("INSERT INTO bindings VALUES(?,?,?,'今汐/A/mod.ini')", [scope.as_str(), &owner, id])?;
            db.execute("INSERT INTO layers VALUES(?,'shared',?,'{}',1)", [scope.as_str(), namespace])?;
            Ok(())
        })
        .unwrap();

        let mut done = library.sort().unwrap().unwrap();
        done.removed.sort();
        assert_eq!((done.items, done.removed), (6, sorted(&["NPC", "功能", "武器"])));
        let expected = [
            ".mcp.json",
            shelves::MARKER,
            "NPC/",
            "_场景与载具_/大世界/",
            "_场景与载具_/滑翔翼/滑翔翼/云海/glider.ini",
            "_场景与载具_/载具/",
            "公用/ModularFollow/ModularFollow/m.ini",
            "其他/",
            "功能/",
            "散落的 Mod/mod.ini",
            "武器/",
            "界面/UI/_cover.webp",
            "界面/UI/小地图/ui.ini",
            "角色/今汐/A/mod.ini",
            "角色/今汐/DISABLED_B/mod.ini",
            "角色/今汐/_cover.png",
            "角色/千咲/",
            "角色/自建/X/mod.ini",
            "说明.md",
        ];
        assert_eq!(library.tree(), sorted(&expected));
        let expected = user.replace(r"mods\今汐", r"mods\角色\今汐").replace(r"mods\UI", r"mods\界面\UI");
        assert_eq!(fs::read_to_string(library.user_file()).unwrap(), expected);
        let moved = store::owner(&mods.join("角色").join("今汐").join("A"));
        assert_eq!(store::text(&moved, "selection").unwrap().as_deref(), Some("one.png"));
        let row =
            |sql: &str| {
                store::with(|db| {
                    Ok(db.query_row(sql, [&scope], |row| {
                        Ok([0, 1, 2].map(|column| row.get(column).unwrap_or_default()))
                    })?)
                })
                .unwrap()
            };
        let name = r"角色\今汐\a\mod.ini";
        let id = format!(r"local:mods\{name}");
        let states: [String; 3] = row("SELECT id,name,ns FROM states WHERE scope=?");
        assert_eq!(states, [id.clone(), name.to_owned(), format!(r"mods\{name}")]);
        let bindings: [String; 3] = row("SELECT owner,id,source FROM bindings WHERE scope=?");
        assert_eq!(bindings, [moved, id, "角色/今汐/A/mod.ini".to_owned()]);
        assert_eq!(row("SELECT ns,layer,ns FROM layers WHERE scope=?")[0], format!(r"mods\{name}"));
        let marker: Value = crate::json_store::read(&mods.join(shelves::MARKER)).unwrap();
        assert_eq!((&marker["version"], &marker["moved"]["UI"]), (&json!(3), &json!("界面/UI")));

        // A second start has nothing to do, also after the player rearranged it.
        fs::rename(mods.join("武器"), mods.join("兵器")).unwrap();
        fs::create_dir(mods.join(STAGING)).unwrap();
        assert_eq!(library.sort().unwrap(), None);
        assert!(!mods.join(STAGING).exists());
        assert!(!mods.join("武器").exists());
        // Later moves of one folder take the same things along.
        let to = mods.join("兵器").join("今汐");
        move_item(GAME, mods, &mods.join("角色").join("今汐"), &to).unwrap();
        let user = fs::read_to_string(library.user_file()).unwrap();
        assert!(user.contains("\r\n$\\mods\\兵器\\今汐\\a\\mod.ini\\swap = 2\r\n"), "{user}");
        let error = move_item(GAME, mods, &mods.join("角色").join("千咲"), &to).unwrap_err();
        assert_eq!(error_code(&error), Some(item_moves::TAKEN));
    }

    #[test]
    fn sorting_that_fails_puts_everything_back_and_one_that_was_cut_off_goes_on() {
        let files = ["今汐/A/mod.ini", "武器/剑/mod.ini", "NPC/_cover.png", "大世界/山/mod.ini"];
        let library = Library::new(&files);
        let before = library.tree();
        let rename = |from: &Path, to: &Path| fs::rename(from, to);
        let locked =
            |_: &str, _: &Path, _: &[Move], _: &Found, _: Option<&Repeatable>| -> Result<()> { bail!("locked") };
        let error = library.sort_with(Some(Steps { rename: &rename, carry_along: &locked })).unwrap_err();
        assert_eq!((error.to_string().as_str(), library.tree()), ("locked", before));

        // Cut off at every rename in turn; the next start finishes from there.
        let after = sorted(&[
            shelves::MARKER,
            "NPC/",
            "_场景与载具_/大世界/大世界/山/mod.ini",
            "_场景与载具_/滑翔翼/",
            "_场景与载具_/载具/",
            "其他/",
            "功能/",
            "武器/武器/剑/mod.ini",
            "界面/",
            "角色/今汐/A/mod.ini",
        ]);
        for stop in 0..=7 {
            let library = Library::new(&files);
            let count = Cell::new(0);
            // A cut leaves no time to put things back.
            let rename = |from: &Path, to: &Path| {
                count.set(count.get() + 1);
                if count.get() > stop { Err(io::Error::other("cut off")) } else { fs::rename(from, to) }
            };
            let steps = Steps { rename: &rename, carry_along: &item_moves::carry_along };
            assert_eq!(library.sort_with(Some(steps)).is_ok(), stop == 7);
            // With the very first one nothing has moved yet.
            assert_eq!(library.mods.join(STAGING).exists(), (1..7).contains(&stop));
            assert_eq!(library.sort().unwrap().is_some(), stop < 7);
            assert_eq!(library.tree(), after, "after {stop} renames");
        }
    }

    /// Everything of a sorted library that could be moved twice: the files and the rows of the database.
    fn state(library: &Library) -> Vec<String> {
        let mods = &library.mods;
        let mut found: Vec<String> = library
            .tree()
            .into_iter()
            .map(|file| format!("{file} {}", fs::read_to_string(join(mods, &file)).unwrap_or_default()))
            .collect();
        found.push(fs::read_to_string(library.user_file()).unwrap());
        let (scope, place) = (scope_of(GAME, mods), store::location(mods));
        for sql in [
            "SELECT id,ns FROM states WHERE scope=?1",
            "SELECT owner,source FROM bindings WHERE scope=?1",
            "SELECT owner,field FROM preferences WHERE owner>=substr(?1,instr(?1,'|')+1) AND owner<substr(?1,instr(?1,'|')+1)||'0'",
            "SELECT owner,field FROM preferences WHERE owner=?1",
        ] {
            let rows = store::with(|db| {
                let mut statement = db.prepare(sql)?;
                let rows = statement.query_map([&scope], |row| Ok((row.get(0)?, row.get(1)?)))?;
                Ok(rows.collect::<rusqlite::Result<Vec<(String, String)>>>()?)
            });
            found.extend(
                rows.unwrap().into_iter().map(|(first, second)| format!("{first} {second}").replace(&place, "")),
            );
        }
        found.retain(|line| !line.starts_with(shelves::MARKER));
        found
    }

    #[test]
    fn what_is_kept_by_path_follows_once_wherever_it_was_cut_off() {
        let make = || {
            let library = Library::new(&["武器/剑/a.ini", "Shared/Lib/s.dds"]);
            let lines = [r"filename = ..\..\Shared\Lib\s.dds", r"run = CommandList\Mods\武器\剑\a.ini\Draw"];
            library.write("武器/剑/b.ini", &lines.join("\r\n"));
            fs::write(library.user_file(), "$\\mods\\武器\\剑\\a.ini\\x = 1\n").unwrap();
            let (scope, owner) = (scope_of(GAME, &library.mods), store::owner(&library.mods.join("武器").join("剑")));
            store::set(&owner, "selection", "one.png").unwrap();
            store::with(|db| {
                let (id, namespace) = (r"local:mods\武器\剑\a.ini", r"mods\武器\剑\a.ini");
                let row = [scope.as_str(), id, namespace];
                db.execute("INSERT INTO states(scope,id,kind,name,ns,defaults,modified,removed) VALUES(?,?,'local','',?,'{}',1,0)", row)?;
                db.execute("INSERT INTO bindings VALUES(?,?,?,'武器/剑/a.ini')", [scope.as_str(), &owner, id])?;
                Ok(())
            })
            .unwrap();
            library
        };
        let whole = make();
        whole.sort().unwrap();
        let expected = state(&whole);
        assert!(expected.iter().any(|line| line.contains(r"..\..\..\公用\Shared\Lib\s.dds")), "{expected:?}");
        assert!(expected.contains(&"/武器/武器/剑 selection".to_owned()), "{expected:?}");

        type Carried<'a> = (&'a str, &'a dyn Fn(&dyn Fn() -> Result<()>) -> Result<()>);
        let cut_offs: [Carried; 2] = [
            // The files were changed, but the database was not.
            ("before the commit", &|carry| store::transaction(|| carry().and_then(|()| bail!("cut off")))),
            // All of it followed, but the journal does not say so.
            ("before the journal", &|carry| carry().and_then(|()| bail!("cut off"))),
        ];
        for (name, cut_off) in cut_offs {
            let library = make();
            let is_cut = Cell::new(false);
            let rename = |from: &Path, to: &Path| {
                if is_cut.get() { Err(io::Error::other("cut off")) } else { fs::rename(from, to) }
            };
            let carry_along = |game_id: &str, mods: &Path, moves: &[Move], found: &Found, run: Option<&Repeatable>| {
                is_cut.set(true);
                cut_off(&|| item_moves::carry_along(game_id, mods, moves, found, run))
            };
            assert!(library.sort_with(Some(Steps { rename: &rename, carry_along: &carry_along })).is_err());
            assert!(library.mods.join(STAGING).exists());
            if name == "before the commit" {
                // The next start fails as well: the flat library is as it was, its scripts included.
                let script = join(&library.mods, "武器/武器/剑/b.ini");
                fs::write(script.with_extension("ini.qaqr-update-1"), "half").unwrap();
                let rename = |from: &Path, to: &Path| fs::rename(from, to);
                let fails = |game_id: &str, mods: &Path, moves: &[Move], found: &Found, run: Option<&Repeatable>| {
                    // Both files wait to be changed, and the second one cannot be.
                    let file = library.user_file();
                    let content = fs::read(&file).unwrap();
                    fs::remove_file(&file).unwrap();
                    fs::create_dir(&file).unwrap();
                    let result = item_moves::carry_along(game_id, mods, moves, found, run);
                    fs::remove_dir(&file).unwrap();
                    fs::write(&file, content).unwrap();
                    result
                };
                assert!(library.sort_with(Some(Steps { rename: &rename, carry_along: &fails })).is_err());
                let flat = make();
                assert_eq!(library.tree(), flat.tree());
                let read = |library: &Library| fs::read_to_string(join(&library.mods, "武器/剑/b.ini")).unwrap();
                assert_eq!(read(&library), read(&flat));
                fs::write(library.user_file(), fs::read(flat.user_file()).unwrap()).unwrap();
            }
            library.sort().unwrap();
            assert_eq!(state(&library), expected, "{name}");
        }
    }

    #[test]
    fn scripts_that_name_others_by_where_they_lie_change_along_and_declared_names_stay() {
        let library = Library::new(&["露帕/Lupa/_cover.png", "Shared/Lib/"]);
        let write = |file: &str, lines: &[&str]| library.write(file, &lines.join("\r\n"));
        let untouched = [r"[CommandListDraw]", r"run = CommandList\NPC\Draw", r"filename = ..\Other\a.dds"];
        let untouched = fs::metadata(write("露帕/Lupa/mod.ini", &untouched)).unwrap().modified().unwrap();
        write(
            "露帕/Lupa/NPC/mod.ini",
            &[
                r"; from E:\WWMI\Mods\露帕\x.ini and CommandList\Mods\露帕\Lupa\mod.ini\Old",
                r"run = CommandList\Mods\露帕\Lupa\mod.ini\Draw",
                r"if $\mods\露帕\lupa\a.ini\on == $\Mods\Shared\Lib\lib.ini\on",
                r"filename = E:\WWMI\Mods\露帕\x.dds",
                r"filename = ..\..\..\Shared\Lib\s.dds",
                r"filename = ../../../../ShaderFixes/x.hlsl",
                r"filename = ..\a.dds",
                r"run = CommandList\Mods\露帕\Named\n.ini\Draw",
            ],
        );
        write("露帕/Named/n.ini", &[r"namespace = Mods\露帕\Named\n.ini ; kept", r"filename = res\a.dds"]);
        let user = "$\\mods\\露帕\\named\\n.ini\\on = 1\n$\\mods\\露帕\\lupa\\mod.ini\\on = 2\n$\\mods\\露帕2\\x.ini\\on = 3\n";
        fs::write(library.user_file(), user).unwrap();
        let mods = &library.mods;
        let found = script_paths::scan(mods, mods).unwrap();
        assert_eq!(found.owned, [r"mods\露帕\named\n.ini"]);
        assert_eq!(found.scripts, [r"露帕\Lupa\NPC\mod.ini"]);

        library.sort().unwrap();
        let read = |folder: &str| fs::read_to_string(join(mods, folder).join(r"露帕\Lupa\NPC\mod.ini")).unwrap();
        assert_eq!(
            read("角色").split("\r\n").collect::<Vec<_>>(),
            [
                r"; from E:\WWMI\Mods\露帕\x.ini and CommandList\Mods\露帕\Lupa\mod.ini\Old",
                r"run = CommandList\Mods\角色\露帕\Lupa\mod.ini\Draw",
                r"if $\mods\角色\露帕\lupa\a.ini\on == $\Mods\公用\Shared\Lib\lib.ini\on",
                r"filename = E:\WWMI\Mods\露帕\x.dds",
                r"filename = ..\..\..\..\公用\Shared\Lib\s.dds",
                r"filename = ../../../../../ShaderFixes/x.hlsl",
                r"filename = ..\a.dds",
                r"run = CommandList\Mods\露帕\Named\n.ini\Draw",
            ]
        );
        let time = fs::metadata(join(mods, "角色/露帕/Lupa/mod.ini")).unwrap().modified().unwrap();
        assert_eq!(time, untouched);
        let expected = user.replace(r"露帕\lupa", r"角色\露帕\lupa");
        assert_eq!(fs::read_to_string(library.user_file()).unwrap(), expected);

        // A folder with the same depth keeps the way to what is above it.
        move_item(GAME, mods, &join(mods, "角色/露帕"), &join(mods, "武器/露帕")).unwrap();
        let after = read("武器");
        assert!(after.contains("CommandList\\Mods\\武器\\露帕\\Lupa\\mod.ini\\Draw\r\nif $\\mods\\武器\\露帕\\lupa\\a.ini\\on == $\\Mods\\公用\\Shared"));
        assert!(after.contains("= ..\\..\\..\\..\\公用\\Shared\\Lib\\s.dds\r\nfilename = ../../../../../ShaderFixes"));
    }

    #[test]
    fn a_journal_reads_the_same_in_both_managers() {
        let text = r#"{"items":[{"name":"今汐","to":"角色/今汐"}],"removed":["NPC"],"folders":["角色","NPC"],"found":{"owned":[],"scripts":["今汐\\A\\mod.ini"]},"staged":true}"#;
        let journal: Journal = serde_json::from_str(text).unwrap();
        assert!(journal.id.is_none() && journal.staged && !journal.carried && journal.items[0].to == "角色/今汐");
        assert_eq!(serde_json::to_string(&journal).unwrap(), text);
    }
}
