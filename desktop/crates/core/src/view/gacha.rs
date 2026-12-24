//! What the wish history page draws from the records of a pool.

use crate::games::wuwa::gacha::{PoolSummary, Record};

/// One entry of a pool, with what it took to get it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pull {
    pub name: String,
    pub time: String,
    pub kind: String,
    pub banner: String,
    /// 3 to 5.
    pub quality: u64,
    /// How many came with this entry.
    pub count: u64,
    /// For four and five stars the pulls since the one of the same rarity before, itself included.
    pub pity: Option<u64>,
    /// There may have been more pulls before the first known record.
    pub lower_bound: bool,
}

/// All entries, newest first, as the server sends them.
pub fn pulls(records: &[Record]) -> Vec<Pull> {
    let mut since = [0u64; 2];
    let mut first = [true; 2];
    let mut pulls: Vec<Pull> = records
        .iter()
        .rev()
        .map(|record| {
            let (quality, count) = (record.quality(), record.count());
            since[0] += count;
            since[1] += count;
            let rank = match quality {
                5 => Some(0),
                4 => Some(1),
                _ => None,
            };
            let pity = rank.map(|rank| std::mem::take(&mut since[rank]));
            let lower_bound = rank.is_some_and(|rank| std::mem::take(&mut first[rank]));
            Pull {
                name: record.name(),
                time: record.time(),
                kind: record.kind(),
                banner: record.banner(),
                quality,
                count,
                pity,
                lower_bound,
            }
        })
        .collect();
    pulls.reverse();
    pulls
}

/// How many five-stars took so many pulls, in steps of ten: `(1, 10, 3)` is three within ten.
pub fn spread(pool: &PoolSummary) -> Vec<(u64, u64, usize)> {
    let longest = pool.five.iter().map(|item| item.pity).max().unwrap_or_default();
    let mut steps: Vec<_> = (0..longest.div_ceil(10)).map(|step| (step * 10 + 1, step * 10 + 10, 0)).collect();
    for item in &pool.five {
        if let Some(step) = steps.get_mut((item.pity.max(1) as usize - 1) / 10) {
            step.2 += 1;
        }
    }
    steps
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Month {
    /// `2026-10`.
    pub name: String,
    pub total: u64,
    pub five: u64,
}

/// The pulls of each month from the first to the last, months without any included.
pub fn months(records: &[Record]) -> Vec<Month> {
    let number = |time: &str| -> Option<i32> {
        let (year, month) = (time.get(..4)?.parse::<i32>().ok()?, time.get(5..7)?.parse::<i32>().ok()?);
        (1..=12).contains(&month).then_some(year * 12 + month - 1)
    };
    let known: Vec<_> = records.iter().filter_map(|record| Some((number(&record.time())?, record))).collect();
    let (Some(first), Some(last)) = (known.iter().map(|item| item.0).min(), known.iter().map(|item| item.0).max()) else {
        return Vec::new();
    };
    // A broken date must not make thousands of columns.
    if last - first > 240 {
        return Vec::new();
    }
    let mut months: Vec<_> = (first..=last)
        .map(|month| Month { name: format!("{}-{:02}", month / 12, month % 12 + 1), ..Default::default() })
        .collect();
    for (month, record) in known {
        let month = &mut months[(month - first) as usize];
        month.total += record.count();
        month.five += if record.quality() == 5 { record.count() } else { 0 };
    }
    months
}

/// The average number of pulls for a five-star, without the first one, whose start is not known.
/// Nothing when no other is known.
pub fn average(pool: &PoolSummary) -> Option<f64> {
    let known: Vec<_> = pool.five.iter().filter(|item| !item.lower_bound).map(|item| item.pity as f64).collect();
    (!known.is_empty()).then(|| known.iter().sum::<f64>() / known.len() as f64)
}

/// `12,345`.
pub fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{games::wuwa::gacha::summarize_pool, prelude::*};

    fn records() -> Vec<Record> {
        let entry = |quality: u64, count: u64, time: &str| {
            serde_json::from_value(json!({ "qualityLevel": quality, "count": count, "time": time, "name": "x",
                "resourceType": "角色", "cardPoolType": "1" }))
            .unwrap()
        };
        vec![
            entry(3, 1, "2026-12-02 10:00:00"),
            entry(5, 1, "2026-12-01 10:00:00"),
            entry(4, 1, "2026-10-03 10:00:00"),
            entry(3, 11, "2026-10-02 10:00:00"),
            entry(5, 1, "2026-10-01 10:00:00"),
        ]
    }

    #[test]
    fn every_rarity_counts_its_own_pulls() {
        let pulls = pulls(&records());
        let read: Vec<_> = pulls.iter().map(|pull| (pull.quality, pull.pity, pull.lower_bound)).collect();
        assert_eq!(
            read,
            [(3, None, false), (5, Some(13), false), (4, Some(13), true), (3, None, false), (5, Some(1), true)]
        );
        let summary = summarize_pool(1, &records());
        assert_eq!(spread(&summary), [(1, 10, 1), (11, 20, 1)]);
        assert_eq!(average(&summary), Some(13.));
    }

    #[test]
    fn months_without_pulls_have_a_place() {
        let months = months(&records());
        let read: Vec<_> = months.iter().map(|month| (month.name.as_str(), month.total, month.five)).collect();
        assert_eq!(read, [("2026-10", 13, 1), ("2026-11", 0, 0), ("2026-12", 2, 1)]);
        assert_eq!(thousands(1234567), "1,234,567");
    }
}
