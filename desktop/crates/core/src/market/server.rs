//! What developer mode asks of the QAQM server: tags, game versions and the names of published Mods.

use std::{collections::HashSet, time::Duration};

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

use super::lenient::as_text;
use crate::{
    net::{self, Method, qaqm},
    prelude::*,
};

/// A tag of the server. Mods refer to it by `id`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerTag {
    /// The name, for a tag the server sent without an id.
    #[serde(deserialize_with = "super::lenient::text")]
    pub id: String,
    #[serde(deserialize_with = "super::lenient::text")]
    pub name: String,
    #[serde(deserialize_with = "super::lenient::text")]
    pub color: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameVersion {
    /// `all` for every game.
    #[serde(deserialize_with = "super::lenient::text")]
    pub game_id: String,
    #[serde(deserialize_with = "super::lenient::text")]
    pub version: String,
}

/// Forms and suggestions go on without the server rather than wait longer.
const SHORT: Duration = Duration::from_secs(4);

/// Reads from the configured server or one that stands in for it.
fn read(path: &str, timeout: Duration) -> Result<Value> {
    let request = qaqm::Request { timeout, ..qaqm::Request::get(path) };
    let answer = qaqm::send(&qaqm::server_url(), &request, &task::CancelToken::new())?;
    ensure!(answer.is_success(), t!("market.errors.serverResponse", status = answer.status));
    answer.json()
}

/// A list the server sends bare or in a field.
fn list<T: serde::de::DeserializeOwned>(data: &Value, field: &str) -> Vec<T> {
    let items = data.as_array().or_else(|| data[field].as_array());
    items.into_iter().flatten().filter_map(|item| T::deserialize(item).ok()).collect()
}

fn tags(data: &Value) -> Vec<ServerTag> {
    let mut tags: Vec<ServerTag> = list(data, "tags");
    for tag in &mut tags {
        if tag.id.is_empty() {
            tag.id = tag.name.clone();
        }
    }
    tags
}

/// The tags a Mod can be published with.
pub fn publish_tags() -> Result<Vec<ServerTag>> {
    Ok(tags(&read("/api/games/tags", SHORT)?))
}

/// The versions the server knows for all games, the current ones first.
pub fn game_versions() -> Result<Vec<GameVersion>> {
    Ok(list(&read("/api/mods/game-versions", SHORT)?, "versions"))
}

fn published_mods(game_id: &str) -> Result<Vec<Value>> {
    let game_id = utf8_percent_encode(game_id, NON_ALPHANUMERIC);
    let data = read(&format!("/api/mods?gameId={game_id}"), qaqm::ATTEMPT_TIMEOUT)?;
    Ok(list(&data, if data["mods"].is_array() { "mods" } else { "data" }))
}

/// The names of the Mods that are on the server for a game.
pub fn published_mod_names(game_id: &str) -> Result<HashSet<String>> {
    let names = published_mods(game_id)?.into_iter().map(|entry| as_text(&entry["name"]));
    Ok(names.filter(|name| !name.is_empty()).collect())
}

/// Every tag of the server's pool.
pub fn tag_pool() -> Result<Vec<ServerTag>> {
    Ok(tags(&read("/api/tags", qaqm::ATTEMPT_TIMEOUT)?))
}

/// Changes something on the configured server and only there: the administrator's key is not meant
/// for the servers that stand in for it.
fn write(method: Method, path: &str, admin_key: Option<&str>, body: Option<&Value>, failure: &str) -> Result<Value> {
    let server = qaqm::server_url();
    let mut request =
        net::fetch(method, format!("{}{path}", server.trim_end_matches('/'))).timeout(Duration::from_secs(30));
    if let Some(key) = admin_key {
        request = request.header("x-admin-key", key);
    }
    if let Some(body) = body {
        request = request.header("Content-Type", "application/json").body(body.to_string());
    }
    let response = request.send()?;
    let success = response.status().is_success();
    let data: Value = response.json().unwrap_or_default();
    if !success {
        bail!(Some(as_text(&data["error"])).filter(|error| !error.is_empty()).unwrap_or_else(|| failure.to_owned()));
    }
    Ok(data)
}

fn tag_path(id: &str) -> String {
    format!("/api/tags/{}", utf8_percent_encode(id, NON_ALPHANUMERIC))
}

pub fn create_tag(admin_key: &str, name: &str, color: &str) -> Result<()> {
    let body = json!({ "name": name.trim(), "color": color });
    write(Method::POST, "/api/tags", Some(admin_key), Some(&body), &t!("common.errors.createFailed")).map(drop)
}

pub fn update_tag(admin_key: &str, id: &str, name: &str, color: &str) -> Result<()> {
    let body = json!({ "name": name, "color": color });
    write(Method::PUT, &tag_path(id), Some(admin_key), Some(&body), &t!("common.errors.updateFailed")).map(drop)
}

pub fn delete_tag(admin_key: &str, id: &str) -> Result<()> {
    write(Method::DELETE, &tag_path(id), Some(admin_key), None, &t!("common.errors.deleteFailed")).map(drop)
}

/// Gives the published Mod of this name the tags, after adding those the pool does not have.
/// False when the Mod is not published.
pub fn publish_mod_tags(admin_key: &str, game_id: &str, mod_name: &str, tags: &[String]) -> Result<bool> {
    let pool = tag_pool().unwrap_or_default();
    let failure = t!("common.errors.createFailed");
    for tag in tags.iter().filter(|tag| !pool.iter().any(|known| known.id == **tag || known.name == **tag)) {
        if let Err(error) = write(Method::POST, "/api/tags", Some(admin_key), Some(&json!({ "name": tag })), &failure) {
            warn!("tag {tag}: {error:#}");
        }
    }
    let game_id = if game_id.is_empty() { "endfield" } else { game_id };
    let published = published_mods(game_id)?;
    let Some(entry) = published.iter().find(|entry| entry["name"] == mod_name) else { return Ok(false) };
    let path = format!("/api/games/tags/mod/{}", as_text(&entry["id"]));
    write(Method::PUT, &path, None, Some(&json!({ "tagIds": tags })), &t!("common.errors.updateFailed"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_read_bare_and_wrapped_and_with_a_missing_id() {
        let tag = |id: &str| ServerTag { id: id.into(), name: "泳装".into(), color: String::new() };
        let item = json!({ "id": 7, "name": "泳装" });
        assert_eq!(tags(&json!([item])), [tag("7")]);
        assert_eq!(tags(&json!({ "success": true, "tags": [{ "name": "泳装" }, 3] })), [tag("泳装")]);
        assert!(tags(&json!({ "error": "x" })).is_empty());
    }
}
