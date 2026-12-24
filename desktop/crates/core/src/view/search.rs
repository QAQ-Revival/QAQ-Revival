//! Search in names of characters, also by pinyin and by its initials.

use std::borrow::Cow;

use pinyin::ToPinyinMulti;

/// Text as search compares it: lower case, without spaces and punctuation.
pub fn normalize(text: &str) -> String {
    const IGNORED: &str = "·.。・'\"“”‘’`~!@#$%^&*()_+=-/{},:;<>?\\|[]";
    let text = text.to_lowercase();
    text.chars().filter(|letter| !letter.is_whitespace() && !IGNORED.contains(*letter)).collect()
}

/// The readings of one character of a name, or the character itself when it has none.
type Readings = Vec<Cow<'static, str>>;

/// One thing to search, prepared once. Matching allocates nothing.
#[derive(Clone, Debug, Default)]
pub struct Searchable {
    terms: Vec<String>,
    readings: Vec<Readings>,
}

impl Searchable {
    /// `terms` are further names besides `name`, which is also found by its pinyin.
    pub fn new<'a>(name: &str, terms: impl IntoIterator<Item = &'a str>) -> Self {
        let name = normalize(name);
        let mut all = vec![];
        for term in std::iter::once(name.clone()).chain(terms.into_iter().map(normalize)) {
            if !term.is_empty() && !all.contains(&term) {
                all.push(term);
            }
        }
        let mut has_pinyin = false;
        let readings = name.chars().map(|letter| match letter.to_pinyin_multi() {
            Some(multi) => {
                has_pinyin = true;
                let mut readings = Readings::new();
                for reading in multi.into_iter().map(|reading| Cow::Borrowed(plain(reading.plain()))) {
                    if !readings.contains(&reading) {
                        readings.push(reading);
                    }
                }
                readings
            }
            None => vec![Cow::Owned(letter.to_string())],
        });
        let readings = readings.collect();
        Self { terms: all, readings: if has_pinyin { readings } else { Vec::new() } }
    }

    /// `query` must be [`normalize`]d. An empty one matches everything.
    pub fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || self.terms.iter().any(|term| term.contains(query))
            || (0..self.readings.len()).any(|start| self.reads_from(start, query))
            || self.has_initials(query)
    }

    /// The query may begin and end within a syllable, but skips none in between.
    fn reads_from(&self, start: usize, query: &str) -> bool {
        self.readings[start].iter().any(|reading| {
            let mut inside = reading.char_indices().map(|(offset, _)| &reading[offset..]);
            inside.any(|rest| rest.starts_with(query) || self.goes_on(start + 1, query.strip_prefix(rest)))
        })
    }

    fn goes_on(&self, index: usize, query: Option<&str>) -> bool {
        let Some(query) = query else { return false };
        let Some(readings) = self.readings.get(index) else { return query.is_empty() };
        readings
            .iter()
            .any(|reading| reading.starts_with(query) || self.goes_on(index + 1, query.strip_prefix(&**reading)))
    }

    fn has_initials(&self, query: &str) -> bool {
        let length = query.chars().count();
        self.readings.windows(length).any(|window| {
            let mut pairs = window.iter().zip(query.chars());
            pairs.all(|(readings, letter)| readings.iter().any(|reading| reading.starts_with(letter)))
        })
    }
}

/// `ü` is typed as `v` or left out of names; the tables write it as `ü`.
fn plain(reading: &'static str) -> &'static str {
    match reading {
        "lü" => "lv",
        "nü" => "nv",
        "lüe" => "lve",
        "nüe" => "nve",
        reading => reading,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_found_by_text_alias_pinyin_and_initials() {
        let found = |name: &str, query: &str| Searchable::new(name, ["Perlica Chen", "佩丽卡"]).matches(&normalize(query));
        for query in ["", "陈千", "chenqian", "enqi", "cqy", "Qy", "perlica c", "佩丽", "chen qian yu"] {
            assert!(found("陈千语", query), "{query}");
        }
        for query in ["chqy", "chenyu", "yq", "陈语"] {
            assert!(!found("陈千语", query), "{query}");
        }
        // Either reading of a character with several counts.
        assert!(found("重岳", "chongyue") && found("重岳", "zhongyue") && found("长离", "changli"));
        assert!(found("女主", "nvzhu") && found("M9A小队", "m9axiaodui") && found("M9A小队", "axd"));
        assert!(!found("Amy", "my2"));
    }
}
