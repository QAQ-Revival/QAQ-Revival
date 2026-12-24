//! What Windows records about a file, in the units Node reports it in. The Electron manager
//! writes these values to the database and to the deployment marker.

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File,
    /// A symbolic link or a junction, which is never followed.
    Link,
    Other,
}

/// `fs.lstatSync(path, { bigint: true })`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stat {
    pub kind: Kind,
    pub size: u64,
    pub device: u64,
    pub file: u64,
    pub modified_ns: i64,
    /// The change time, which Rust's metadata does not have.
    pub changed_ns: i64,
}

impl Stat {
    pub fn modified_ms(&self) -> f64 {
        milliseconds(self.modified_ns)
    }

    pub fn changed_ms(&self) -> f64 {
        milliseconds(self.changed_ns)
    }

    /// The volume and file number, which a renamed or moved file keeps.
    pub fn identity(&self) -> String {
        format!("{}:{}", self.device, self.file)
    }
}

/// Node's `mtimeMs`: seconds and nanoseconds are added as floating point numbers.
fn milliseconds(nanoseconds: i64) -> f64 {
    const SECOND: i64 = 1_000_000_000;
    nanoseconds.div_euclid(SECOND) as f64 * 1000. + nanoseconds.rem_euclid(SECOND) as f64 / 1_000_000.
}

/// Nothing when the file does not exist.
pub fn read(_path: &Path) -> std::io::Result<Option<Stat>> {
    todo!()
}
