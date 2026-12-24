//! Ordering of names as `Intl.Collator` orders them.
//!
//! The order of Arknights Mods is part of the loader's fingerprint, so it has to be the one the
//! Electron manager computes on every system. The tables are therefore compiled in; those of
//! Windows are older and differ between its versions.

use std::{cmp::Ordering, sync::OnceLock};

use icu_collator::{
    Collator, CollatorBorrowed, CollatorPreferences, options::CollatorOptions, preferences::CollationNumericOrdering,
};
use icu_locale_core::Locale;

type Shared = OnceLock<CollatorBorrowed<'static>>;

fn collator(locale: Locale, numeric: bool) -> CollatorBorrowed<'static> {
    let mut preferences: CollatorPreferences = locale.into();
    if numeric {
        preferences.numeric_ordering = Some(CollationNumericOrdering::True);
    }
    Collator::try_new(preferences, CollatorOptions::default()).unwrap_or_else(|error| {
        log::error!("collation: {error}");
        Collator::try_new(Default::default(), CollatorOptions::default()).expect("the root order is compiled in")
    })
}

/// `new Intl.Collator("zh-CN").compare`, and `localeCompare` on a Chinese system: Chinese by its
/// pinyin before Latin letters, case deciding only between equal names.
pub fn compare(left: &str, right: &str) -> Ordering {
    static CHINESE: Shared = OnceLock::new();
    CHINESE.get_or_init(|| collator(icu_locale_core::locale!("zh-CN"), false)).compare(left, right)
}

/// `new Intl.Collator("zh-CN", { numeric: true }).compare`: like [`compare`], with `图2` before `图10`.
pub fn compare_natural(left: &str, right: &str) -> Ordering {
    static NATURAL: Shared = OnceLock::new();
    NATURAL.get_or_init(|| collator(icu_locale_core::locale!("zh-CN"), true)).compare(left, right)
}

/// `new Intl.Collator("en", { numeric: true }).compare`: `a2` before `a10`, Chinese after Latin letters.
pub fn compare_numeric(left: &str, right: &str) -> Ordering {
    static ENGLISH: Shared = OnceLock::new();
    ENGLISH.get_or_init(|| collator(icu_locale_core::locale!("en"), true)).compare(left, right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_sort_as_in_the_browser() {
        let mut names = ["b", "中", "a", "国度", "瑰盐", "阿", "A", "1", "10", "2", "洛茜", "图2", "图10", "Ab", "ab"];
        names.sort_by(|left, right| compare(left, right));
        assert_eq!(names, ["1", "10", "2", "阿", "瑰盐", "国度", "洛茜", "图10", "图2", "中", "a", "A", "ab", "Ab", "b"]);
        assert_eq!(compare_natural("图2.jpg", "图10.jpg"), Ordering::Less);
        assert_eq!(compare_natural("中", "a"), Ordering::Less);
        let mut names = ["中", "a10", "b", "a2", "A2", "10", "9"];
        names.sort_by(|left, right| compare_numeric(left, right));
        assert_eq!(names, ["9", "10", "a2", "A2", "a10", "b", "中"]);
    }

    /// `QAQR_COLLATE_CORPUS` names a folder with `names.json`, and `sorted.json` and
    /// `numeric.json` as Electron sorted them.
    #[test]
    #[ignore = "needs a corpus"]
    fn a_corpus_sorts_as_electron_sorted_it() {
        let folder = std::path::PathBuf::from(std::env::var_os("QAQR_COLLATE_CORPUS").unwrap());
        let read = |name| -> Vec<String> { serde_json::from_slice(&std::fs::read(folder.join(name)).unwrap()).unwrap() };
        for (file, order) in [("sorted.json", compare as fn(&str, &str) -> Ordering), ("numeric.json", compare_numeric)] {
            let mut names = read("names.json");
            names.sort_by(|left, right| order(left, right));
            let wrong = names.iter().zip(read(file)).filter(|(ours, theirs)| *ours != theirs).count();
            assert_eq!(wrong, 0, "{file}");
        }
    }
}
