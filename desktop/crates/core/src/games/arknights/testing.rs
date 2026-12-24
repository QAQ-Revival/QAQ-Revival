//! A library to test with, below the data folder of the tests.

use std::{
    fs,
    sync::{Mutex, MutexGuard, PoisonError},
};

use super::{
    deployment::{self, Deploy, ModEntry},
    files, layout,
    names::Names,
    placement, upkeep,
};
use crate::{mods::store, prelude::*};

pub const SKINPACK: &str = "skinpack/char_249_mlyss.ab";
pub const ALBUM: &str = "avg/imgs/avg_img_40_0.ab";
/// One outfit's artwork and models.
pub const OUTFIT: [(&str, &str); 4] = [
    ("illust_char_249_mlyss_boc#8.png", SKINPACK),
    ("front_char_249_mlyss_boc#8.png", SKINPACK),
    ("front_char_249_mlyss_boc#8.skel", SKINPACK),
    ("build_char_249_mlyss_boc#8.png", SKINPACK),
];

pub struct Library {
    _folder: tempfile::TempDir,
    /// The database keeps the packages of an older layout by name alone, and the service works
    /// with one library.
    _turn: MutexGuard<'static, ()>,
    pub root: PathBuf,
    pub mods: PathBuf,
    pub names: Names,
}

fn remove_kept_rows() {
    store::with(|database| {
        for table in ["preferences", "archive"] {
            database.execute(&format!("DELETE FROM {table} WHERE owner LIKE 'arknights-layout/%'"), [])?;
        }
        Ok(())
    })
    .unwrap();
}

impl Library {
    pub fn new() -> Self {
        static TURN: Mutex<()> = Mutex::new(());
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        remove_kept_rows();
        fs::create_dir_all(paths::data_root()).unwrap();
        let folder = tempfile::tempdir_in(paths::data_root()).unwrap();
        let root = paths::resolve(folder.path()).join("Arknights");
        let mods = root.join("Mods");
        fs::create_dir_all(&mods).unwrap();
        Self { _folder: folder, _turn: turn, root, mods, names: placement::tests::names() }
    }

    /// A package the way an import leaves it: resources in a folder of their own, bindings in
    /// the database.
    pub fn add(&self, relative: &str, resources: &[(&str, &str)]) -> PathBuf {
        let directory = files::join(&self.mods, relative);
        let mark = &store::digest(relative.as_bytes())[..16];
        let place = directory.join("resources").join(mark);
        fs::create_dir_all(&place).unwrap();
        for (target, _) in resources {
            fs::write(place.join(target), format!("{relative}{target}")).unwrap();
        }
        let list: Vec<_> =
            resources.iter().map(|(target, bundle)| json!({ "file": target, "target": target, "bundle": bundle })).collect();
        let manifest = json!({ "schemaVersion": 1, "resources": list }).to_string();
        fs::write(place.join(files::RESOURCE_MANIFEST), manifest).unwrap();
        for stored in files::store_bindings(&directory, &directory).unwrap() {
            fs::remove_file(files::join(&directory, &stored)).unwrap();
        }
        directory
    }

    /// `character/Mod` of every version, sorted.
    pub fn names(&self) -> Vec<String> {
        let mut names = Vec::new();
        for character in layout::character_folders(&self.mods).unwrap() {
            let versions = layout::versions(&character.root).unwrap();
            names.extend(versions.iter().map(|version| format!("{}/{}", character.name, version.name)));
        }
        names.sort();
        names
    }

    /// Every file of the library.
    pub fn files(&self) -> Vec<String> {
        let entries = walkdir::WalkDir::new(&self.mods).into_iter().map(Result::unwrap);
        let files = entries.filter(|entry| entry.file_type().is_file());
        let mut files: Vec<_> = files.map(|entry| files::relative(entry.path(), &self.mods)).collect();
        files.sort();
        files
    }

    /// What the database has about the library.
    pub fn rows(&self) -> Vec<(String, String, String)> {
        store::with(|database| {
            let query = "SELECT owner,field,CAST(value AS TEXT) FROM preferences WHERE INSTR(owner,?)=1 ORDER BY owner,field";
            let mut rows = database.prepare(query)?;
            let rows = rows.query_map([store::location(&self.mods)], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
        .unwrap()
    }

    pub fn deploy(&self, entries: Vec<ModEntry>, destination: &Path) {
        let options =
            Deploy { library: &self.mods, destination, game: None, changed: None, force: false, can_reuse_build: None };
        deployment::deploy(options, &deployment::prepare(entries, None).unwrap()).unwrap();
    }

    pub fn tidy(&self) -> Option<upkeep::Tidied> {
        let inventory = layout::inventory(&self.mods).unwrap();
        if !upkeep::is_needed(&self.mods, &inventory).unwrap() {
            return None;
        }
        upkeep::tidy(&self.mods, &inventory, &self.names).unwrap()
    }
}
