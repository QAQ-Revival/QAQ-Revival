//! The name a Mod gets from its archive.

use crate::{market, prelude::*};

/// The file name without its extension. The key the download cache puts in front is dropped, but
/// only for files in our caches: elsewhere the same shape is part of the author's name.
pub fn mod_archive_name(file: &Path) -> String {
    let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let Some(folder) = file.parent().filter(|_| cache_key_length(&name).is_some()) else { return name };
    let cached = paths::same(folder, market::settings::cache_dir())
        || market::settings::default_cache_dirs().iter().any(|cache| paths::same(folder, cache));
    match cache_key_length(&name) {
        Some(length) if cached => name[length..].to_owned(),
        _ => name,
    }
}

/// The length of `0123456789abcdef-` at the start of a name that goes on after it.
fn cache_key_length(name: &str) -> Option<usize> {
    let bytes = name.as_bytes();
    let key = bytes.len() > 17 && bytes[16] == b'-' && bytes[..16].iter().all(u8::is_ascii_hexdigit);
    key.then_some(17)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_downloads_lose_the_key_in_front() {
        let name = |folder: &Path, file: &str| mod_archive_name(&folder.join(file));
        let [cache, elsewhere] = [market::settings::cache_dir(), std::env::temp_dir()];
        let key = "12a84b2a1e56a294-";
        assert_eq!(name(&cache, &format!("{key}中文 Mod v1.2.7z")), "中文 Mod v1.2");
        assert_eq!(name(&cache, &format!("{key}{key}Mod.7z")), format!("{key}Mod"));
        assert_eq!(name(&cache, &format!("{key}.7z")), key);
        assert_eq!(name(&elsewhere, &format!("{key}Mod.7z")), format!("{key}Mod"));
        assert_eq!(name(&cache, "普通 Mod.7z"), "普通 Mod");
    }
}
