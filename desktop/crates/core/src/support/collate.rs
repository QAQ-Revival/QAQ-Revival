//! Ordering of names as `Intl.Collator` orders them.

use std::{cmp::Ordering, sync::OnceLock};

use windows::Win32::Globalization::{
    U_ZERO_ERROR, UCOL_NUMERIC_COLLATION, UCOL_ON, UCollator, UErrorCode, ucol_open, ucol_setAttribute, ucol_strcoll,
};
use windows::core::{PCSTR, s};

/// A collator of the ICU that is part of Windows. It is not changed after it was made, and
/// comparing with it is safe from several threads.
struct Collator(*mut UCollator);

unsafe impl Send for Collator {}
unsafe impl Sync for Collator {}

impl Collator {
    fn new(locale: PCSTR, numeric: bool) -> Option<Self> {
        let mut status: UErrorCode = U_ZERO_ERROR;
        // SAFETY: the locale is a constant string and `status` outlives both calls.
        let collator = unsafe { ucol_open(locale, &mut status) };
        if status.0 > 0 || collator.is_null() {
            log::warn!("no collation: {}", status.0);
            return None;
        }
        if numeric {
            unsafe { ucol_setAttribute(collator, UCOL_NUMERIC_COLLATION, UCOL_ON, &mut status) };
        }
        Some(Self(collator))
    }

    fn compare(&self, left: &str, right: &str) -> Ordering {
        let (left, right): (Vec<u16>, Vec<u16>) = (left.encode_utf16().collect(), right.encode_utf16().collect());
        // SAFETY: both pointers are valid for the lengths given.
        unsafe { ucol_strcoll(self.0, left.as_ptr(), left.len() as i32, right.as_ptr(), right.len() as i32) }.0.cmp(&0)
    }
}

type Shared = OnceLock<Option<Collator>>;

fn compare_with(shared: &Shared, locale: PCSTR, numeric: bool, left: &str, right: &str) -> Ordering {
    match shared.get_or_init(|| Collator::new(locale, numeric)) {
        Some(collator) => collator.compare(left, right),
        None => left.cmp(right),
    }
}

/// `new Intl.Collator("zh-CN").compare`, and `localeCompare` on a Chinese system: Chinese by its
/// pinyin before Latin letters, case deciding only between equal names.
pub fn compare(left: &str, right: &str) -> Ordering {
    static CHINESE: Shared = OnceLock::new();
    compare_with(&CHINESE, s!("zh_CN"), false, left, right)
}

/// `new Intl.Collator("zh-CN", { numeric: true }).compare`: like [`compare`], with `图2` before `图10`.
pub fn compare_natural(left: &str, right: &str) -> Ordering {
    static NATURAL: Shared = OnceLock::new();
    compare_with(&NATURAL, s!("zh_CN"), true, left, right)
}

/// `new Intl.Collator("en", { numeric: true }).compare`: `a2` before `a10`, Chinese after Latin letters.
pub fn compare_numeric(left: &str, right: &str) -> Ordering {
    static ENGLISH: Shared = OnceLock::new();
    compare_with(&ENGLISH, s!("en"), true, left, right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_sort_as_in_the_browser() {
        let mut names = ["b", "中", "a", "阿", "A", "1", "10", "2", "洛茜", "安可", "图2", "图10", "Ab", "ab"];
        names.sort_by(|left, right| compare(left, right));
        assert_eq!(names, ["1", "10", "2", "阿", "安可", "洛茜", "图10", "图2", "中", "a", "A", "ab", "Ab", "b"]);
        names.sort_by(|left, right| compare_natural(left, right));
        assert_eq!(names, ["1", "2", "10", "阿", "安可", "洛茜", "图2", "图10", "中", "a", "A", "ab", "Ab", "b"]);
        let mut names = ["中", "a10", "b", "a2", "A2", "10", "9"];
        names.sort_by(|left, right| compare_numeric(left, right));
        assert_eq!(names, ["9", "10", "a2", "A2", "a10", "b", "中"]);
    }
}
