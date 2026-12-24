//! The wish history: reading its address from the game's log, the records and what they add up to.
//!
//! Follows <https://github.com/lyndon0na/wuwa-gacha-export> (MIT), whose exports can be imported;
//! its license is in `licenses/wuwa-gacha-export-LICENSE.txt`.

use std::collections::BTreeMap;

use crate::prelude::*;

pub const POOL_IDS: [u32; 11] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 12, 13];

pub fn pool_name(id: u32) -> String {
    t!(format!("gacha.pools.pool{id}"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Cn,
    Global,
}

/// One entry as the server sent it, unknown fields included.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Record(Map<String, Value>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedPool {
    pub id: u32,
    pub error: String,
}

/// The records of one account, as saved and as exported.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub url: String,
    /// The parameters of `url`.
    params: Map<String, Value>,
    /// Newest first in each pool.
    pub pools: BTreeMap<u32, Vec<Record>>,
    pub fetched_at: String,
    pub complete: bool,
    pub failed_pools: Vec<FailedPool>,
}

impl Snapshot {
    pub fn player_id(&self) -> &str {
        todo!()
    }
    pub fn server_id(&self) -> &str {
        todo!()
    }
    pub fn region(&self) -> Region {
        todo!()
    }
}

/// A five-star pull.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FiveStar {
    pub name: String,
    pub time: String,
    pub kind: String,
    pub banner: String,
    /// Pulls since the one before, itself included.
    pub pity: u64,
    /// The first of the known records: there may have been more pulls before.
    pub lower_bound: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PoolSummary {
    pub id: u32,
    pub name: String,
    pub total: u64,
    /// Oldest first.
    pub five: Vec<FiveStar>,
    pub four: u64,
    /// Five-star pulls in percent.
    pub rate: f64,
    /// Pulls since the last five-star.
    pub pity: u64,
    pub pity_lower_bound: bool,
    pub first: String,
    pub last: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub pools: Vec<PoolSummary>,
    pub total: u64,
    pub five: u64,
    pub four: u64,
    pub rate: f64,
}
