//! Scripts that name something by where it lies in the library, and how they read after folders
//! moved:
//!
//! - a script without a namespace is called after its path, and others use that name:
//!   `run = CommandList\Mods\<Item>\<Mod>\body.ini\Draw`
//! - a file of another item is named relative to the script: `filename = ..\..\<Item>\shared.dds`
//!
//! A script can also declare such a path as its namespace. That is a name like any other: it
//! stays, and so does all that uses it. Texts are handled as bytes: what is not part of a renamed
//! path is never touched, whatever its encoding.

use std::{collections::HashMap, fs, sync::LazyLock};

use regex::bytes::Regex;

use super::inventory::{Entry, EntryKind, read_folder};
use crate::prelude::*;

/// What the scripts of a library name by path, as the journal of a sorting keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Found {
    /// The declared namespaces that are paths, in lower case.
    pub owned: Vec<String>,
    /// The scripts that may have to change, relative to the library.
    pub scripts: Vec<String>,
}

pub(super) fn levels_of(relative: &str) -> Vec<String> {
    relative.split(['/', '\\']).filter(|level| !level.is_empty() && *level != ".").map(str::to_owned).collect()
}

fn is_script(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [".ini", ".vkini", ".efvk", ".efpart"].iter().any(|kind| name.ends_with(kind))
}

/// Up to this many levels lead from the library to an item.
const ITEM_LEVELS: usize = 3;

fn scan_script(file: &Path, relative: &str, levels: usize, found: &mut Found) -> Result<()> {
    static DECLARED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?imR-u)^[ \t]*namespace[ \t]*=[ \t]*(mods\\[^;\r\n]*)").unwrap());
    static NAMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i-u)[$a-z]\\mods\\").unwrap());
    static CLIMBS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?-u)=[ \t]*((?:\.\.[\\/])+)").unwrap());
    let content = fs::read(file).with_context(|| file.display().to_string())?;
    for name in DECLARED.captures_iter(&content) {
        found.owned.push(String::from_utf8_lossy(name[1].trim_ascii()).to_lowercase());
    }
    // A path that stays below the item keeps its meaning when the item moves.
    let leaves = || CLIMBS.captures_iter(&content).any(|climb| climb[1].len() / 3 >= levels);
    if NAMED.is_match(&content) || leaves() {
        found.scripts.push(relative.to_owned());
    }
    Ok(())
}

fn walk(directory: &Path, relative: &str, levels: usize, found: &mut Found) -> Result<()> {
    for Entry { kind, name, path } in read_folder(directory).with_context(|| directory.display().to_string())? {
        let relative = if relative.is_empty() { name.clone() } else { format!("{relative}\\{name}") };
        match kind {
            EntryKind::Folder => walk(&path, &relative, levels + 1, found)?,
            EntryKind::File if is_script(&name) => scan_script(&path, &relative, levels, found)?,
            _ => {}
        }
    }
    Ok(())
}

/// Reads every script below a folder of a library, which can take a while.
pub(super) fn scan(mods_path: &Path, folder: &Path) -> Result<Found> {
    let levels = super::shelves::levels_below(mods_path, folder).context("a folder outside the library")?;
    let relative = levels.join("\\");
    let entries = read_folder(folder).with_context(|| folder.display().to_string())?;
    let jobs = entries.into_iter().map(|entry| {
        let (relative, levels) = (&relative, levels.len());
        move || -> Result<Found> {
            let mut found = Found::default();
            let own = if relative.is_empty() { entry.name.clone() } else { format!("{relative}\\{}", entry.name) };
            match entry.kind {
                EntryKind::Folder => walk(&entry.path, &own, levels + 1, &mut found)?,
                EntryKind::File if is_script(&entry.name) => scan_script(&entry.path, &own, levels, &mut found)?,
                _ => {}
            }
            Ok(found)
        }
    });
    let mut all = Found::default();
    for found in task::parallel(jobs.collect(), 8) {
        let found = found?;
        for name in found.owned {
            if !all.owned.contains(&name) {
                all.owned.push(name);
            }
        }
        all.scripts.extend(found.scripts);
    }
    Ok(all)
}

/// Whether a name is, or lies below, a declared one. Both in lower case.
pub(super) fn is_owned(name: &str, owned: &[String]) -> bool {
    owned
        .iter()
        .any(|own| name.strip_prefix(own.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\')))
}

/// Finds the new place of a path in a library after folders of it moved.
pub(super) struct Relocator(HashMap<String, Vec<String>>);

/// The first levels of a path that moved.
pub(super) struct Moved {
    /// How many levels these replace.
    pub depth: usize,
    pub levels: Vec<Vec<u8>>,
}

fn joined(levels: &[impl AsRef<[u8]>]) -> String {
    let levels: Vec<_> = levels.iter().map(|level| String::from_utf8_lossy(level.as_ref())).collect();
    levels.join("\\").to_lowercase()
}

impl Relocator {
    /// `moves` are the folders before and after, relative to the library.
    pub fn new<'a>(moves: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        Self(moves.into_iter().map(|(from, to)| (joined(&levels_of(from)), levels_of(to))).collect())
    }

    /// Nothing when none of the folders of the path has moved.
    pub fn find(&self, levels: &[impl AsRef<[u8]>]) -> Option<Moved> {
        (1..=levels.len().min(ITEM_LEVELS)).rev().find_map(|depth| {
            let to = self.0.get(&joined(&levels[..depth]))?;
            let (last, above) = to.split_last()?;
            // Only the folder's place is new; its name keeps the case it was written in.
            let name = levels[depth - 1].as_ref();
            let is_same = String::from_utf8_lossy(name).to_lowercase() == last.to_lowercase();
            let last = if is_same { name.to_vec() } else { last.clone().into_bytes() };
            let above = above.iter().map(|level| level.clone().into_bytes());
            Some(Moved { depth, levels: above.chain([last]).collect() })
        })
    }

    /// The whole path at its new place.
    pub fn relocate(&self, levels: &[String]) -> Option<Vec<String>> {
        let moved = self.find(levels)?;
        let new = moved.levels.into_iter().map(|level| String::from_utf8_lossy(&level).into_owned());
        Some(new.chain(levels[moved.depth..].iter().cloned()).collect())
    }
}

/// Where a script lay and where it lies now, both as the levels of its folder in the library.
pub(super) struct Places<'a> {
    pub relocator: &'a Relocator,
    pub owned: &'a [String],
    pub before: &'a [String],
    pub after: &'a [String],
}

fn rename_named(line: &[u8], places: &Places) -> Vec<u8> {
    static NAMED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i-u)(?:^|[^\\\w.:])(?:\$|[a-z]+)\\mods\\").unwrap());
    let mut line = line.to_vec();
    // From the last on, so that the places of the others stay right.
    let starts: Vec<usize> = NAMED.find_iter(&line).map(|name| name.end()).collect();
    for start in starts.into_iter().rev() {
        let levels: Vec<&[u8]> = line[start..].split(|byte| *byte == b'\\').collect();
        if levels.len() < 2 || is_owned(&format!("mods\\{}", joined(&levels)), places.owned) {
            continue;
        }
        let Some(moved) = places.relocator.find(&levels) else { continue };
        let replaced = levels[..moved.depth].iter().map(|level| level.len() + 1).sum::<usize>() - 1;
        let new = moved.levels.join(b"\\".as_slice());
        line.splice(start..start + replaced, new);
    }
    line
}

/// `filename = ..\..\Item\shared.dds` read from the script's new folder.
fn rename_relative(line: &[u8], places: &Places) -> Option<Vec<u8>> {
    static RELATIVE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?-u)^([ \t]*[^=;\r\n]+=[ \t]*)((?:\.\.[\\/])+)([^\r\n]*)").unwrap());
    let parts = RELATIVE.captures(line)?;
    let (head, up, rest) = (&parts[1], &parts[2], &parts[3]);
    let (separator, count) = (up[2], up.len() / 3);
    let written = |climbs: usize, rest: &[u8]| {
        let climb = [b'.', b'.', separator].repeat(climbs);
        [head, &climb, rest].concat()
    };
    let Places { relocator, before, after, .. } = places;
    let Some(left) = before.len().checked_sub(count) else {
        // It leads out of the library, which did not move.
        return Some(written(after.len() + count - before.len(), rest));
    };
    let own = relocator.find(before);
    // What lies in the folder that moved as a whole is where it was, seen from the script.
    if own.as_ref().is_some_and(|own| left >= own.depth) {
        return Some(line.to_vec());
    }
    let mut target: Vec<&[u8]> = before[..left].iter().map(|level| level.as_bytes()).collect();
    target.extend(rest.split(|byte| matches!(byte, b'\\' | b'/')));
    let moved = relocator.find(&target);
    if own.is_none() && moved.is_none() {
        return Some(line.to_vec());
    }
    let target = match &moved {
        Some(moved) => moved.levels.iter().map(Vec::as_slice).chain(target[moved.depth..].iter().copied()).collect(),
        None => target,
    };
    Some(written(after.len(), &target.join([separator].as_slice())))
}

/// The content of a script after folders moved.
pub(super) fn rewrite(content: &[u8], places: &Places) -> Vec<u8> {
    let mut output = Vec::with_capacity(content.len() + 64);
    let is_break = |byte: &u8| matches!(byte, b'\r' | b'\n');
    let mut rest = content;
    while !rest.is_empty() {
        let length = rest.iter().position(is_break).unwrap_or(rest.len());
        let (line, after) = rest.split_at(length);
        let is_comment = line.trim_ascii_start().starts_with(b";");
        if is_comment || line.is_empty() {
            output.extend_from_slice(line);
        } else {
            output.extend(rename_relative(line, places).unwrap_or_else(|| rename_named(line, places)));
        }
        let breaks = after.iter().take_while(|byte| is_break(byte)).count();
        output.extend_from_slice(&after[..breaks]);
        rest = &after[breaks..];
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_that_are_no_renamed_path_stay_as_they_are() {
        let relocator = Relocator::new([("a", "角色/a")]);
        let (before, after) = (levels_of("a/m"), levels_of("角色/a/m"));
        let places = Places { relocator: &relocator, owned: &[], before: &before, after: &after };
        let mut content = vec![0xef, 0xbb, 0xbf, 0x24, 0x5c, 0xff, 0xfe, 0x0a, 0x0d, 0x0a, 0x20];
        content.extend(b"$\\mods\\ab\\m\\x.ini\\v = 1\n");
        assert_eq!(rewrite(&content, &places), content);
        // Only the folders change; whatever follows them on the line is kept byte by byte.
        let line = |start: &str| [start.as_bytes(), b"\\m\\x.ini\\v = \xff\xa0"].concat();
        assert_eq!(rewrite(&line("$\\mods\\A"), &places), line("$\\mods\\角色\\A"));
    }

    #[test]
    fn every_name_on_a_line_is_found_and_no_path_on_a_drive() {
        let relocator = Relocator::new([("a", "角色/a"), ("b", "公用/b")]);
        let owned = ["mods\\a\\named.ini".to_owned()];
        let (before, after) = (levels_of("a/m"), levels_of("角色/a/m"));
        let places = Places { relocator: &relocator, owned: &owned, before: &before, after: &after };
        let read = |line: &str| String::from_utf8(rewrite(line.as_bytes(), &places)).unwrap();
        let line = r"if $\mods\a\x.ini\on == $\Mods\B\y.ini\on && $\mods\a\named.ini\z";
        assert_eq!(read(line), r"if $\mods\角色\a\x.ini\on == $\Mods\公用\B\y.ini\on && $\mods\a\named.ini\z");
        for same in [r"filename = E:\Mods\a\x.dds", r"; $\mods\a\x", r"run = CustomShader\x\mods\a\y", r"x = ..\m.dds"]
        {
            assert_eq!(read(same), same);
        }
        assert_eq!(read(r"x = ..\../b/s.dds"), r"x = ..\..\..\公用\b\s.dds");
        assert_eq!(read(r"x = ../../../ShaderFixes/x.hlsl"), r"x = ../../../../ShaderFixes/x.hlsl");
    }
}
