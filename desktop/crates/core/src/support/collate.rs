//! Ordering of names as people read them, `localeCompare(other, "zh-CN")`.

use std::{cmp::Ordering, sync::OnceLock};

use windows::Win32::Globalization::{
    UCOL_NUMERIC_COLLATION, UCOL_ON, UCollator, UErrorCode, U_ZERO_ERROR, ucol_open, ucol_setAttribute, ucol_strcoll,
};
use windows::core::s;

/// A collator of the ICU that is part of Windows. It is not changed after it was made, and
/// comparing with it is safe from several threads.
struct Collator(*mut UCollator);

unsafe impl Send for Collator {}
unsafe impl Sync for Collator {}

impl Collator {
    fn new(numeric: bool) -> Option<Self> {
        let mut status: UErrorCode = U_ZERO_ERROR;
        // SAFETY: the locale is a constant string and `status` outlives both calls.
        let collator = unsafe { ucol_open(s!("zh_CN"), &mut status) };
        if status.0 > 0 || collator.is_null() {
            log::warn!("no collation for Chinese: {}", status.0);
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

fn compare_with(collator: &Option<Collator>, left: &str, right: &str) -> Ordering {
    collator.as_ref().map_or(Ordering::Equal, |collator| collator.compare(left, right))
}

/// Chinese by pinyin before Latin letters, ignoring case unless the names are otherwise equal.
pub fn compare(left: &str, right: &str) -> Ordering {
    static COLLATOR: OnceLock<Option<Collator>> = OnceLock::new();
    compare_with(COLLATOR.get_or_init(|| Collator::new(false)), left, right)
}

/// Like [`compare`], with runs of digits compared as numbers: `图2` before `图10`.
pub fn compare_numeric(left: &str, right: &str) -> Ordering {
    static COLLATOR: OnceLock<Option<Collator>> = OnceLock::new();
    compare_with(COLLATOR.get_or_init(|| Collator::new(true)), left, right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_sort_as_in_the_browser() {
        let mut names = ["b", "中", "a", "阿", "A", "1", "10", "2", "洛茜", "安可", "图2", "图10", "Ab", "ab"];
        names.sort_by(|left, right| compare(left, right));
        assert_eq!(names, ["1", "10", "2", "阿", "安可", "洛茜", "图10", "图2", "中", "a", "A", "ab", "Ab", "b"]);
        names.sort_by(|left, right| compare_numeric(left, right));
        assert_eq!(names, ["1", "2", "10", "阿", "安可", "洛茜", "图2", "图10", "中", "a", "A", "ab", "Ab", "b"]);
    }
}
