//! Operations of the developer kit on many published Mods at once.

use std::{collections::HashMap, fs};

use reqwest::blocking::multipart::{Form, Part};

use super::{
    Cover,
    access::{self, DevKit},
    script::{self, LogLevel, ScriptOutput, ScriptRun},
};
use crate::{
    characters::{libraries, shelves},
    games::{definitions::ENDFIELD, settings},
    net,
    prelude::*,
};

/// What `batch_cloud_ops.py` is asked to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BatchMode {
    #[default]
    Upload,
    SyncUpload,
    Replace,
    ListCloud,
    CheckLinks,
    FixLinks,
    /// Finds published Mods that are no longer in the local library. The answer is only a list: a page
    /// must not preselect any of it for deletion.
    DetectGhosts,
    DeleteMods,
}

impl BatchMode {
    fn argument(self) -> &'static str {
        match self {
            Self::Upload => "upload",
            Self::SyncUpload => "sync-upload",
            Self::Replace => "replace",
            Self::ListCloud => "list-cloud",
            Self::CheckLinks => "check-links",
            Self::FixLinks => "fix-links",
            Self::DetectGhosts => "detect-ghosts",
            Self::DeleteMods => "delete-mods",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct BatchRequest {
    pub mode: BatchMode,
    /// `endfield` when empty.
    pub game_id: String,
    pub characters: Vec<String>,
    pub password: String,
    pub force: bool,
    pub python_path: String,
    pub mod_ids: Vec<u64>,
    pub mod_names: Vec<String>,
}

/// A published Mod in an answer of the script. Which fields are filled depends on the operation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CloudItem {
    pub id: u64,
    pub char: String,
    pub name: String,
    pub status: String,
    pub reason: String,
    pub baidu_broken: bool,
    pub quark_broken: bool,
    pub image_url: String,
    pub pinned: bool,
}

impl CloudItem {
    fn read(item: &Map<String, Value>) -> Self {
        let text = |name| script::text(item, name);
        let flag = |name: &str| item.get(name).and_then(Value::as_bool).unwrap_or(false);
        Self {
            id: script::id(item, "id").unwrap_or(0),
            char: text("char"),
            name: text("name"),
            status: text("status"),
            reason: text("reason"),
            baidu_broken: flag("baiduBroken"),
            quark_broken: flag("quarkBroken"),
            image_url: text("imageUrl"),
            pinned: flag("pinned"),
        }
    }
}

/// One failed Mod of a batch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatchFailure {
    pub char: String,
    pub name: String,
    pub error: String,
}

impl BatchFailure {
    fn read_all(list: Value) -> Vec<Self> {
        let list = list.as_array().cloned().unwrap_or_default();
        list.iter()
            .map(|item| match item {
                Value::Object(item) => Self {
                    char: script::text(item, "char"),
                    name: script::text(item, "mod"),
                    error: script::text(item, "error"),
                },
                item => Self { error: item.as_str().unwrap_or_default().to_owned(), ..Default::default() },
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BatchUpdate {
    Progress { current: u32, total: u32, message: String },
    Log { message: String, level: LogLevel },
    /// The Mods a listing or a check found.
    Items { ghosts: bool, items: Vec<CloudItem> },
    Result { success: u32, errors: u32, failures: Vec<BatchFailure> },
    Finished { exit_code: i32 },
}

fn update(output: ScriptOutput) -> Option<BatchUpdate> {
    Some(match output {
        ScriptOutput::Log { message, level } => BatchUpdate::Log { message, level },
        ScriptOutput::Finished { exit_code } => BatchUpdate::Finished { exit_code },
        ScriptOutput::Message(mut message) => {
            let text = script::text(&message, "message");
            match script::text(&message, "type").as_str() {
                "progress" => BatchUpdate::Progress {
                    current: script::count(&message, "current"),
                    total: script::count(&message, "total"),
                    message: text,
                },
                "log" => BatchUpdate::Log { message: text, level: script::level(&message) },
                "error" => BatchUpdate::Log { message: text, level: LogLevel::Error },
                "result" => match message.remove("items") {
                    Some(Value::Array(items)) => BatchUpdate::Items {
                        ghosts: script::text(&message, "mode") == "ghosts",
                        items: items.iter().filter_map(Value::as_object).map(CloudItem::read).collect(),
                    },
                    _ => BatchUpdate::Result {
                        success: script::count(&message, "success"),
                        errors: script::count(&message, "errors"),
                        failures: message.remove("errorList").map(BatchFailure::read_all).unwrap_or_default(),
                    },
                },
                _ => return None,
            }
        }
    })
}

pub static BATCH_CLOUD: Topic<BatchUpdate> = Topic::new();

impl BatchRequest {
    fn game(&self) -> &str {
        if self.game_id.is_empty() { ENDFIELD } else { &self.game_id }
    }

    /// The scripts are not part of the manager. One that only knows `<character>/<Mod>` finds nothing
    /// in a library sorted into tabs, takes every published Mod for deleted here and has all of them
    /// offered for deletion from the market. While a sorting is unfinished no script finds them all.
    fn assert_library_is_known(&self, library: Option<&Path>, kit: &DevKit) -> Result<()> {
        let is_known = |library: &Path| {
            !libraries::is_interrupted(library) && (kit.knows_layout(shelves::LAYOUT) || !shelves::is_sorted(library))
        };
        ensure!(
            self.mode != BatchMode::DetectGhosts || library.is_none_or(is_known),
            t!("backend.developer.cloud.libraryLayoutUnknown", layout = shelves::LAYOUT)
        );
        Ok(())
    }
}

fn script_run(request: &BatchRequest, script: PathBuf, mods_dir: Option<PathBuf>) -> ScriptRun {
    let mut run = ScriptRun { python: request.python_path.clone(), script, ..Default::default() };
    run.option("--mode", request.mode.argument());
    run.option("--game-id", request.game());
    run.option("--mods-dir", mods_dir.unwrap_or_default());
    run.option("--characters", request.characters.join(","));
    run.option("--password", &request.password);
    if request.force {
        run.arguments.push("--force".into());
    }
    run.option("--mod-ids", request.mod_ids.iter().map(u64::to_string).collect::<Vec<_>>().join(","));
    run.option("--mod-names", request.mod_names.join(","));
    run
}

/// Starts a batch and returns at once; [`BATCH_CLOUD`] tells how it goes.
pub fn start_batch(request: BatchRequest) -> Result<()> {
    let kit = access::require_dev_kit_unlocked()?;
    let script = kit.batch_script_path.clone().filter(|script| script.exists());
    let script = script.with_context(|| t!("backend.developer.cloud.batchScriptMissing", batchScript = ""))?;
    // The library of the loader in use. EFMR's is not the folder the game's settings name.
    libraries::settled();
    let mods_dir = settings::mods_path(request.game());
    request.assert_library_is_known(mods_dir.as_deref(), &kit)?;
    let emit = |output| {
        if let Some(update) = update(output) {
            BATCH_CLOUD.emit(update);
        }
    };
    script::run(script_run(&request, script, mods_dir), emit)
        .map_err(|error| Error::msg(t!("backend.developer.cloud.startupFailed", reason = error)))?;
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImageUpload {
    pub id: u64,
    pub name: String,
    /// Why it was skipped or failed.
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MissingImages {
    /// Published Mods without an image.
    pub total: usize,
    pub filled: Vec<ImageUpload>,
    pub skipped: Vec<ImageUpload>,
    pub failed: Vec<ImageUpload>,
}

/// The folders of a library by the id the market knows their Mod by. Mods that did not come from
/// the market have none.
fn local_mods(library: &Path) -> HashMap<u64, PathBuf> {
    let folders = |folder: &Path| {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path())
    };
    let id = |folder: &Path| -> Option<u64> { fs::read_to_string(folder.join(".qaqmod_id")).ok()?.trim().parse().ok() };
    let items = shelves::items(library).unwrap_or_default().into_iter();
    let mods = items.flat_map(|character| folders(&character.root));
    mods.filter_map(|folder| Some((id(&folder).filter(|id| *id > 0)?, folder))).collect()
}

/// A Mod as `/api/mods` lists it.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PublishedMod {
    id: u64,
    name: String,
    image_url: Option<String>,
}

/// The answer is the list itself or an object around it.
#[derive(Deserialize)]
#[serde(untagged)]
enum PublishedMods {
    List(Vec<PublishedMod>),
    Object {
        #[serde(default)]
        mods: Vec<PublishedMod>,
    },
}

/// Uploads the local preview of every published Mod that has no image. The key goes only to
/// `server_url`, never to a replacement of that server.
pub fn fill_missing_images(admin_key: &str, server_url: Option<&str>) -> Result<MissingImages> {
    let server = server_url.filter(|url| !url.is_empty()).unwrap_or(net::qaqm::DEFAULT_SERVER_URL).trim_end_matches('/');
    let local = local_mods(&settings::existing_mods_path(&settings::active_game_id())?);
    let answer = net::client().get(format!("{server}/api/mods")).send()?;
    let status = answer.status();
    ensure!(status.is_success(), t!("backend.developer.cloud.modListRequestFailed", status = status.as_u16()));
    let (PublishedMods::List(mods) | PublishedMods::Object { mods }) = answer.json()?;
    let mut result = MissingImages::default();
    for item in mods.into_iter().filter(|item| item.image_url.as_deref().unwrap_or_default().is_empty()) {
        result.total += 1;
        let entry = |reason| ImageUpload { id: item.id, name: item.name.clone(), reason };
        let Some(folder) = local.get(&item.id) else {
            result.skipped.push(entry(t!("backend.developer.cloud.localFolderMissing")));
            continue;
        };
        match Cover::of(folder) {
            Ok(None) => result.skipped.push(entry(t!("backend.developer.cloud.localPreviewMissing"))),
            Ok(Some(cover)) => match upload(server, admin_key, item.id, cover) {
                Ok(()) => result.filled.push(entry(String::new())),
                Err(error) => result.failed.push(entry(error.to_string())),
            },
            Err(error) => result.failed.push(entry(error.to_string())),
        }
    }
    Ok(result)
}

fn upload(server: &str, admin_key: &str, id: u64, cover: Cover) -> Result<()> {
    let part = Part::bytes(cover.bytes.clone()).mime_str(cover.mime_type())?.file_name(cover.file_name);
    let request = net::client().post(format!("{server}/api/mods/{id}/upload-image")).header("x-admin-key", admin_key);
    let answer = request.multipart(Form::new().part("image", part)).send()?;
    let status = answer.status();
    if status.is_success() {
        return Ok(());
    }
    let answer: Value = answer.json().unwrap_or_default();
    match answer["error"].as_str().filter(|error| !error.is_empty()) {
        Some(error) => bail!("{error}"),
        None => bail!(t!("backend.developer.cloud.hTTP", status = status.as_u16())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_gets_only_the_options_that_were_filled_in() {
        let arguments = |request: &BatchRequest| {
            let run = script_run(request, "batch.py".into(), None);
            run.arguments.iter().map(|argument| argument.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ")
        };
        let mut request = BatchRequest { mode: BatchMode::CheckLinks, ..Default::default() };
        assert_eq!(arguments(&request), "--mode check-links --game-id endfield");
        request.mod_ids = vec![3, 4];
        request.characters = vec!["A".into(), "B".into()];
        request.force = true;
        assert_eq!(arguments(&request), "--mode check-links --game-id endfield --characters A,B --force --mod-ids 3,4");
    }

    #[test]
    fn no_script_judges_a_library_it_does_not_know() {
        let folder = tempfile::tempdir().unwrap();
        let library = folder.path();
        let runs = |mode, layout| {
            BatchRequest { mode, ..Default::default() }.assert_library_is_known(Some(library), &DevKit::with_layout(layout)).is_ok()
        };
        assert!(runs(BatchMode::DetectGhosts, json!(null)));
        fs::write(library.join(shelves::MARKER), "{\"version\":3}").unwrap();
        for (layout, expected) in [(json!(null), false), (json!(2), false), (json!("x"), false), (json!(3), true)] {
            assert_eq!(runs(BatchMode::DetectGhosts, layout), expected);
        }
        assert!(runs(BatchMode::CheckLinks, json!(null)));
        fs::create_dir(library.join(".qaqr-sorting")).unwrap();
        assert!(!runs(BatchMode::DetectGhosts, json!(3)));
    }

    #[test]
    fn a_result_is_a_list_of_mods_or_a_count() {
        let read = |message: Value| update(ScriptOutput::Message(message.as_object().unwrap().clone())).unwrap();
        let items = read(json!({ "type": "result", "mode": "ghosts", "items": [{ "id": "7", "name": "A", "baiduBroken": true }] }));
        let BatchUpdate::Items { ghosts: true, items } = items else { panic!() };
        assert_eq!((items[0].id, items[0].name.as_str(), items[0].baidu_broken), (7, "A", true));
        let result = read(json!({ "type": "result", "success": 2, "errors": 1, "errorList": [{ "mod": "B", "error": "x" }] }));
        let failure = BatchFailure { char: String::new(), name: "B".into(), error: "x".into() };
        assert_eq!(result, BatchUpdate::Result { success: 2, errors: 1, failures: vec![failure] });
        for list in ["[{\"id\":1,\"imageUrl\":null}]", "{\"mods\":[{\"id\":1}],\"total\":1}"] {
            let (PublishedMods::List(mods) | PublishedMods::Object { mods }) = serde_json::from_str(list).unwrap();
            assert_eq!(mods[0].id, 1);
        }
    }
}
