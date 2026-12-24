//! What browsing found in each Mod folder, so that only changed folders are read again.
//!
//! For browsing only. Launch, conflict checks and writes always read the files themselves.

use std::{
    collections::{HashMap, HashSet},
    fs,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use rusqlite::{Connection, OptionalExtension as _, Row, params};
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

use super::{
    appearance::{ScanOptions, ScanStats},
    deployment::threads,
    files::{self, Listing},
    filing,
    stat::{self, Kind},
};
use crate::{
    mods::{arknights_import_labels as labels, store},
    prelude::*,
};

/// One file for each kind of request, so that opening a character never waits for the whole
/// library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lane {
    Library,
    Detail,
}

/// One folder to describe. `variant` stands for whatever else the answer depends on.
#[derive(Clone, Debug)]
pub struct Request {
    pub directory: PathBuf,
    pub variant: String,
}

pub struct Batch<T> {
    /// In the order of the requests.
    pub results: Vec<Result<T>>,
    pub stats: ScanStats,
}

/// What the database says about a Mod that an answer can depend on.
const FIELDS: [&str; 5] = [files::BINDING_FIELD, filing::ORIGIN, "tagsSource", labels::FIELD, "metadata"];

struct Saved {
    signature: String,
    stamp: String,
    watched: String,
    result: String,
    digest: String,
}

impl Saved {
    const COLUMNS: &str = "directory, signature, stamp, watched, result, digest";

    fn read(row: &Row<'_>) -> rusqlite::Result<(String, Self)> {
        let saved = Self {
            signature: row.get(1)?,
            stamp: row.get(2)?,
            watched: row.get(3)?,
            result: row.get(4)?,
            digest: row.get(5)?,
        };
        Ok((row.get(0)?, saved))
    }
}

/// Nothing when the file cannot be used: a cache must never prevent browsing.
fn open(lane: Lane) -> Option<Connection> {
    let folder = store::directory().join("cache").join("arknights");
    // Shared with the Electron manager, which writes the answers, signatures and stamps alike.
    let file = folder.join(if lane == Lane::Library { "library-v5.sqlite" } else { "detail-v5.sqlite" });
    files::assert_no_links(&file).ok()?;
    fs::create_dir_all(&folder).ok()?;
    let connection = Connection::open(file).ok()?;
    connection.busy_timeout(Duration::from_millis(250)).ok()?;
    let table = "CREATE TABLE IF NOT EXISTS entries \
        (directory TEXT PRIMARY KEY, signature TEXT, stamp TEXT, watched TEXT, result TEXT, digest TEXT)";
    connection.execute_batch(table).ok()?;
    Some(connection)
}

fn connection(lane: Lane) -> MutexGuard<'static, Option<Connection>> {
    static LANES: [Mutex<Option<Connection>>; 2] = [Mutex::new(None), Mutex::new(None)];
    let mut connection = LANES[lane as usize].lock().unwrap_or_else(PoisonError::into_inner);
    if connection.is_none() {
        *connection = open(lane);
    }
    connection
}

/// The saved rows of some folders, or all of them for a request that covers the library.
fn load(lane: Lane, requests: &[Request], all: bool) -> HashMap<String, Saved> {
    let mut connection = connection(lane);
    let Some(open) = connection.as_ref() else { return HashMap::new() };
    let query = || -> rusqlite::Result<HashMap<String, Saved>> {
        if all {
            let mut rows = open.prepare(&format!("SELECT {} FROM entries", Saved::COLUMNS))?;
            return rows.query_map([], Saved::read)?.collect();
        }
        let mut rows = open.prepare(&format!("SELECT {} FROM entries WHERE directory=?", Saved::COLUMNS))?;
        let read = |request: &Request| rows.query_row([request.directory.to_string_lossy()], Saved::read).optional();
        requests.iter().map(read).filter_map(Result::transpose).collect()
    };
    query().unwrap_or_else(|error| {
        log::warn!("Arknights cache: {error}");
        *connection = None;
        HashMap::new()
    })
}

/// What the answer for a folder depends on beside its files.
fn signature(request: &Request) -> Result<String> {
    let owner = store::owner(&request.directory);
    let mut digest = Sha256::new();
    digest.update(&request.variant);
    for field in FIELDS {
        digest.update("\0");
        digest.update(store::text(&owner, field)?.unwrap_or_default());
    }
    Ok(files::hexadecimal(&digest.finalize()))
}

/// The state of the watched folders and files. A folder changes when an entry appears, disappears
/// or is renamed; documents and tags also need to be seen when they are edited in place.
fn stamp(root: &Path, watched: &[String]) -> Option<String> {
    let mut digest = Sha256::new();
    for relative in watched {
        let path = if relative.is_empty() { root.to_path_buf() } else { root.join(relative) };
        if !path.starts_with(root) {
            return None;
        }
        let stat = stat::read(&path).ok()??;
        if stat.kind == Kind::Link {
            return None;
        }
        digest.update(format!("{}:{}:{}:{}\n", stat.identity(), stat.size, stat.modified_ns, stat.changed_ns));
    }
    Some(files::hexadecimal(&digest.finalize()))
}

fn watched(root: &Path, listing: &Listing) -> Vec<String> {
    let mut found = Vec::new();
    for (folder, children) in &listing.folders {
        let relative = if folder == root { String::new() } else { files::relative(folder, root) };
        let below = |name: &str| if relative.is_empty() { name.to_owned() } else { format!("{relative}\\{name}") };
        let documents = children.iter().filter(|child| {
            child.name == files::RESOURCE_MANIFEST || (folder == root && child.name.eq_ignore_ascii_case("tags.json"))
        });
        let documents: Vec<_> = documents.map(|child| below(&child.name)).collect();
        found.push(relative);
        found.extend(documents);
    }
    found
}

fn digest(watched: &str, result: &str) -> String {
    store::digest(format!("{watched}{result}").as_bytes())
}

enum Answer<T> {
    Saved(T),
    /// With the row to save, when the folder did not change while it was read.
    Scanned(T, Option<Saved>),
    Failed(Error),
}

/// Answers from the cache where the folder is as it was, and with `scan` where it is not.
/// `scan` gets the position of the request, runs on several threads and returns the listing it
/// went through. `is_usable` can turn a saved answer down.
pub fn batch<T: Serialize + DeserializeOwned + Send>(
    lane: Lane,
    options: ScanOptions<'_>,
    requests: &[Request],
    scan: impl Fn(usize) -> Result<(T, Listing)> + Sync,
    is_usable: impl Fn(&T) -> bool + Sync,
) -> Batch<T> {
    let saved = load(lane, requests, options.library.is_some());
    let answer = |at: usize| {
        let request = &requests[at];
        let directory = request.directory.as_path();
        let signature = signature(request).ok();
        let take = || {
            let row = saved.get(&*directory.to_string_lossy())?;
            if signature.as_ref() != Some(&row.signature) || digest(&row.watched, &row.result) != row.digest {
                return None;
            }
            let watched: Vec<String> = serde_json::from_str(&row.watched).ok()?;
            if !options.fast && stamp(directory, &watched).as_ref() != Some(&row.stamp) {
                return None;
            }
            serde_json::from_str(&row.result).ok().filter(&is_usable)
        };
        if let Some(value) = take() {
            return Answer::Saved(value);
        }
        let (value, listing) = match scan(at) {
            Ok(found) => found,
            Err(error) => return Answer::Failed(error),
        };
        let row = || {
            let names = watched(directory, &listing);
            let stamp = stamp(directory, &names).filter(|_| !names.is_empty())?;
            let (watched, result) = (serde_json::to_string(&names).ok()?, serde_json::to_string(&value).ok()?);
            Some(Saved { signature: signature?, stamp, digest: digest(&watched, &result), watched, result })
        };
        let row = row();
        Answer::Scanned(value, row)
    };
    // Few large pieces: most answers only compare a few numbers.
    let size = requests.len().div_ceil(threads() * 4).max(1);
    let pieces = (0..requests.len()).step_by(size).map(|start| {
        let (answer, end) = (&answer, (start + size).min(requests.len()));
        move || (start..end).map(answer).collect::<Vec<_>>()
    });
    let answers = task::parallel(pieces.collect(), threads()).into_iter().flatten();
    let mut stats = ScanStats::default();
    let (mut updates, mut removed) = (Vec::new(), Vec::new());
    let results = requests.iter().zip(answers).map(|(request, answer)| {
        let directory = request.directory.to_string_lossy().into_owned();
        match answer {
            Answer::Saved(value) => {
                stats.reused += 1;
                stats.provisional |= options.fast;
                Ok(value)
            }
            Answer::Scanned(value, row) => {
                stats.scanned += 1;
                updates.extend(row.map(|row| (directory, row)));
                Ok(value)
            }
            Answer::Failed(error) => {
                stats.scanned += 1;
                removed.push(directory);
                Err(error)
            }
        }
    });
    let results = results.collect();
    if let Some(library) = options.library {
        let live: HashSet<_> = requests.iter().map(|request| request.directory.to_string_lossy()).collect();
        let gone = |folder: &&String| !live.contains(folder.as_str()) && files::inside(Path::new(folder), library);
        removed.extend(saved.keys().filter(gone).cloned());
    }
    if !updates.is_empty() || !removed.is_empty() {
        save(lane, &updates, &removed);
    }
    Batch { results, stats }
}

fn save(lane: Lane, updates: &[(String, Saved)], removed: &[String]) {
    let mut connection = connection(lane);
    let Some(open) = connection.as_mut() else { return };
    let mut write = || -> rusqlite::Result<()> {
        let transaction = open.transaction()?;
        {
            let mut put = transaction.prepare("INSERT OR REPLACE INTO entries VALUES(?,?,?,?,?,?)")?;
            for (directory, row) in updates {
                put.execute(params![directory, row.signature, row.stamp, row.watched, row.result, row.digest])?;
            }
            let mut remove = transaction.prepare("DELETE FROM entries WHERE directory=?")?;
            for directory in removed {
                remove.execute([directory])?;
            }
        }
        transaction.commit()
    };
    if let Err(error) = write() {
        log::warn!("Arknights cache: {error}");
        *connection = None;
    }
}

/// The `routes` of every saved answer that has them, by folder: the bundles an enabled Mod
/// replaces.
pub fn routes() -> Vec<(PathBuf, Vec<String>)> {
    let connection = connection(Lane::Library);
    let Some(open) = connection.as_ref() else { return Vec::new() };
    let read = || -> rusqlite::Result<Vec<(String, String)>> {
        let query = "SELECT directory, json_extract(result, '$.routes') FROM entries \
            WHERE json_type(result, '$.routes')='array'";
        open.prepare(query)?.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
    };
    let rows = read().unwrap_or_default().into_iter();
    rows.filter_map(|(folder, routes)| Some((folder.into(), serde_json::from_str(&routes).ok()?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::arknights::files::{WalkOptions, walk};

    #[test]
    fn a_folder_is_read_again_only_when_it_or_its_metadata_changed() {
        let temporary = tempfile::tempdir().unwrap();
        let library = paths::resolve(temporary.path());
        let folders = ["one", "two"].map(|name| library.join(name));
        for folder in &folders {
            fs::create_dir(folder).unwrap();
            fs::write(folder.join("char_1_a.png"), "image").unwrap();
        }
        let requests = |variant: &str| {
            folders.each_ref().map(|directory| Request { directory: directory.clone(), variant: variant.into() })
        };
        let read = |options: ScanOptions<'_>, requests: &[Request]| {
            let scan = |at: usize| {
                let walked = walk(&requests[at].directory, WalkOptions::names(), None)?;
                Ok((json!({ "files": walked.files.len(), "routes": ["a.ab"] }), walked.listing))
            };
            let batch = batch(Lane::Library, options, requests, scan, |_: &Value| true);
            let counts: Vec<_> = batch.results.iter().map(|it| it.as_ref().ok().and_then(|it| it["files"].as_u64())).collect();
            (counts, batch.stats)
        };
        let all = ScanOptions { library: Some(&library), fast: false };
        let stats = |reused, scanned, provisional| ScanStats { reused, scanned, provisional };
        assert_eq!(read(all, &requests("a")), (vec![Some(1), Some(1)], stats(0, 2, false)));
        assert_eq!(read(all, &requests("a")).1, stats(2, 0, false));
        // Pixels do not matter, names do.
        fs::write(folders[0].join("char_1_a.png"), "another image").unwrap();
        assert_eq!(read(all, &requests("a")).1, stats(2, 0, false));
        fs::write(folders[0].join("char_1_b.png"), "image").unwrap();
        assert_eq!(read(ScanOptions { fast: true, ..all }, &requests("a")).1, stats(2, 0, true));
        assert_eq!(read(all, &requests("a")), (vec![Some(2), Some(1)], stats(1, 1, false)));
        store::set(&store::owner(&folders[1]), "metadata", "{}").unwrap();
        assert_eq!(read(all, &requests("a")).1, stats(1, 1, false));
        assert_eq!(read(all, &requests("b")).1, stats(0, 2, false));
        let known = || routes().into_iter().filter(|(folder, _)| folder.starts_with(&library)).count();
        assert_eq!(known(), 2);
        fs::remove_dir_all(&folders[1]).unwrap();
        assert_eq!(read(all, &requests("b")[..1]).1, stats(1, 0, false));
        assert_eq!(known(), 1);
    }
}
