//! The four-part versions of EFMR and EFF, which decide what a runtime can do.

pub type Version = [u32; 4];

/// The four numbers of a version, or nothing for any other form.
pub fn parse(version: &str) -> Option<Version> {
    let mut parts = version.split('.');
    let mut numbers = [0; 4];
    for number in &mut numbers {
        *number = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

/// Whether a runtime is of version `first` or later. An unknown version is not.
pub fn at_least(version: Option<&str>, first: Version) -> bool {
    version.and_then(parse).is_some_and(|version| version >= first)
}

/// Whether a runtime is older than `first`. An unknown version is not.
pub fn older_than(version: Option<&str>, first: Version) -> bool {
    version.and_then(parse).is_some_and(|version| version < first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_version_is_neither_older_nor_newer() {
        let first = [1, 1, 0, 248];
        let older = ["1.0.9.999", "1.1.0.247", "1.1.0.248", "1.2.0.1", "x", "1.1.0"].map(|text| older_than(Some(text), first));
        assert_eq!(older, [true, true, false, false, false, false]);
        assert!(at_least(Some("1.1.0.248"), first) && !at_least(None, first) && !at_least(Some("1.1.0.x"), first));
    }
}
