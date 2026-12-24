//! What can be cleared from the disk, grouped by what it was for.
//!
//! Each finder returns only entries that are downloaded or generated again on demand and that
//! nothing refers to now; anything it cannot account for it leaves alone. Mod folders, settings,
//! the database, save states and the components in use are never looked at.

use crate::prelude::*;

/// `settings.maintenance.cacheNames.<name>` and `cacheDetails.<name>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CacheKind {
    Downloads,
    Components,
    Temp,
    Covers,
    /// Web pages and preview pictures.
    Browser,
}

/// Why a bucket cannot be cleaned now, `settings.maintenance.cacheBlocked.<name>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CacheBlocked {
    Downloading,
    Unreadable,
    GameRunning,
    GameUnknown,
    ComponentBusy,
}

impl CacheKind {
    pub const ALL: [Self; 5] = [Self::Downloads, Self::Components, Self::Temp, Self::Covers, Self::Browser];
    pub fn name(self) -> String {
        todo!()
    }
    pub fn details(self) -> String {
        todo!()
    }
}

impl CacheBlocked {
    pub fn label(self) -> String {
        todo!()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheBucket {
    pub kind: CacheKind,
    /// What cleaning would free.
    pub bytes: u64,
    pub count: usize,
    pub blocked: Option<CacheBlocked>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheCleaned {
    pub freed: u64,
    /// Entries in use, which were left alone.
    pub failed: usize,
    pub buckets: Vec<CacheBucket>,
}

pub fn list() -> Vec<CacheBucket> {
    todo!()
}

/// Looks at the disk again and removes what the bucket holds at that moment.
pub fn clean(_kind: CacheKind) -> Result<CacheCleaned> {
    todo!()
}
