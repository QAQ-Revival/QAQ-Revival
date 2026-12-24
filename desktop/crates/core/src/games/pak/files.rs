//! Unreal Engine packages inside a Mod folder: which files belong together, and what each package replaces.

use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
};

use crate::prelude::*;

const EXTENSIONS: [&str; 4] = [".pak", ".ucas", ".utoc", ".sig"];
const MAX_DEPTH: usize = 12;

/// A package: the files that share a name. The game mounts the `.pak`; with IoStore data beside it, both the table
/// (`.utoc`) and the data (`.ucas`) have to be there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    /// The folder below the Mod's.
    pub folder: PathBuf,
    /// Relative paths by extension, `.pak` and so on.
    pub files: BTreeMap<&'static str, PathBuf>,
    pub complete: bool,
}

/// The name without the `.disabled` other managers append to switch a package off.
pub fn plain_name(name: &str) -> &str {
    match name.len().checked_sub(9).filter(|at| name.is_char_boundary(*at)) {
        Some(at) if name[at..].eq_ignore_ascii_case(".disabled") => &name[..at],
        _ => name,
    }
}

/// The name without its extension, and the extension if it is one of a package.
fn split(name: &str) -> Option<(&str, &'static str)> {
    let name = plain_name(name);
    let at = name.rfind('.').filter(|at| *at > 0)?;
    let extension = EXTENSIONS.into_iter().find(|extension| name[at..].eq_ignore_ascii_case(extension))?;
    Some((&name[..at], extension))
}

pub fn is_package_file(name: &str) -> bool {
    split(name).is_some()
}

fn walk(root: &Path, relative: &Path, depth: usize, visit: &mut impl FnMut(PathBuf, String)) {
    let Ok(entries) = fs::read_dir(root.join(relative)) else { return };
    for entry in entries.flatten() {
        let path = relative.join(entry.file_name());
        match entry.file_type() {
            Ok(kind) if kind.is_dir() && depth < MAX_DEPTH => walk(root, &path, depth + 1, visit),
            Ok(kind) if kind.is_file() => visit(path, entry.file_name().to_string_lossy().into_owned()),
            _ => {}
        }
    }
}

/// The packages of a Mod, in the order of their folders and names.
pub fn packages(folder: &Path) -> Vec<Package> {
    let mut found: BTreeMap<String, Package> = BTreeMap::new();
    walk(folder, Path::new(""), 0, &mut |path, name| {
        let Some((stem, extension)) = split(&name) else { return };
        let folder = path.parent().unwrap_or(Path::new("")).to_path_buf();
        let key = folder.join(stem).to_string_lossy().to_lowercase();
        found
            .entry(key)
            .or_insert_with(|| Package { name: stem.to_owned(), folder, files: BTreeMap::new(), complete: false })
            .files
            .insert(extension, path);
    });
    found
        .into_values()
        .filter_map(|mut package| {
            let has = |extension| package.files.contains_key(extension);
            let (pak, table, data) = (has(".pak"), has(".utoc"), has(".ucas"));
            package.complete = pak && table == data;
            (pak || table || data).then_some(package)
        })
        .collect()
}

/// Whether the folder holds a package the game can load.
pub fn has_packages(folder: &Path) -> bool {
    packages(folder).iter().any(|package| package.complete)
}

const TOC_MAGIC: &[u8; 16] = b"-==--==--==--==-";
const EXPORT_BUNDLE: u8 = 1;

/// The asset ids a `.utoc` lists: entries of 12 bytes after its header, the last byte being the kind.
fn toc_assets(file: &Path) -> Option<Vec<String>> {
    let mut file = File::open(file).ok()?;
    let mut header = [0_u8; 32];
    file.read_exact(&mut header).ok()?;
    let number = |at: usize| u32::from_le_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]);
    let (start, count) = (number(20), number(24));
    if &header[..16] != TOC_MAGIC || !(32..=4096).contains(&start) || !(1..=1_000_000).contains(&count) {
        return None;
    }
    let mut table = vec![0; count as usize * 12];
    file.seek(SeekFrom::Start(start.into())).ok()?;
    file.read_exact(&mut table).ok()?;
    let assets = table.chunks_exact(12).filter(|entry| entry[11] == EXPORT_BUNDLE);
    Some(assets.map(|entry| crate::support::hash::hex(&entry[..8])).collect())
}

/// The ids of the assets a Mod replaces. Two Mods with one in common replace the same asset, and only one shows.
pub fn assets(folder: &Path) -> Vec<String> {
    let mut seen = HashSet::new();
    packages(folder)
        .iter()
        .filter(|package| package.complete)
        .filter_map(|package| toc_assets(&folder.join(package.files.get(".utoc")?)))
        .flatten()
        .filter(|id| seen.insert(id.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table with the given asset ids, after a container header entry of the kind every table has.
    fn toc(ids: &[u64]) -> Vec<u8> {
        let mut bytes = vec![0; 144];
        bytes[..16].copy_from_slice(TOC_MAGIC);
        bytes[20..24].copy_from_slice(&144_u32.to_le_bytes());
        bytes[24..28].copy_from_slice(&(ids.len() as u32 + 1).to_le_bytes());
        for (id, kind) in [(99, 6)].into_iter().chain(ids.iter().map(|id| (*id, EXPORT_BUNDLE))) {
            bytes.extend(id.to_le_bytes());
            bytes.extend([0, 0, 0, kind]);
        }
        bytes
    }

    #[test]
    fn packages_are_grouped_with_their_companions_and_a_lone_pak_is_complete() {
        let folder = tempfile::tempdir().unwrap();
        let write = |name: &str, contents: &[u8]| {
            let file = folder.path().join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, contents).unwrap();
        };
        write("mod/Paks/A_P.pak", b"");
        write("mod/Paks/A_P.utoc", &toc(&[1, 2]));
        write("mod/Paks/A_P.UCAS", b"");
        write("mod/B_P.pak.disabled", b"");
        write("mod/C_P.pak", b"");
        write("mod/C_P.utoc", &toc(&[3]));
        write("mod/readme.txt", b"");
        let mut found: Vec<_> =
            packages(&folder.path().join("mod")).into_iter().map(|item| (item.name, item.complete)).collect();
        found.sort();
        assert_eq!(found, [("A_P".into(), true), ("B_P".into(), true), ("C_P".into(), false)]);
        assert_eq!(assets(&folder.path().join("mod")), ["0100000000000000", "0200000000000000"]);
        write("text/only.txt", b"");
        assert!(!has_packages(&folder.path().join("text")));
        assert_eq!(plain_name("薄荷.pak.Disabled"), "薄荷.pak");
    }
}
