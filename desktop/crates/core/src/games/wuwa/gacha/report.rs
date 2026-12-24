//! The Markdown export.

use super::{Region, Snapshot, pool_name, summarize};
use crate::t;

/// Text inside a table: no column ends, line breaks or tags.
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace(['\r', '\n'], " ").replace(['<', '>'], "")
}

/// Two decimals, a half upwards.
pub fn percent(value: f64) -> String {
    // Only eighths can be exact halves of a hundredth; formatting would round those to even.
    let rounded = if (value * 8.).fract() == 0. { (value * 100. + 0.5).floor() / 100. } else { value };
    format!("{rounded:.2}%")
}

fn pity(count: u64, lower_bound: bool) -> String {
    if lower_bound { t!("gacha.lowerBound", count = count) } else { count.to_string() }
}

fn headings(names: &[&str]) -> String {
    let names: Vec<String> = names.iter().map(|name| t!(format!("gacha.{name}"))).collect();
    format!("| {} |", names.join(" | "))
}

/// Names the account but not the address, which gives access to it.
pub fn markdown(snapshot: &Snapshot) -> String {
    let summary = summarize(snapshot);
    let region = match snapshot.region() {
        Region::Cn => t!("gacha.cn"),
        Region::Global => t!("gacha.global"),
    };
    let (uid, server) = (cell(snapshot.player_id()), cell(snapshot.server_id()));
    let mut lines = vec![
        format!("# {}", t!("gacha.reportTitle")),
        String::new(),
        t!("gacha.account", uid = uid, region = region, server = server),
        t!("gacha.updated", time = snapshot.fetched_at),
        String::new(),
        t!("gacha.retention"),
        String::new(),
    ];
    if !snapshot.complete {
        lines.push(t!("gacha.partial"));
        lines.extend(snapshot.failed_pools.iter().map(|pool| format!("- {}: {}", pool_name(pool.id), cell(&pool.error))));
        lines.push(String::new());
    }
    lines.extend([
        format!("## {}", t!("gacha.overview")),
        String::new(),
        headings(&["pool", "total", "five", "four", "rate", "pity"]),
        "| --- | ---: | ---: | ---: | ---: | ---: |".into(),
    ]);
    lines.extend(summary.pools.iter().map(|pool| {
        format!(
            "| {} | {} | {} | {} | {} | {} |",
            cell(&pool.name),
            pool.total,
            pool.five.len(),
            pool.four,
            percent(pool.rate),
            pity(pool.pity, pool.pity_lower_bound)
        )
    }));
    for pool in summary.pools.iter().filter(|pool| !pool.five.is_empty()) {
        lines.extend([
            String::new(),
            format!("## {} · {}", cell(&pool.name), t!("gacha.details")),
            String::new(),
            headings(&["time", "name", "type", "pulls", "banner"]),
            "| --- | --- | --- | ---: | --- |".into(),
        ]);
        lines.extend(pool.five.iter().map(|item| {
            format!(
                "| {} | {} | {} | {} | {} |",
                cell(&item.time),
                cell(&item.name),
                cell(&item.kind),
                pity(item.pity, item.lower_bound),
                cell(&item.banner)
            )
        }));
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::games::wuwa::gacha::{address, tests::record};

    #[test]
    fn a_report_has_no_credentials_and_no_broken_tables() {
        let url = address::tests::link(false, "fixture-token");
        let pools = json!({ "1": [record(5, 1, "2026-10-24", "<bad>|line\nname")] });
        let value = json!({ "url": url, "pools": pools, "fetchedAt": "2026-10-24", "complete": false,
            "failedPools": [{ "id": 2, "error": "a|b" }] });
        let report = markdown(&Snapshot::from_json(&value).unwrap());
        assert!(report.contains("| 2026-10-24 | bad\\|line name | 角色 | 至少 1 | 1 |"), "{report}");
        assert!(report.contains("| 1 | 1 | 0 | 100.00% | 0 |"), "{report}");
        assert!(report.contains(": a\\|b\n\n## "), "{report}");
        assert!(!report.contains("fixture-token") && !report.contains('<'));
    }

    #[test]
    fn halves_round_up() {
        assert_eq!([3.125, 0.625, 20., 1.6666].map(percent), ["3.13%", "0.63%", "20.00%", "1.67%"]);
    }
}
