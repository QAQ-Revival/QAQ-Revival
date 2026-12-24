//! The wish history: reading its address from the game's log, the records and what they add up to.
//!
//! Follows <https://github.com/lyndon0na/wuwa-gacha-export> (MIT), whose exports can be imported;
//! its license is in `../licenses/wuwa-gacha-export-LICENSE.txt`.

pub mod address;
mod report;

use std::collections::BTreeMap;

use chrono::{SecondsFormat, Utc};

pub use address::Address;
pub use report::markdown;

use super::number;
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

impl Region {
    /// Its name in keys of saved records and in texts.
    pub fn id(self) -> &'static str {
        match self {
            Self::Cn => "cn",
            Self::Global => "global",
        }
    }
}

/// One entry as the server sent it, unknown fields included.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Record(Map<String, Value>);

impl Record {
    /// A whole number, which some exports write as text.
    fn number(&self, name: &str) -> Option<f64> {
        let value = match self.0.get(name)? {
            Value::Null => return None,
            Value::Number(value) => value.as_f64()?,
            Value::String(text) => number(text),
            _ => f64::NAN,
        };
        Some(value)
    }
    fn text(&self, name: &str) -> String {
        match self.0.get(name) {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(text)) => text.clone(),
            Some(value) => value.to_string(),
        }
    }
    /// Stars, 1 to 5.
    pub fn quality(&self) -> u64 {
        self.number("qualityLevel").unwrap_or_default() as u64
    }
    /// How many of the item came with one entry.
    pub fn count(&self) -> u64 {
        self.number("count").unwrap_or(1.) as u64
    }
    pub fn name(&self) -> String {
        self.text("name")
    }
    /// `2026-10-24 12:05:00`, the time of the game's server.
    pub fn time(&self) -> String {
        self.text("time")
    }
    /// Resonator or weapon, in the language of the game.
    pub fn kind(&self) -> String {
        self.text("resourceType")
    }
    pub fn banner(&self) -> String {
        self.text("cardPoolType")
    }

    fn is_valid(&self) -> bool {
        let whole = |value: f64, most: f64| value.fract() == 0. && (1. ..=most).contains(&value);
        let text = |name: &str, most: usize| {
            self.0.get(name).and_then(Value::as_str).is_some_and(|text| text.encode_utf16().count() <= most)
        };
        self.number("qualityLevel").is_some_and(|value| whole(value, 5.))
            && whole(self.number("count").unwrap_or(1.), 10000.)
            && text("name", 1000)
            && text("time", 100)
    }
}

/// Checks a pool's records before anything is counted or saved.
pub(super) fn validate_records(value: &Value) -> Result<Vec<Record>> {
    let records = (|| {
        let list = value.as_array().filter(|list| list.len() <= 100_000)?;
        let mut pulls = 0;
        let mut records = Vec::with_capacity(list.len());
        for item in list {
            let record = Record(item.as_object()?.clone());
            pulls += if record.is_valid() { record.count() } else { return None };
            if pulls > 1_000_000 {
                return None;
            }
            records.push(record);
        }
        Some(records)
    })();
    records.with_context(|| t!("gacha.invalidResponse"))
}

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

/// The time now as saved files write it.
pub(super) fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

impl Snapshot {
    pub(super) fn new(address: Address, pools: BTreeMap<u32, Vec<Record>>, failed_pools: Vec<FailedPool>) -> Self {
        Self {
            url: address.url,
            params: address.params,
            pools,
            fetched_at: now(),
            complete: failed_pools.is_empty(),
            failed_pools,
        }
    }

    /// Reads a saved or imported file. Everything the manager works with is checked, and the
    /// account is taken from the address alone.
    pub fn from_json(value: &Value) -> Result<Self> {
        Self::read(value).with_context(|| t!("gacha.invalidImport"))
    }

    fn read(value: &Value) -> Option<Self> {
        let address = Address::parse(value.get("url")?.as_str()?).ok()?;
        let mut pools = BTreeMap::new();
        for (id, records) in value.get("pools")?.as_object()? {
            let id = id.parse().ok().filter(|id| POOL_IDS.contains(id))?;
            pools.insert(id, validate_records(records).ok()?);
        }
        if pools.values().all(Vec::is_empty) {
            return None;
        }
        let failed = value.get("failedPools").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        let failed_pools = failed
            .iter()
            .filter_map(|item| {
                let id = u32::try_from(item.get("id")?.as_u64()?).ok().filter(|id| POOL_IDS.contains(id))?;
                let error = item.get("error").and_then(Value::as_str).unwrap_or_default();
                Some(FailedPool { id, error: error.chars().take(500).collect() })
            })
            .collect();
        Some(Self {
            url: address.url,
            params: address.params,
            pools,
            fetched_at: value.get("fetchedAt").and_then(Value::as_str).map_or_else(now, str::to_owned),
            complete: value.get("complete") != Some(&Value::Bool(false)),
            failed_pools,
        })
    }

    fn param(&self, name: &str) -> &str {
        self.params.get(name).and_then(Value::as_str).unwrap_or_default()
    }
    pub fn player_id(&self) -> &str {
        self.param("player_id")
    }
    pub fn server_id(&self) -> &str {
        self.param("svr_id")
    }
    pub fn region(&self) -> Region {
        Address::parse(&self.url).map_or(Region::Cn, |address| address.region)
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

fn percent(part: u64, total: u64) -> f64 {
    if total == 0 { 0. } else { part as f64 / total as f64 * 100. }
}

pub(crate) fn summarize_pool(id: u32, records: &[Record]) -> PoolSummary {
    let mut five: Vec<FiveStar> = Vec::new();
    let (mut total, mut four, mut pity) = (0, 0, 0);
    // The server answers newest first. Pulls of the same moment keep their order.
    for record in records.iter().rev() {
        let count = record.count();
        total += count;
        if record.quality() == 5 {
            for _ in 0..count {
                five.push(FiveStar {
                    name: record.name(),
                    time: record.time(),
                    kind: record.kind(),
                    banner: record.banner(),
                    pity: pity + 1,
                    lower_bound: five.is_empty(),
                });
                pity = 0;
            }
        } else {
            pity += count;
            if record.quality() == 4 {
                four += count;
            }
        }
    }
    let label = records.first().map(Record::banner).unwrap_or_default();
    PoolSummary {
        id,
        name: if label.bytes().all(|byte| byte.is_ascii_digit()) { pool_name(id) } else { label },
        total,
        rate: percent(five.len() as u64, total),
        pity,
        pity_lower_bound: five.is_empty(),
        five,
        four,
        first: records.last().map(Record::time).unwrap_or_default(),
        last: records.first().map(Record::time).unwrap_or_default(),
    }
}

pub fn summarize(snapshot: &Snapshot) -> Summary {
    let filled = snapshot.pools.iter().filter(|(_, records)| !records.is_empty());
    let pools: Vec<_> = filled.map(|(id, records)| summarize_pool(*id, records)).collect();
    let total = pools.iter().map(|pool| pool.total).sum();
    let five = pools.iter().map(|pool| pool.five.len() as u64).sum();
    let four = pools.iter().map(|pool| pool.four).sum();
    Summary { pools, total, five, four, rate: percent(five, total) }
}

#[cfg(test)]
pub(in crate::games::wuwa) mod tests {
    use super::*;

    pub fn record(quality: impl Into<Value>, count: impl Into<Value>, time: &str, name: &str) -> Value {
        json!({ "qualityLevel": quality.into(), "count": count.into(), "time": time, "name": name,
            "resourceType": "角色", "cardPoolType": "1" })
    }

    pub fn records() -> Value {
        json!([
            record(3, 3, "2026-10-24 12:05:00", "测试记录"),
            record(5, 1, "2026-10-24 12:04:00", "第二个五星"),
            record(3, 2, "2026-10-24 12:03:00", "测试记录"),
            record(5, 1, "2026-10-24 12:02:00", "第一个五星"),
            record(4, 1, "2026-10-24 12:01:00", "测试记录"),
            record(3, 2, "2026-10-24 12:00:00", "测试记录"),
        ])
    }

    fn pool(id: u32, records: Value) -> PoolSummary {
        summarize_pool(id, &validate_records(&records).unwrap())
    }

    #[test]
    fn pulls_are_counted_oldest_first_and_an_open_start_is_marked() {
        let summary = pool(1, records());
        assert_eq!((summary.total, summary.four, summary.rate, summary.pity), (10, 1, 20., 3));
        let five: Vec<_> = summary.five.iter().map(|item| (item.name.as_str(), item.pity, item.lower_bound)).collect();
        assert_eq!(five, [("第一个五星", 4, true), ("第二个五星", 3, false)]);
        assert_eq!((summary.first.as_str(), summary.last.as_str()), ("2026-10-24 12:00:00", "2026-10-24 12:05:00"));
        assert_eq!(summary.name, pool_name(1));
        let without = pool(2, json!([record("4", "2", "2026-10-24", "x")]));
        assert_eq!((without.total, without.pity, without.pity_lower_bound), (2, 2, true));
        let double = pool(1, json!([record(5, 2, "2026-10-24", "x")]));
        assert_eq!(double.five.iter().map(|item| item.pity).collect::<Vec<_>>(), [1, 1]);
        for broken in [record(5, -3, "2026-10-24", "x"), record(6, 1, "", "x"), record(5, 1.5, "", "x"), json!({ "name": "x" }), json!(1)] {
            assert!(validate_records(&json!([broken])).is_err());
        }
        assert!(validate_records(&json!([{ "qualityLevel": 3, "name": "x", "time": "y" }])).is_ok());
    }

    #[test]
    fn imported_records_survive_unchanged_and_the_account_comes_from_the_address() {
        let url = address::tests::link(false, "token");
        let mut first = record("5", null(), "2026-10-24", "x");
        first["extra"] = json!({ "kept": [1, 2.5] });
        let value = json!({ "url": url, "params": { "player_id": "wrong" }, "pools": { "12": [first], "2": [] },
            "failedPools": [{ "id": 3, "error": "x" }, { "id": 99 }], "complete": false });
        let snapshot = Snapshot::from_json(&value).unwrap();
        assert_eq!(snapshot.player_id(), "100000001");
        assert_eq!(snapshot.failed_pools, [FailedPool { id: 3, error: "x".into() }]);
        assert!(!snapshot.complete);
        let saved = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(saved["pools"], json!({ "2": [], "12": [first] }));
        let names: Vec<_> = saved.as_object().unwrap().keys().collect();
        assert_eq!(names, ["url", "params", "pools", "fetchedAt", "complete", "failedPools"]);
        assert_eq!(saved["params"].as_object().unwrap().keys().next().unwrap(), "player_id");
        for broken in [json!({ "1": { "length": 1 } }), json!({ "1": [] }), json!({ "10": records() }), json!([])] {
            let error = Snapshot::from_json(&json!({ "url": url, "pools": broken })).unwrap_err();
            assert_eq!(error.to_string(), t!("gacha.invalidImport"));
        }
    }

    fn null() -> Value {
        Value::Null
    }
}
