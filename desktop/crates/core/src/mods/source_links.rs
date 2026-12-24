//! The page a Mod was downloaded from.
//!
//! Download managers register a lookup from a finished download's file to the page it came from.
//! Installs then store that page as the Mod's `sourceUrl`; files with no known page store nothing.

use std::{
    collections::HashMap,
    fs::OpenOptions,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

use regex::Regex;
use url::Url;
use windows::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::{
        FILE_BASIC_INFO, FILE_ID_INFO, FILE_READ_ATTRIBUTES, FileBasicInfo, FileIdInfo, GetFileInformationByHandleEx,
    },
};

use crate::prelude::*;

type Resolver = Arc<dyn Fn(&Path) -> Option<String> + Send + Sync>;

struct Resolvers {
    next: u64,
    known: Vec<(u64, Resolver)>,
}

static RESOLVERS: Mutex<Resolvers> = Mutex::new(Resolvers { next: 0, known: Vec::new() });

/// Keeps a lookup registered until dropped. [`Registration::forget`] keeps it for good.
#[must_use = "the lookup is removed when the registration is dropped"]
pub struct Registration(u64);

impl Registration {
    pub fn forget(self) {
        std::mem::forget(self);
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        RESOLVERS.lock().unwrap_or_else(PoisonError::into_inner).known.retain(|(id, _)| *id != self.0);
        todo!()
    }
}

/// The site of a public page and the form its address has there. A file host, a search or an
/// account page is not where a Mod comes from.
fn page_rule(host: &str) -> Option<(&'static str, &'static str)> {
    Some(match host {
        "gamebanana.com" => ("gamebanana", r"^/mods/[1-9][0-9]*/?$"),
        "arca.live" => ("arca", r"^/b/[A-Za-z0-9_-]+/[0-9]+/?$"),
        "loverslab.com" => {
            ("loverslab", r"^/(?:topic|files/file)/[0-9]+(?:-[\p{L}\p{N}._-]+)?(?:/page/[0-9]+)?/?$")
        }
        "huiyue.org" => ("huiyue", r"^/$"),
        "kekehxl.org" | "kekehxl.top" => ("keke", r"^/product/[\p{L}\p{N}._-]+/?$"),
        "pawchive.pw" => ("pawchive", ARCHIVE_POST),
        "kemono.cr" => ("kemono", ARCHIVE_POST),
        "patreon.com" => ("patreon", r"^/posts/(?:[\p{L}\p{N}._-]+-)?[0-9]+/?$"),
        "pixiv.net" => ("pixiv", r"^/(?:[A-Za-z0-9_]{2}/)?artworks/[0-9]+/?$"),
        "x.com" | "twitter.com" => ("twitter", r"^/[A-Za-z0-9_]+/status/[0-9]+/?$"),
        "github.com" => {
            ("github", r"^/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+(?:/releases(?:/tag/[A-Za-z0-9_.-]+)?)?/?$")
        }
        _ => {
            let creator = host.strip_suffix(".fanbox.cc")?;
            let named = creator.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte));
            if creator.is_empty() || !named {
                return None;
            }
            ("fanbox", r"^/posts/[0-9]+/?$")
        }
    })
}

const ARCHIVE_POST: &str = r"^/[A-Za-z0-9_-]+/user/[A-Za-z0-9_.-]+/post/[A-Za-z0-9_.-]+/?$";

fn matches(pattern: &'static str, text: &str) -> bool {
    static PATTERNS: LazyLock<Mutex<HashMap<&'static str, Regex>>> = LazyLock::new(Default::default);
    let mut patterns = PATTERNS.lock().unwrap_or_else(PoisonError::into_inner);
    let entry = patterns.entry(pattern).or_insert_with(|| Regex::new(pattern).expect("a valid pattern"));
    entry.is_match(text)
}

/// The public page behind an address, or nothing: a file host, a search, an account page or any
/// other site is not a source. `source` limits it to one site, by the ids the market uses.
/// Queries and unknown fragments, which may carry keys, are removed.
pub fn public_page(value: &str, source: Option<&str>) -> Option<String> {
    if value.len() > 4096 || value.bytes().any(|byte| byte == b'\\' || byte < 0x20) {
        return None;
    }
    let mut url = Url::parse(value).ok()?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return None;
    }
    let host = url.host_str()?;
    let host = host.strip_prefix("www.").unwrap_or(host).to_owned();
    let (site, path) = page_rule(&host)?;
    if source.is_some_and(|source| source != site) {
        return None;
    }
    if !matches(path, &percent_encoding::percent_decode_str(url.path()).decode_utf8().ok()?) {
        return None;
    }
    url.set_query(None);
    let fragment = url.fragment().unwrap_or_default().to_owned();
    match host.as_str() {
        "huiyue.org" => {
            let id = fragment.to_ascii_lowercase();
            let id = id.strip_prefix("page=")?;
            if id.len() != 24 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return None;
            }
        }
        "loverslab.com" if matches(r"^comment-[0-9]+$", &fragment) => {}
        _ => url.set_fragment(None),
    }
    Some(url.into())
}

/// Identifies the file at a path, because a path may be used again after the cache was cleared:
/// `dev:ino:size:mtimeNs:ctimeNs` as Node writes it. Nothing when there is no file.
pub fn file_stamp(file: &Path) -> Option<String> {
    let info = std::fs::symlink_metadata(file).ok()?;
    if !info.is_file() {
        return None;
    }
    // Asks for nothing but the attributes, so that a file in use can be read too.
    let handle = OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES.0).open(file).ok()?;
    let raw = HANDLE(handle.as_raw_handle());
    let (mut basic, mut id) = (FILE_BASIC_INFO::default(), FILE_ID_INFO::default());
    // SAFETY: the handle is open and each buffer has the size passed with it.
    unsafe {
        let size = size_of::<FILE_BASIC_INFO>() as u32;
        GetFileInformationByHandleEx(raw, FileBasicInfo, (&raw mut basic).cast(), size).ok()?;
        let size = size_of::<FILE_ID_INFO>() as u32;
        GetFileInformationByHandleEx(raw, FileIdInfo, (&raw mut id).cast(), size).ok()?;
    }
    // Node keeps the low halves of both numbers.
    let volume = id.VolumeSerialNumber as u32;
    let mut number = [0; 8];
    number.copy_from_slice(&id.FileId.Identifier[..8]);
    // 100-nanosecond steps since 1601.
    let nanoseconds = |time: i64| i128::from(time - 116_444_736_000_000_000) * 100;
    Some(format!(
        "{volume}:{}:{}:{}:{}",
        u64::from_le_bytes(number),
        info.len(),
        nanoseconds(basic.LastWriteTime),
        nanoseconds(basic.ChangeTime)
    ))
}

/// `resolve` returns the page a downloaded file came from.
pub fn register_source_resolver(resolve: impl Fn(&Path) -> Option<String> + Send + Sync + 'static) -> Registration {
    let mut resolvers = RESOLVERS.lock().unwrap_or_else(PoisonError::into_inner);
    resolvers.next += 1;
    let id = resolvers.next;
    resolvers.known.push((id, Arc::new(resolve)));
    Registration(id)
}

/// The page of a downloaded file. Nothing when the lookups disagree.
pub fn source_url_for(file: &Path) -> Option<String> {
    if !file.is_absolute() {
        return None;
    }
    let file = paths::resolve(file);
    let resolvers = RESOLVERS.lock().unwrap_or_else(PoisonError::into_inner).known.clone();
    let mut pages = resolvers.iter().filter_map(|(_, resolve)| public_page(&resolve(&file)?, None));
    let page = pages.next()?;
    pages.all(|other| other == page).then_some(page)
}

/// Stores the page of `file` in the Mods installed from it that have none yet.
pub fn record_source_url(_file: &Path, _mod_dirs: &[PathBuf]) -> Option<String> {
    todo!()
}

/// The page to show for a Mod.
pub fn read_source_url(metadata: &super::metadata::Metadata) -> Option<String> {
    public_page(metadata.text("sourceUrl"), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_posts_count_as_the_page_of_a_mod() {
        for page in [
            "https://gamebanana.com/mods/123",
            "https://kemono.cr/patreon/user/13/post/19",
            "https://arca.live/b/thingzyoa/4321",
            "https://kekehxl.org/product/fixture/",
            "https://www.patreon.com/posts/art-123",
        ] {
            assert_eq!(public_page(&format!("{page}?sig=private&token=secret#other"), None).as_deref(), Some(page));
        }
        for page in [
            "https://www.loverslab.com/topic/123-demo/page/2/#comment-44",
            "https://huiyue.org/#page=0123456789abcdef01234567",
        ] {
            assert_eq!(public_page(page, None).as_deref(), Some(page));
        }
        for value in [
            "http://arca.live/b/x/1",
            "javascript:alert(1)",
            "file:///C:/x",
            "https://user:password@gamebanana.com/mods/42",
            "https://mega.nz/folder/AbcdEF12#private",
            "https://gamebanana.com/dl/1",
            "https://gamebanana.com/mods/games/42",
            "https://arca.live/b/forum?category=private",
            "https://gamebanana.com.evil/mods/42",
            "https://file.pawchive.pw/data/test.zip",
            "https://huiyue.org/#key=private",
        ] {
            assert_eq!(public_page(value, None), None, "{value}");
        }
        assert_eq!(public_page("https://gamebanana.com/mods/123", Some("arca")), None);
    }

    #[test]
    fn a_replaced_file_gets_another_stamp_and_disagreement_names_no_page() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.zip");
        std::fs::write(&file, "one").unwrap();
        let stamp = file_stamp(&file).unwrap();
        assert_eq!(file_stamp(&file).unwrap(), stamp);
        assert_eq!(stamp.split(':').nth(2), Some("3"));
        std::fs::write(&file, "other").unwrap();
        assert_ne!(file_stamp(&file).unwrap(), stamp);
        assert_eq!(file_stamp(folder.path()), None);

        let page = |id: u32| format!("https://gamebanana.com/mods/{id}");
        let known = paths::resolve(&file);
        let lookup = |id: u32| {
            let known = known.clone();
            move |file: &Path| (file == known).then(|| page(id))
        };
        let _first = register_source_resolver(lookup(1));
        assert_eq!(source_url_for(&file), Some(page(1)));
        let second = register_source_resolver(lookup(2));
        assert_eq!(source_url_for(&file), None);
        drop(second);
        assert_eq!(source_url_for(&file), Some(page(1)));
    }
}
