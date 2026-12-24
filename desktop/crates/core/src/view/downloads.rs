//! What the downloads page shows: favourite authors, categories, dates and sizes.

use chrono::{Local, TimeZone};

use crate::{
    api::sites::{Categories, Category, CharacterCategory, CreatorSort, Favorite},
    support::collate,
};

/// The favourites that match, as positions in `favorites`. Name and id are searched.
pub fn favorites(favorites: &[Favorite], query: &str, service: Option<&str>, sort: CreatorSort) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let mut shown: Vec<usize> = (0..favorites.len())
        .filter(|index| {
            let creator = &favorites[*index].creator;
            service.is_none_or(|service| creator.service == service)
                && (query.is_empty() || format!("{} {}", creator.name, creator.id).to_lowercase().contains(&query))
        })
        .collect();
    shown.sort_by(|left, right| {
        let (left, right) = (&favorites[*left].creator, &favorites[*right].creator);
        let by_name = || collate::compare(&left.name, &right.name);
        match sort {
            CreatorSort::Name => by_name(),
            CreatorSort::Popular => {
                right.favorited.cmp(&left.favorited).then(right.updated.cmp(&left.updated)).then_with(by_name)
            }
            CreatorSort::Updated => right.updated.cmp(&left.updated).then_with(by_name),
        }
    });
    shown
}

/// The platforms of the favourites, each once, in alphabetical order.
pub fn services(favorites: &[Favorite]) -> Vec<String> {
    let mut services: Vec<String> = favorites.iter().map(|favorite| favorite.creator.service.clone()).collect();
    services.sort();
    services.dedup();
    services
}

/// A category as a line of a list.
#[derive(Clone, Debug, PartialEq)]
pub struct CategoryLine {
    pub id: u64,
    pub name: String,
    pub count: u64,
    /// 0 for a category of the first level.
    pub depth: usize,
}

/// The categories one below the other. Those that stand for characters are left out, because
/// they have a list with portraits.
pub fn category_lines(categories: &Categories) -> Vec<CategoryLine> {
    fn add(nodes: &[Category], depth: usize, characters: Option<u64>, lines: &mut Vec<CategoryLine>) {
        for node in nodes {
            lines.push(CategoryLine { id: node.id, name: node.name.clone(), count: node.count, depth });
            if characters != Some(node.id) {
                add(&node.children, depth + 1, characters, lines);
            }
        }
    }
    let mut lines = Vec::new();
    add(&categories.tree, 0, categories.characters.as_ref().map(|branch| branch.id), &mut lines);
    lines
}

/// What a character category is called: the name the manager knows, else the site's.
pub fn character_name(item: &CharacterCategory) -> &str {
    item.character.as_deref().filter(|name| !name.is_empty()).unwrap_or(&item.category.name)
}

/// True when a character category matches under either of its names.
pub fn character_matches(item: &CharacterCategory, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || item.category.name.to_lowercase().contains(&query)
        || item.character.as_deref().is_some_and(|name| name.to_lowercase().contains(&query))
}

/// The archives search only for three characters and more.
pub fn is_search_too_short(query: &str) -> bool {
    (1..3).contains(&query.trim().chars().count())
}

/// `1234`, `1.2万`, `35万`, `1.4亿`.
pub fn compact_number(value: u64) -> String {
    let scaled = |unit: f64, name: &str| {
        let value = value as f64 / unit;
        if value < 9.95 {
            let text = format!("{value:.1}");
            format!("{}{name}", text.strip_suffix(".0").unwrap_or(&text))
        } else {
            format!("{value:.0}{name}")
        }
    };
    match value {
        0..10_000 => value.to_string(),
        10_000..99_995_000 => scaled(1e4, "万"),
        _ => scaled(1e8, "亿"),
    }
}

/// `2026/12/5` in the local time. Nothing for an unknown time.
pub fn short_date(milliseconds: i64) -> Option<String> {
    format(milliseconds, "%Y/%-m/%-d")
}

/// `2026/12/05 14:30` in the local time. Nothing for an unknown time.
pub fn date_time(milliseconds: i64) -> Option<String> {
    format(milliseconds, "%Y/%m/%d %H:%M")
}

fn format(milliseconds: i64, pattern: &str) -> Option<String> {
    if milliseconds <= 0 {
        return None;
    }
    Some(Local.timestamp_millis_opt(milliseconds).single()?.format(pattern).to_string())
}

/// `512 B`, `48 KB`, `12.3 MB`, `1.4 GB`. Nothing for an unknown size.
pub fn file_size(bytes: u64) -> Option<String> {
    const KB: f64 = 1024.;
    let value = bytes as f64;
    match value {
        0. => None,
        _ if value >= KB * KB * KB => Some(format!("{:.1} GB", value / KB / KB / KB)),
        _ if value >= KB * KB => Some(format!("{:.1} MB", value / KB / KB)),
        _ if value >= KB => Some(format!("{:.0} KB", value / KB)),
        _ => Some(format!("{bytes} B")),
    }
}

/// How long something took, `42 秒` up to `3 小时 5 分`.
pub fn duration(milliseconds: u64) -> String {
    let seconds = (milliseconds + 500) / 1000;
    let minutes = seconds / 60;
    match (minutes, minutes / 60) {
        (0, _) => t!("downloads.jobs.seconds", value = seconds),
        (_, 0) => t!("downloads.jobs.minutes", minutes = minutes, seconds = seconds % 60),
        (_, hours) => t!("downloads.jobs.hours", hours = hours, minutes = minutes % 60),
    }
}

/// Milliseconds since 1970, as tasks and jobs keep their times.
pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::sites::{CharacterBranch, Creator};

    fn favorite(name: &str, service: &str, updated: i64, favorited: u64) -> Favorite {
        Favorite {
            creator: Creator {
                name: name.into(),
                id: format!("id-{name}"),
                service: service.into(),
                updated,
                favorited,
                ..Default::default()
            },
            added_at: 0,
            checked_at: 0,
            missing: false,
            changes_count: 0,
            new_count: 0,
            edited_count: 0,
            read_token: String::new(),
        }
    }

    #[test]
    fn favourites_are_found_by_name_or_id_and_ordered() {
        let list = [favorite("beta", "patreon", 1, 9), favorite("Alpha", "fanbox", 3, 2), favorite("gamma", "patreon", 2, 9)];
        assert_eq!(favorites(&list, "", None, CreatorSort::Updated), [1, 2, 0]);
        assert_eq!(favorites(&list, "", None, CreatorSort::Popular), [2, 0, 1]);
        assert_eq!(favorites(&list, "", None, CreatorSort::Name), [1, 0, 2]);
        assert_eq!(favorites(&list, " ALPH ", None, CreatorSort::Name), [1]);
        assert_eq!(favorites(&list, "id-", Some("patreon"), CreatorSort::Name), [0, 2]);
        assert_eq!(services(&list), ["fanbox", "patreon"]);
    }

    #[test]
    fn characters_are_not_repeated_among_the_categories() {
        let node = |id, children| Category { id, name: id.to_string(), children, ..Default::default() };
        let categories = Categories {
            tree: vec![node(1, vec![node(2, vec![node(3, vec![])])]), node(4, vec![node(5, vec![])])],
            characters: Some(CharacterBranch { id: 2, name: "2".into(), items: Vec::new() }),
        };
        let lines: Vec<(u64, usize)> = category_lines(&categories).iter().map(|line| (line.id, line.depth)).collect();
        assert_eq!(lines, [(1, 0), (2, 1), (4, 0), (5, 1)]);
    }

    #[test]
    fn numbers_are_shortened_as_they_are_read() {
        let texts = [(0, "0"), (9999, "9999"), (10_000, "1万"), (12_345, "1.2万"), (99_600, "10万"), (1_234_567, "123万")];
        for (value, text) in texts {
            assert_eq!(compact_number(value), text);
        }
        assert_eq!(compact_number(99_999_999), "1亿");
        assert_eq!(compact_number(140_000_000), "1.4亿");
    }

    #[test]
    fn unknown_values_give_no_text() {
        assert_eq!(short_date(0), None);
        assert_eq!(file_size(0), None);
        assert_eq!(file_size(12_900_000).as_deref(), Some("12.3 MB"));
        assert!(is_search_too_short("二字"));
        assert!(!is_search_too_short("") && !is_search_too_short("abc"));
    }
}
