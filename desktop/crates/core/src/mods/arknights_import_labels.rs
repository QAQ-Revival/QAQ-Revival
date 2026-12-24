//! Hides the tags, notes and names our own Arknights converters once generated.
//!
//! The rule is tied to the exact `tags.json` it was made for, and only changes what is shown:
//! what the user entered wins, and no package or resource is renamed.

use std::{collections::HashSet, sync::LazyLock};

use regex::Regex;

use crate::prelude::*;

/// The store field that holds the rule.
pub const FIELD: &str = "arknights-import-labels";

/// Everything a decision is based on. The JSON values are `Null` when there is none.
#[derive(Clone, Debug, Default)]
pub struct Evidence<'a> {
    /// The parsed `tags.json`.
    pub author: Value,
    /// What the user entered.
    pub metadata: Value,
    /// The folder's name without the prefix.
    pub name: &'a str,
    /// The hash of `tags.json`.
    pub source_hash: &'a str,
    pub source: Value,
    pub ownership: Value,
    pub conversion: Value,
    pub resources: Vec<BoundResource>,
    pub pending: bool,
    /// The name the package had when it was installed.
    pub original_name: Option<&'a str>,
}

/// A file of the package and the game resource it replaces.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundResource {
    pub file: String,
    pub bundle: String,
    pub target: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LabelRule {
    pub version: u32,
    pub source_hash: String,
    #[serde(skip_serializing_if = "is_false")]
    pub hide_tags: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub hide_notes: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Another Mod beside it would show the same title.
    #[serde(skip_serializing_if = "is_false")]
    pub collision: bool,
}

fn is_false(value: &bool) -> bool {
    !value
}

/// What a rule puts over the author's values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Labels {
    pub hide_tags: bool,
    pub hide_notes: bool,
    pub import_display_name: Option<String>,
    pub import_name_conflict: bool,
}

const LOCAL: &str = "20261114-local";
const COLLECTION: &str = "20261025";
const DEFAULT_NOTE: &str = "从本地 arknights 资源目录转换；按当前 PC 资源绑定。";

/// The name of a Mod folder without `DISABLED_` or `DISABLE_`.
pub fn folder_name(dir: &Path) -> String {
    static PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)^DISABLED?_").expect("valid pattern"));
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    PREFIX.replace(&name, "").into_owned()
}

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value[field].as_str().unwrap_or_default()
}

/// A SHA-256 in lower-case hexadecimal.
fn is_hash(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|digit| digit.is_ascii_digit() || (b'a'..=b'f').contains(&digit))
}

fn base_name(path: &str) -> &str {
    path.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or_default()
}

/// True when one of the two converters wrote this `tags.json`.
pub fn known_batch(author: &Value) -> bool {
    let manager = &author["qaqm"];
    text(manager, "classificationSource") == "arknights-resources" && [COLLECTION, LOCAL].contains(&text(manager, "batchId"))
}

/// The name without the remark the local converter put behind it.
fn short_name(name: &str) -> String {
    static REMARK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("（本地导入(?:·(待支持|待转换|AB原图备选|方案[AB]))?）$").expect("valid pattern")
    });
    REMARK
        .replace(name, |found: &regex::Captures| found.get(1).map(|detail| format!("（{}）", detail.as_str())).unwrap_or_default())
        .into_owned()
}

/// Whether the conversion made every resource the package has now. It may have made more.
fn matches_conversion(conversion: &Value, resources: &[BoundResource]) -> bool {
    let Some(plans) = conversion["plans"].as_array().filter(|_| !resources.is_empty()) else { return false };
    let selected = conversion["selectedIds"].as_array();
    let signature = |file: &str, bundle: &str, target: &str| json!([file, bundle, target]).to_string().to_lowercase();
    let mut made = HashSet::new();
    for plan in plans {
        if selected.is_some_and(|selected| !selected.contains(&plan["id"])) {
            continue;
        }
        let (target, bundle, resource) = (text(plan, "target"), text(plan, "bundle"), text(plan, "resource"));
        if target.is_empty() || bundle.is_empty() || resource.is_empty() || !is_hash(text(plan, "sha256")) {
            return false;
        }
        made.insert(signature(target, bundle, resource));
    }
    resources.iter().all(|item| made.contains(&signature(&item.file, &item.bundle, &item.target)))
}

/// The tags the collection's converter gave: the names of the archives.
fn archive_tags(manager: &Value, evidence: &Evidence) -> Option<Vec<String>> {
    let (source, ownership, conversion) = (&evidence.source, &evidence.ownership, &evidence.conversion);
    let (batch, resources, canonical) = (
        text(manager, "batchId"),
        text(manager, "resourceFingerprint"),
        text(manager, "canonicalResourcesSha256"),
    );
    let groups = source["groupIds"].as_array()?;
    let known_group = |group: &Value| !group.is_null() && groups.contains(group);
    let archives: Option<Vec<&str>> = source["sourceArchives"].as_array()?.iter().map(Value::as_str).collect();
    let archives = archives?;
    let proven = source["schemaVersion"] == 1
        && text(source, "batch") == batch
        && text(ownership, "batch") == batch
        && known_group(&ownership["groupId"])
        && known_group(&conversion["groupId"])
        && is_hash(resources)
        && resources == text(source, "resourceFingerprint")
        && resources == text(conversion, "resourceFingerprint")
        && is_hash(canonical)
        && canonical == text(source, "canonicalResourcesSha256")
        && !archives.is_empty()
        && archives.iter().all(|name| !name.is_empty());
    if !proven {
        return None;
    }
    let mut tags: Vec<String> = Vec::new();
    for name in archives.into_iter().map(base_name) {
        if !tags.iter().any(|tag| tag == name) {
            tags.push(name.to_owned());
        }
    }
    Some(tags)
}

/// The rule for a package, when the evidence proves what was generated. The two converters used
/// different templates: a title, an archive's name, a date or a note alone never prove anything.
pub fn decide(evidence: &Evidence) -> Option<LabelRule> {
    let author = &evidence.author;
    if !known_batch(author) || !is_hash(evidence.source_hash) {
        return None;
    }
    let (manager, conversion) = (&author["qaqm"], &evidence.conversion);
    let local = text(manager, "batchId") == LOCAL;
    let source_file = text(manager, "sourceFile");
    let pending_issue = local
        && evidence.pending
        && text(manager, "migrationStatus") == "pending"
        && is_hash(text(manager, "sourceSha256"))
        && !source_file.is_empty();
    if !pending_issue && !matches_conversion(conversion, &evidence.resources) {
        return None;
    }
    let tags = |names: [&str; 2]| names.map(str::to_owned).to_vec();
    let generated = if !local {
        archive_tags(manager, evidence)?
    } else if pending_issue {
        tags(["本地导入", if source_file.starts_with("voice_cn/") { "语音" } else { "待转换" }])
    } else if manager["recoveredConcatenatedBundle"] == true
        && (manager["segment"] == 1 || manager["segment"] == 2)
        && conversion["success"] == true
        && conversion["selectedIds"].is_array()
    {
        tags(["本地导入", "剧情立绘"])
    } else if conversion["schemaVersion"] == 1
        && text(conversion, "kind") == "bundle"
        && base_name(text(conversion, "sourceRoot")).eq_ignore_ascii_case("arknights")
        && !text(manager, "appearanceAssignedAt").is_empty()
        && manager["arknightsScope"].is_object()
    {
        tags(["本地导入", "2026-11-14"])
    } else {
        return None;
    };
    let untouched = |field: &str| evidence.metadata.get(field).is_none();
    let mut rule = LabelRule { version: 1, source_hash: evidence.source_hash.to_owned(), ..Default::default() };
    rule.hide_tags = untouched("tags") && author["tags"] == json!(generated);
    let notes = author["notes"].as_str();
    let issue = text(manager, "importIssue");
    rule.hide_notes = local
        && untouched("notes")
        && (notes == Some(DEFAULT_NOTE) || pending_issue && !issue.is_empty() && notes == Some(issue));
    // Only the record of the installation can vouch for the original name. Variants, the status and
    // whatever tells sibling Mods apart stay.
    if local
        && evidence.original_name == Some(evidence.name)
        && author.get("displayName").is_none()
        && untouched("displayName")
    {
        let title = short_name(evidence.name);
        if !title.is_empty() && title != evidence.name {
            rule.name = Some(evidence.name.to_owned());
            rule.display_name = Some(title);
        }
    }
    (rule.hide_tags || rule.hide_notes || rule.display_name.is_some()).then_some(rule)
}

/// What to show for a package under its rule.
pub fn present(author: &Value, hash: &str, name: &str, rule: &LabelRule) -> Labels {
    let mut labels = Labels::default();
    if rule.version != 1 || rule.source_hash != hash || !known_batch(author) {
        return labels;
    }
    labels.hide_tags = rule.hide_tags;
    labels.hide_notes = rule.hide_notes;
    if text(&author["qaqm"], "batchId") == LOCAL && rule.name.as_deref() == Some(name) && author.get("displayName").is_none() {
        let title = short_name(name);
        if !title.is_empty() && title != name && rule.display_name.as_deref() == Some(&title) {
            labels.import_display_name = Some(title);
        } else {
            labels.import_name_conflict = rule.collision;
        }
    }
    labels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::store::digest;

    fn manager(batch: &str) -> Value {
        json!({
            "classificationSource": "arknights-resources", "appearanceAssignedAt": "2026-11-14T13:20:00Z",
            "arknightsScope": { "sectionId": "arknights:shared" }, "batchId": batch,
        })
    }

    fn with(mut value: Value, more: Value) -> Value {
        value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        value
    }

    fn conversion() -> Value {
        json!({ "schemaVersion": 1, "sourceRoot": "fixture/arknights", "kind": "bundle", "plans": [{
            "target": "album/picture.png", "bundle": "avg/images/74.ab", "resource": "img.png", "sha256": digest(b"picture"),
        }] })
    }

    fn resources() -> Vec<BoundResource> {
        vec![BoundResource {
            file: "album/picture.png".into(),
            bundle: "avg/images/74.ab".into(),
            target: "img.png".into(),
        }]
    }

    #[test]
    fn a_verified_local_conversion_hides_what_it_generated_and_nothing_else() {
        let hash = digest(b"tags");
        let name = "剧情 CG · 图集 74（本地导入）";
        let evidence = Evidence {
            author: json!({ "tags": ["本地导入", "2026-11-14"], "notes": DEFAULT_NOTE, "qaqm": manager(LOCAL) }),
            name,
            source_hash: &hash,
            conversion: conversion(),
            resources: resources(),
            original_name: Some(name),
            ..Default::default()
        };
        let rule = decide(&evidence).unwrap();
        let labels = present(&evidence.author, &hash, name, &rule);
        assert!(labels.hide_tags && labels.hide_notes);
        assert_eq!(labels.import_display_name.as_deref(), Some("剧情 CG · 图集 74"));
        assert_eq!(present(&evidence.author, &digest(b"changed"), name, &rule), Labels::default());
        // The Electron manager reads the same rule.
        assert_eq!(
            serde_json::to_string(&rule).unwrap(),
            format!(r#"{{"version":1,"sourceHash":"{hash}","hideTags":true,"hideNotes":true,"name":"{name}","displayName":"剧情 CG · 图集 74"}}"#)
        );

        let edited = Evidence { metadata: json!({ "tags": [], "displayName": "" }), ..evidence.clone() };
        let rule = decide(&edited).unwrap();
        assert_eq!((rule.hide_tags, rule.hide_notes, rule.display_name), (false, true, None));
        let mut other = evidence.clone();
        other.resources[0].bundle = "other.ab".into();
        assert_eq!(decide(&other), None);
    }

    #[test]
    fn archive_names_are_hidden_only_when_batch_owner_and_source_agree() {
        let (hash, sha, stamp) = (digest(b"archived"), digest(b"resources"), digest(b"canonical"));
        let fingerprints = json!({ "resourceFingerprint": sha, "canonicalResourcesSha256": stamp });
        let evidence = Evidence {
            author: json!({ "tags": ["one.7z", "two.zip"], "notes": "author wrote this",
                "qaqm": with(manager(COLLECTION), fingerprints.clone()) }),
            name: "Name (PC)",
            source_hash: &hash,
            source: with(fingerprints, json!({
                "schemaVersion": 1, "batch": COLLECTION, "groupIds": ["g"],
                "sourceArchives": ["folder/one.7z", "two.zip", "copy/one.7z"],
            })),
            ownership: json!({ "batch": COLLECTION, "groupId": "g" }),
            conversion: with(conversion(), json!({ "groupId": "g", "resourceFingerprint": sha })),
            resources: resources(),
            ..Default::default()
        };
        let rule = decide(&evidence).unwrap();
        let labels = present(&evidence.author, &hash, evidence.name, &rule);
        assert_eq!(labels, Labels { hide_tags: true, ..Default::default() });
        let foreign = json!({ "batch": COLLECTION, "groupId": "unrelated" });
        assert_eq!(decide(&Evidence { ownership: foreign, ..evidence.clone() }), None);
        assert_eq!(decide(&Evidence { metadata: json!({ "tags": ["one.7z", "two.zip"] }), ..evidence }), None);
    }

    #[test]
    fn a_pending_state_and_a_variant_stay_visible() {
        let (hash, issue) = (digest(b"picture"), "当前 QAQR 不支持 AudioClip 语音转换与加载。");
        let name = "澄闪 · 中文语音（本地导入·待支持）";
        let pending = Evidence {
            author: json!({ "tags": ["本地导入", "语音"], "notes": issue, "qaqm": with(manager(LOCAL), json!({
                "migrationStatus": "pending", "sourceFile": "voice_cn/demo.ab", "sourceSha256": hash, "importIssue": issue,
            })) }),
            source_hash: &hash,
            name,
            original_name: Some(name),
            pending: true,
            ..Default::default()
        };
        assert_eq!(decide(&pending).unwrap().display_name.as_deref(), Some("澄闪 · 中文语音（待支持）"));
        assert_eq!(decide(&Evidence { pending: false, ..pending }), None);

        let name = "剧情立绘 · 阿米娅（本地导入·方案B）";
        let mut plans = conversion()["plans"].clone();
        plans[0]["id"] = json!("2");
        let rule = decide(&Evidence {
            author: json!({ "tags": ["本地导入", "剧情立绘"], "notes": "version differences",
                "qaqm": with(manager(LOCAL), json!({ "recoveredConcatenatedBundle": true, "segment": 2 })) }),
            source_hash: &hash,
            name,
            original_name: Some(name),
            conversion: json!({ "success": true, "selectedIds": ["2"], "plans": plans }),
            resources: resources(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!((rule.display_name.as_deref(), rule.hide_notes), (Some("剧情立绘 · 阿米娅（方案B）"), false));
    }
}
