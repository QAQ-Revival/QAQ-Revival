//! Asks a model for names and tags of one Mod, from its folder name and its cover.

use std::collections::BTreeSet;

use super::{
    ai::{self, ChatMessage, ModSuggestions, NameGroup, NameSuggestion, SuggestRequest},
    tags::{self, SuggestedTags},
};
use crate::prelude::*;

/// The Mod a question is about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NamingTarget {
    pub game_id: String,
    pub character_name: String,
    pub mod_name: String,
    pub path: PathBuf,
}

/// Why an answer brought no tags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissingTags {
    /// The market has no tags to choose from.
    EmptyPool,
    NoneReturned,
    /// The model made up tags that are not in the pool.
    NoneMatched,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NamingAnswer {
    pub suggestions: ModSuggestions,
    pub missing_tags: Option<MissingTags>,
}

/// The rule that keeps a model to the tags of the pool, in the language of the question.
const TAG_RULE: &str = "从当前tag池中精确选择已有tag，禁止创造、改写、翻译或返回tag池中不存在的tag；如果tag池为空或没有合适tag，返回[]";

fn pool_text(pool: &[String], separator: &str) -> String {
    if pool.is_empty() { "(空)".into() } else { pool.join(separator) }
}

fn name_question(target: &NamingTarget, pool: &[String]) -> String {
    let NamingTarget { character_name: character, mod_name, .. } = target;
    let pool = pool_text(pool, "、");
    let example = |name: &str| json!([{ "character": character, "modName": name }]);
    let (artistic, label, structural) = (example("暗夜假日"), example("黑色蕾丝比基尼"), example("蕾丝比基尼配薄纱罩裙"));
    format!(
        r#"这是一个游戏mod。
当前文件夹名："{mod_name}"，角色为"{character}"
当前tag池：{pool}

请完成以下任务，只返回JSON，不要其他内容：
1. 按三种命名风格各给1-2个名称建议，格式为"角色-mod描述"
   - artistic（意境风）：有意境感的名称，如"余烬-暗夜假日"
   - label（标签风）：直接描述外观特征，如"余烬-黑色蕾丝比基尼"
   - structural（结构风）：描述服装部件组合，如"余烬-蕾丝比基尼配薄纱罩裙"
2. 推荐5-8个tag（中文），必须全部{TAG_RULE}

返回格式：
{{
  "names": {{
    "artistic":    {artistic},
    "label":       {label},
    "structural":  {structural}
  }},
  "tags": ["tag1","tag2","tag3"]
}}"#
    )
}

fn tag_question(target: &NamingTarget, pool: &[String], with_image: bool) -> String {
    let NamingTarget { character_name: character, mod_name, .. } = target;
    let pool = pool_text(pool, ", ");
    let basis = if with_image { "请根据mod名称和图片，推荐" } else { "请推荐" };
    format!(
        r#"这是一个游戏mod，名称为"{mod_name}"，角色为"{character}"。当前tag池：{pool}。{basis}5-8个合适的tag（中文）。必须只{TAG_RULE}。只返回JSON数组，格式：["tag1","tag2",...]"#
    )
}

/// The JSON between the first `open` and the last `close`. Models like to explain themselves around it.
fn json_in(answer: &str, open: char, close: char) -> Option<Value> {
    let (start, end) = (answer.find(open)?, answer.rfind(close)?);
    serde_json::from_str(answer.get(start..=end)?).ok()
}

/// The tags of an answer that the pool has, each once.
fn tags_in_pool(answer: &Value, pool: &[String]) -> (Vec<String>, Option<MissingTags>) {
    let returned: Vec<_> =
        answer.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::trim).filter(|tag| !tag.is_empty()).collect();
    let mut seen = BTreeSet::new();
    let known = returned.iter().filter(|tag| pool.iter().any(|known| known == *tag) && seen.insert(**tag));
    let known: Vec<_> = known.map(|tag| (*tag).to_owned()).collect();
    let missing = match known.is_empty() {
        false => None,
        true if pool.is_empty() => Some(MissingTags::EmptyPool),
        true if returned.is_empty() => Some(MissingTags::NoneReturned),
        true => Some(MissingTags::NoneMatched),
    };
    (known, missing)
}

fn read_names(names: &Value) -> Vec<NameGroup> {
    let text = |item: &Value, name: &str| item[name].as_str().unwrap_or_default().to_owned();
    let groups = names.as_object().into_iter().flatten().map(|(style, items)| NameGroup {
        style: style.clone(),
        label: match style.as_str() {
            "artistic" | "label" | "structural" => t!(format!("mods.ai.styles.{style}")),
            other => other.to_owned(),
        },
        items: items
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| {
                let (character, mod_name) = (text(item, "character"), text(item, "modName"));
                let full_name = if character.is_empty() { mod_name.clone() } else { format!("{character}-{mod_name}") };
                NameSuggestion { character, mod_name, full_name }
            })
            .collect(),
    });
    groups.filter(|group| !group.items.is_empty()).collect()
}

fn read_answer(answer: &str, pool: &[String]) -> Result<NamingAnswer> {
    let answer = json_in(answer, '{', '}').unwrap_or_default();
    let groups = read_names(&answer["names"]);
    ensure!(!groups.is_empty(), t!("mods.ai.invalidNameResponse"));
    let (tags, missing_tags) = tags_in_pool(&answer["tags"], pool);
    let suggestions = ModSuggestions { groups, all_tags: tags.clone(), tags, ..Default::default() };
    Ok(NamingAnswer { suggestions, missing_tags })
}

/// Suggests names and tags and remembers them. `pool` has the names of the market's tags and
/// `cover` the Mod's picture as a `data:` address.
pub fn suggest_names(target: &NamingTarget, pool: &[String], cover: Option<String>) -> Result<NamingAnswer> {
    let answer = ai::suggest(&SuggestRequest {
        messages: vec![ChatMessage::user(name_question(target, pool), cover)],
        max_tokens: 700,
        json_object: true,
        temperature: Some(0.2),
    })?;
    let answer = read_answer(&answer.content, pool)?;
    // The names are worth showing even when they cannot be remembered.
    if let Err(error) = remember(target, &answer.suggestions) {
        warn!("suggestions for {}: {error:#}", target.path.display());
    }
    Ok(answer)
}

fn remember(target: &NamingTarget, suggestions: &ModSuggestions) -> Result<()> {
    ai::save_suggestions(&target.path, suggestions.clone())?;
    let game_id = if target.game_id.is_empty() { "unknown" } else { &target.game_id };
    let tags = SuggestedTags {
        all_tags: suggestions.all_tags.clone(),
        pool_tags: suggestions.tags.clone(),
        new_tags: Vec::new(),
        timestamp: super::now(),
    };
    tags::save_suggested_tags(game_id, &target.character_name, &target.mod_name, tags)
}

/// Suggests tags of the pool for a Mod.
pub fn suggest_tags(
    target: &NamingTarget,
    pool: &[String],
    cover: Option<String>,
) -> Result<(Vec<String>, Option<MissingTags>)> {
    let answer = ai::suggest(&SuggestRequest {
        messages: vec![ChatMessage::user(tag_question(target, pool, cover.is_some()), cover)],
        max_tokens: 300,
        json_object: false,
        temperature: Some(0.2),
    })?;
    Ok(tags_in_pool(&json_in(&answer.content, '[', ']').unwrap_or_default(), pool))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_gives_names_by_style_and_only_tags_of_the_pool() {
        let pool = ["黑色", "蕾丝"].map(str::to_owned);
        let text = "好的：\n```json\n{\"names\":{\"artistic\":[{\"character\":\"余烬\",\"modName\":\"夜\"}],\"label\":[],\
            \"own\":[{\"modName\":\"B\"}]},\"tags\":[\" 黑色 \",\"红色\",\"黑色\",3]}\n```";
        let answer = read_answer(text, &pool).unwrap();
        let names: Vec<_> = answer.suggestions.groups.iter().map(|group| (group.style.as_str(), group.items[0].full_name.as_str())).collect();
        assert_eq!(names, [("artistic", "余烬-夜"), ("own", "B")]);
        assert_eq!((answer.suggestions.tags, answer.missing_tags), (vec!["黑色".to_owned()], None));
        assert!(read_answer("{\"tags\":[]}", &pool).is_err());
        assert_eq!(tags_in_pool(&json!(["红"]), &pool).1, Some(MissingTags::NoneMatched));
        assert_eq!(tags_in_pool(&json!([]), &pool).1, Some(MissingTags::NoneReturned));
        assert_eq!(tags_in_pool(&json!(["红"]), &[]).1, Some(MissingTags::EmptyPool));
    }

    #[test]
    fn a_question_shows_a_valid_example() {
        let target = NamingTarget { character_name: "\"A\"".into(), mod_name: "x".into(), ..Default::default() };
        let question = name_question(&target, &[]);
        assert!(question.contains("当前tag池：(空)"));
        let example = json_in(&question[question.find("返回格式").unwrap()..], '{', '}').unwrap();
        assert_eq!(example["names"]["label"][0]["character"], "\"A\"");
    }
}
