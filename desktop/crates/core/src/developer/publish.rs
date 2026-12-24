//! Publishes one Mod with the developer kit's `publish_mod_cli.py`.

use std::{
    collections::BTreeMap,
    sync::{LazyLock, Mutex, PoisonError},
};

use rand::RngExt;
use regex::Regex;

use super::{
    Cover, access,
    script::{self, LogLevel, ScriptOutput, ScriptProcess, ScriptRun},
};
use crate::{characters::directories, games::settings, prelude::*, support::hash};

/// What is done with a Mod. A plain publish has no `--mode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PublishMode {
    #[default]
    Publish,
    /// Adds missing links to a published Mod.
    SupplementLink,
    /// Repeats only the direct download upload.
    RetryR2,
}

#[derive(Clone, Debug, Default)]
pub struct PublishRequest {
    /// From [`new_task_id`]; made here when empty.
    pub task_id: String,
    pub mode: PublishMode,
    /// Found by character and Mod name when missing.
    pub mod_folder: Option<PathBuf>,
    pub character_name: String,
    pub mod_name: String,
    pub version: String,
    pub game_version: String,
    pub game_id: String,
    /// `d3d` or `pak`.
    pub mod_mode: String,
    pub description: String,
    pub author: String,
    pub source_url: String,
    pub is_nsfw: bool,
    pub use_adult_image_host: bool,
    pub tag_ids: Vec<String>,
    pub python_path: String,
    pub winrar_path: String,
    pub mod_id: Option<u64>,
    pub providers: Vec<String>,
    pub baidu_link: String,
    pub quark_link: String,
}

/// Where a Mod was published.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PublishLinks {
    pub mod_id: Option<u64>,
    pub baidu: String,
    pub quark: String,
    pub direct_install: Option<bool>,
    pub cdn_object_key: String,
}

fn pattern(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

impl PublishLinks {
    /// Takes over what a later message knows better.
    pub fn merge(&mut self, newer: PublishLinks) {
        self.mod_id = newer.mod_id.or(self.mod_id);
        self.direct_install = newer.direct_install.or(self.direct_install);
        for (link, newer) in [
            (&mut self.baidu, newer.baidu),
            (&mut self.quark, newer.quark),
            (&mut self.cdn_object_key, newer.cdn_object_key),
        ] {
            if !newer.is_empty() {
                *link = newer;
            }
        }
    }

    /// The id and the links a log line mentions.
    pub fn from_log(line: &str) -> Self {
        static ID: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?:市场 ID:|ID\s*=)\s*(\d+)"));
        static BAIDU: LazyLock<Regex> = LazyLock::new(|| pattern(r"百度[:：]\s*(https?://\S+)"));
        static QUARK: LazyLock<Regex> = LazyLock::new(|| pattern(r"夸克[:：]\s*(https?://\S+)"));
        let find = |pattern: &Regex| pattern.captures(line).map(|found| found[1].to_owned()).unwrap_or_default();
        Self { mod_id: find(&ID).parse().ok(), baidu: find(&BAIDU), quark: find(&QUARK), ..Default::default() }
    }
}

/// How far the direct download upload is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UploadMetrics {
    pub speed: String,
    /// Without the percent sign.
    pub percent: String,
    pub transferred: String,
    pub total: String,
}

impl UploadMetrics {
    pub fn from_log(line: &str) -> Option<Self> {
        static SPEED: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)(\d+(?:\.\d+)?\s*[KMG]?B/s)"));
        static PROGRESS: LazyLock<Regex> =
            LazyLock::new(|| pattern(r"(?i)(\d+(?:\.\d+)?)%\s+(\d+(?:\.\d+)?\s*[KMG]?B)/(\d+(?:\.\d+)?\s*[KMG]?B)"));
        if !line.contains("R2") {
            return None;
        }
        let speed = SPEED.captures(line).map(|found| found[1].to_owned());
        let progress = PROGRESS.captures(line).map(|found| [1, 2, 3].map(|index| found[index].to_owned()));
        if speed.is_none() && progress.is_none() {
            return None;
        }
        let [percent, transferred, total] = progress.unwrap_or_default();
        Some(Self { speed: speed.unwrap_or_default(), percent, transferred, total })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PublishStep {
    Progress { step: u32, total: u32, message: String },
    Log { message: String, level: LogLevel },
    Success { message: String, links: PublishLinks },
    Failure { message: String },
    Finished { exit_code: i32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PublishUpdate {
    pub task_id: String,
    pub step: PublishStep,
}

pub static PUBLISH: Topic<PublishUpdate> = Topic::new();

/// Publishing scripts that are running, by task.
static RUNNING: Mutex<BTreeMap<String, ScriptProcess>> = Mutex::new(BTreeMap::new());

fn running<R>(work: impl FnOnce(&mut BTreeMap<String, ScriptProcess>) -> R) -> R {
    work(&mut RUNNING.lock().unwrap_or_else(PoisonError::into_inner))
}

pub fn new_task_id() -> String {
    let random: String = rand::rng().sample_iter(rand::distr::Alphanumeric).take(6).map(char::from).collect();
    format!("publish-{}-{}", chrono::Utc::now().timestamp_millis(), random.to_lowercase())
}

fn step(output: ScriptOutput) -> Option<PublishStep> {
    Some(match output {
        ScriptOutput::Log { message, level } => PublishStep::Log { message, level },
        ScriptOutput::Finished { exit_code } => PublishStep::Finished { exit_code },
        ScriptOutput::Message(message) => {
            let text = |name| script::text(&message, name);
            match text("type").as_str() {
                "progress" => PublishStep::Progress {
                    step: script::count(&message, "step"),
                    total: script::count(&message, "total"),
                    message: text("message"),
                },
                "log" => PublishStep::Log { message: text("message"), level: script::level(&message) },
                "success" => PublishStep::Success {
                    message: text("message"),
                    links: PublishLinks {
                        mod_id: script::id(&message, "modId"),
                        baidu: text("baiduLink"),
                        quark: text("quarkLink"),
                        direct_install: message.get("directInstall").and_then(Value::as_bool),
                        cdn_object_key: text("cdnObjectKey"),
                    },
                },
                "error" => PublishStep::Failure { message: text("message") },
                _ => return None,
            }
        }
    })
}

fn script_run(request: &PublishRequest, script: PathBuf, server_root: Option<PathBuf>, folder: &Path) -> ScriptRun {
    let mut run = ScriptRun { python: request.python_path.clone(), script, ..Default::default() };
    let version = [&request.game_version, &request.version].into_iter().find(|version| !version.is_empty());
    let id = request.mod_id.map(|id| id.to_string()).unwrap_or_default();
    run.arguments = vec!["--mod-folder".into(), folder.into()];
    run.arguments.extend(["--char".into(), request.character_name.clone().into()]);
    run.arguments.extend(["--mod-name".into(), request.mod_name.clone().into()]);
    run.arguments.extend(["--version".into(), version.map_or("v1.0", String::as_str).into()]);
    run.option("--mode", match request.mode {
        PublishMode::Publish => "",
        PublishMode::SupplementLink => "supplement-link",
        PublishMode::RetryR2 => "retry-r2",
    });
    run.option("--mod-id", id);
    run.option("--providers", request.providers.join(","));
    run.option("--baidu-link", &request.baidu_link);
    run.option("--quark-link", &request.quark_link);
    run.option("--game-version", &request.game_version);
    run.option("--game-id", &request.game_id);
    run.option("--mod-mode", &request.mod_mode);
    run.option("--description", &request.description);
    run.option("--author", &request.author);
    run.option("--source-url", &request.source_url);
    if request.is_nsfw {
        run.arguments.push("--nsfw".into());
    }
    run.arguments.push(if request.use_adult_image_host { "--adult-image-host" } else { "--no-adult-image-host" }.into());
    run.option("--tags", request.tag_ids.join(","));
    run.option("--winrar", &request.winrar_path);
    // The publisher reads this name.
    run.environment.extend(server_root.map(|root| ("QAQM_SERVER_ROOT", root.into())));
    run
}

/// The folder of the request, or the one its character and Mod name mean.
fn source_folder(request: &PublishRequest) -> Result<PathBuf> {
    let given = request.mod_folder.clone().filter(|folder| !folder.as_os_str().is_empty());
    let folder = match given {
        None if !request.character_name.is_empty() && !request.mod_name.is_empty() => {
            let game_id = if request.game_id.is_empty() { settings::active_game_id() } else { request.game_id.clone() };
            directories::resolve_character_mod_path(&request.character_name, &request.mod_name, &game_id)?
        }
        given => given,
    }
    .unwrap_or_default();
    ensure!(folder.exists(), t!("backend.developer.publish.modFolderMissing", resolvedModFolder = folder.display()));
    ensure!(folder.is_dir(), t!("backend.developer.publish.modSourceNotDirectory", resolvedModFolder = folder.display()));
    Ok(folder)
}

/// Starts publishing and returns the task's id; [`PUBLISH`] tells how it goes.
pub fn publish(request: PublishRequest) -> Result<String> {
    let kit = access::require_dev_kit_unlocked()?;
    let script = kit.publish_script_path.filter(|script| script.exists());
    let script = script.with_context(|| t!("backend.developer.publish.publishScriptMissing", devKitScriptPath = ""))?;
    let folder = source_folder(&request)?;
    let task_id = if request.task_id.is_empty() { new_task_id() } else { request.task_id.clone() };
    let run = script_run(&request, script, kit.server_root_path, &folder);
    let output = {
        let task_id = task_id.clone();
        move |output| {
            if matches!(output, ScriptOutput::Finished { .. }) {
                running(|tasks| tasks.remove(&task_id));
            }
            if let Some(step) = step(output) {
                PUBLISH.emit(PublishUpdate { task_id: task_id.clone(), step });
            }
        }
    };
    // Held while starting, so that a script that ends at once is not listed after its end.
    running(|tasks| {
        let process = script::run(run, output)
            .map_err(|error| Error::msg(t!("backend.developer.publish.startupFailed", reason = error)))?;
        tasks.insert(task_id.clone(), process);
        Ok(task_id)
    })
}

pub fn cancel(task_id: &str) -> Result<()> {
    ensure!(!task_id.is_empty(), t!("backend.developer.publish.publishTaskIdMissing"));
    let process = running(|tasks| tasks.get(task_id).copied());
    process.with_context(|| t!("backend.developer.publish.publishTaskMissing"))?.stop()
}

/// The server knows a publisher's Mod by this key, so its form must never change.
fn publish_key(folder: &Path, game_id: &str, character_name: &str, mod_name: &str) -> String {
    let folder = paths::resolve(folder).to_string_lossy().replace('\\', "/").to_lowercase();
    let identity = [&game_id.trim().to_lowercase(), character_name.trim(), mod_name.trim(), &folder].join("|");
    let digest = hash::sha256(identity);
    let game_id = if game_id.is_empty() { "endfield" } else { game_id };
    format!("local-client:{game_id}:{}", &digest[..24])
}

/// The keys under which this computer published a Mod of the market. The server knows a
/// publisher by them. Empty when the Mod is not in the library.
pub fn market_publish_keys(
    mod_id: u64,
    game_id: Option<&str>,
    character_name: Option<&str>,
    mod_name: Option<&str>,
) -> Result<Vec<String>> {
    ensure!(mod_id > 0, t!("backend.developer.publish.invalidMarketModId"));
    let Some(local) = super::local_mods()?.into_iter().find(|local| local.market_id == Some(mod_id)) else {
        return Ok(Vec::new());
    };
    let given = |value: Option<&'_ str>| value.filter(|value| !value.is_empty()).map(str::to_owned);
    let game_id = given(game_id).unwrap_or_else(settings::active_game_id);
    let character_name = given(character_name).unwrap_or_else(|| local.character.clone());
    let mod_name = given(mod_name).unwrap_or_else(|| local.name.clone());
    // The names may have changed since it was published.
    let mut keys = vec![
        publish_key(&local.path, &game_id, &character_name, &mod_name),
        publish_key(&local.path, &game_id, &local.character, &local.name),
    ];
    keys.dedup();
    Ok(keys)
}

/// The cover of a Mod as a `data:` address.
pub fn mod_preview(mod_folder: &Path) -> Result<Option<String>> {
    ensure!(mod_folder.exists(), t!("backend.developer.export.modFolderMissing"));
    Ok(Cover::of(mod_folder)?.map(|cover| cover.data_url()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(request: &PublishRequest) -> Vec<String> {
        let run = script_run(request, "publish.py".into(), None, Path::new("C:\\Mods\\A"));
        run.arguments.iter().map(|argument| argument.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn the_script_gets_only_the_options_that_were_filled_in() {
        let mut request = PublishRequest {
            character_name: "Amy".into(),
            mod_name: "Dress".into(),
            version: "1.0".into(),
            ..Default::default()
        };
        let folder = ["--mod-folder", "C:\\Mods\\A", "--char", "Amy", "--mod-name", "Dress", "--version"];
        assert_eq!(arguments(&request), [&folder[..], &["1.0", "--no-adult-image-host"]].concat());
        request.mode = PublishMode::RetryR2;
        request.game_version = "2.1".into();
        request.mod_id = Some(7);
        request.is_nsfw = true;
        request.use_adult_image_host = true;
        request.tag_ids = vec!["a".into(), "b".into()];
        let options = [
            "2.1", "--mode", "retry-r2", "--mod-id", "7", "--game-version", "2.1", "--nsfw", "--adult-image-host",
            "--tags", "a,b",
        ];
        assert_eq!(arguments(&request), [&folder[..], &options].concat());
    }

    #[test]
    fn a_publish_key_stays_the_one_the_server_knows() {
        let key = publish_key(Path::new("D:\\Mods\\陈千语\\Dress V1.0"), "Endfield", " 陈千语 ", "Dress V1.0");
        assert_eq!(key, "local-client:Endfield:a3268bb7cb0202d8be063aee");
        assert!(publish_key(Path::new("D:\\a"), "", "", "").starts_with("local-client:endfield:"));
    }

    #[test]
    fn script_lines_become_steps_with_links_and_metrics() {
        let message = |value: Value| step(ScriptOutput::Message(value.as_object().unwrap().clone()));
        let success = json!({ "type": "success", "message": "ok", "modId": "12", "quarkLink": "https://q/1" });
        let Some(PublishStep::Success { links, .. }) = message(success) else { panic!() };
        let mut known = PublishLinks { baidu: "https://b/1".into(), mod_id: Some(3), ..Default::default() };
        known.merge(links);
        assert_eq!((known.mod_id, known.baidu.as_str(), known.quark.as_str()), (Some(12), "https://b/1", "https://q/1"));
        assert_eq!(message(json!({ "type": "future" })), None);

        assert_eq!(PublishLinks::from_log("市场发布成功! ID = 41").mod_id, Some(41));
        assert_eq!(PublishLinks::from_log("市场 ID: 42").mod_id, Some(42));
        assert_eq!(PublishLinks::from_log("夸克： https://pan.quark.cn/s/x 完成").quark, "https://pan.quark.cn/s/x");
        let metrics = UploadMetrics::from_log("R2 45.5%  12.3 MB/27 MB 3.1 MB/s").unwrap();
        assert_eq!(
            [&metrics.percent, &metrics.transferred, &metrics.total, &metrics.speed],
            ["45.5", "12.3 MB", "27 MB", "3.1 MB/s"]
        );
        assert_eq!(UploadMetrics::from_log("R2 ready"), None);
        assert_eq!(UploadMetrics::from_log("50% 1 MB/2 MB"), None);
    }
}
