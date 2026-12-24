//! Text the way JavaScript writes and orders it, for files and fingerprints the Electron
//! manager, the loaders and their tools also compute.

use std::{cmp::Ordering, fmt::Write as _, io, sync::OnceLock};

use icu_collator::{Collator, CollatorBorrowed, options::CollatorOptions, preferences::CollationNumericOrdering};
use icu_locale_core::Locale;
use serde::Serialize;

/// `JSON.stringify(value)`. Unlike `serde_json::to_string` a whole number has no fraction,
/// whatever type it is kept in.
pub fn stringify(value: &impl Serialize) -> String {
    let mut output = Vec::new();
    let mut serializer = serde_json::Serializer::with_formatter(&mut output, Numbers);
    if let Err(error) = value.serialize(&mut serializer) {
        log::error!("JSON: {error}");
    }
    String::from_utf8(output).unwrap_or_default()
}

/// `String(value)` of a number.
pub fn number(value: f64) -> String {
    let mut output = String::new();
    if value.fract() == 0. && value.abs() < 1e21 {
        let _ = write!(output, "{value:.0}");
        return if output == "-0" { "0".into() } else { output };
    }
    let _ = write!(output, "{}", serde_json::json!(value));
    output
}

struct Numbers;

impl serde_json::ser::Formatter for Numbers {
    fn write_f64<W: ?Sized + io::Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        writer.write_all(number(value).as_bytes())
    }
}

fn collator(locale: Locale, numeric: bool) -> CollatorBorrowed<'static> {
    let mut preferences: icu_collator::CollatorPreferences = locale.into();
    if numeric {
        preferences.numeric_ordering = Some(CollationNumericOrdering::True);
    }
    match Collator::try_new(preferences, CollatorOptions::default()) {
        Ok(collator) => collator,
        // The tables are compiled in; without them the root order is all there is.
        Err(error) => {
            log::error!("collation: {error}");
            Collator::try_new(Default::default(), CollatorOptions::default()).expect("the root order is compiled in")
        }
    }
}

/// `new Intl.Collator("zh-CN").compare`, and `localeCompare` on a Chinese system: Chinese by
/// its pinyin, before Latin letters.
pub fn compare(left: &str, right: &str) -> Ordering {
    static CHINESE: OnceLock<CollatorBorrowed<'static>> = OnceLock::new();
    CHINESE.get_or_init(|| collator(icu_locale_core::locale!("zh-CN"), false)).compare(left, right)
}

/// `new Intl.Collator("en", { numeric: true }).compare`: `a2` before `a10`.
pub fn compare_numeric(left: &str, right: &str) -> Ordering {
    static NUMERIC: OnceLock<CollatorBorrowed<'static>> = OnceLock::new();
    NUMERIC.get_or_init(|| collator(icu_locale_core::locale!("en"), true)).compare(left, right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_are_written_as_javascript_writes_them() {
        let value = json!({ "a": [1766638800123.4568, 1766638800000.0, 0.5, -0.0, 7], "b": "\u{1}\"\\中" });
        assert_eq!(stringify(&value), "{\"a\":[1766638800123.4568,1766638800000,0.5,0,7],\"b\":\"\\u0001\\\"\\\\中\"}");
        let text = "[1766638800123.4568,1761712345678.1235]";
        assert_eq!(stringify(&serde_json::from_str::<serde_json::Value>(text).unwrap()), text);
    }

    #[test]
    fn names_are_ordered_as_icu_orders_them() {
        let mut names = vec!["缪尔赛思/立绘›B版", "阿米娅/立绘›版本 2", "NPC/立绘", "缪尔赛思/立绘›A版", "a/b", "A/b", "剧情图片/75 · CG 02", "阿米娅/立绘›版本 10"];
        names.sort_by(|a, b| compare(a, b));
        assert_eq!(names, ["阿米娅/立绘›版本 10", "阿米娅/立绘›版本 2", "剧情图片/75 · CG 02", "缪尔赛思/立绘›A版", "缪尔赛思/立绘›B版", "a/b", "A/b", "NPC/立绘"]);
        assert_eq!(compare_numeric("cg_2", "cg_10"), Ordering::Less);
    }
}
