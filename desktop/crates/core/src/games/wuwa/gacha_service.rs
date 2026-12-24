//! The wish history page: consent, the saved records and fetching new ones.

use std::{
    collections::BTreeMap,
    fs, io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use super::{
    GAME_ID,
    gacha::{self, Address, FailedPool, POOL_IDS, Record, Region, Snapshot, Summary, address},
};
use crate::{
    dialogs::{self, FileFilter, PickOptions},
    games::settings,
    json_store, net,
    prelude::*,
    support::{hash::sha256, task::CancelToken},
};

/// The pool being asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GachaProgress {
    pub id: u32,
    pub current: usize,
    pub total: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GachaProgressChanged {
    pub busy: bool,
    pub progress: Option<GachaProgress>,
}

/// Sent while records are fetched, and once more when that ended.
pub static GACHA_PROGRESS: Topic<GachaProgressChanged> = Topic::new();

/// What the page shows. Only `authorized` is set before the user agreed.
#[derive(Clone, Debug, Default)]
pub struct GachaState {
    pub authorized: bool,
    pub busy: bool,
    pub progress: Option<GachaProgress>,
    pub url: String,
    /// The log the address came from.
    pub source_path: Option<PathBuf>,
    pub snapshot: Option<Arc<Snapshot>>,
    pub summary: Option<Arc<Summary>>,
    pub warning: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GachaExport {
    Url,
    Json,
    Report,
}

/// The two fixed addresses of the game's own server. Nothing the user agreed to send goes elsewhere.
fn endpoint(region: Region) -> &'static str {
    match region {
        Region::Cn => "https://gmserver-api.aki-game2.com/gacha/record/query",
        Region::Global => "https://gmserver-api.aki-game2.net/gacha/record/query",
    }
}

/// Why a pool has no records.
#[derive(Debug)]
enum Refusal {
    /// The address no longer gives access, to any pool.
    Expired,
    /// The message never holds the server's or the connection's own words, which can contain the address.
    Other(String),
}

impl Refusal {
    fn message(&self) -> String {
        match self {
            Self::Expired => t!("gacha.expired"),
            Self::Other(message) => message.clone(),
        }
    }
}

/// Asks the server of an address for the records of one pool and gives back the status and text of its answer.
type Query = dyn Fn(&Address, &Value, &CancelToken) -> Result<(u16, String)> + Send + Sync;

fn ask_server(address: &Address, request: &Value, cancel: &CancelToken) -> Result<(u16, String)> {
    const LIMIT: u64 = 32 << 20;
    let origin = address.origin();
    let call = net::post_json(endpoint(address.region), request)?
        .header("Origin", &origin)
        .header("Referer", format!("{origin}/"))
        .no_redirects()
        .timeout(Duration::from_secs(25))
        .cancel(cancel);
    let answer = call.send()?;
    let status = answer.status();
    // A redirect would take the request to another server.
    ensure!(!status.is_redirection(), "redirected");
    let mut body = Vec::new();
    if status.is_success() {
        let options = net::DownloadOptions::default().limit(LIMIT).stall(Duration::from_secs(25));
        net::save_body(answer, &mut body, &options, |_, _| {}, cancel)?;
    }
    Ok((status.as_u16(), String::from_utf8_lossy(&body).into_owned()))
}

fn read_answer(answer: Result<(u16, String)>) -> std::result::Result<Vec<Record>, Refusal> {
    let other = Refusal::Other;
    let (status, text) = answer.map_err(|error| {
        let timed_out = matches!(error_code(&error), Some(net::errors::TIMED_OUT | net::errors::STALLED));
        other(if timed_out { t!("gacha.timeout") } else { t!("gacha.requestFailed") })
    })?;
    if !(200..300).contains(&status) {
        return Err(other(t!("gacha.httpFailed", status = status)));
    }
    let answer: Value = serde_json::from_str(&text).map_err(|_| other(t!("gacha.invalidResponse")))?;
    if !answer.is_object() {
        return Err(other(t!("gacha.invalidResponse")));
    }
    let code = match &answer["code"] {
        Value::String(code) => code.clone(),
        code => code.to_string(),
    };
    if !matches!(code.as_str(), "0" | "200") && answer["message"] != "成功" {
        return Err(Refusal::Expired);
    }
    match &answer["data"] {
        Value::Null => Ok(Vec::new()),
        records => gacha::validate_records(records).map_err(|error| other(error.to_string())),
    }
}

#[derive(Default)]
struct Inner {
    loaded: bool,
    snapshot: Option<Arc<Snapshot>>,
    summary: Option<Arc<Summary>>,
    url: String,
    source_path: Option<PathBuf>,
    warning: Option<String>,
    /// Stops the request that runs.
    request: Option<CancelToken>,
    progress: Option<GachaProgress>,
}

struct Service {
    state_dir: PathBuf,
    query: Box<Query>,
    inner: Mutex<Inner>,
}

impl Service {
    fn new(state_dir: PathBuf, query: impl Fn(&Address, &Value, &CancelToken) -> Result<(u16, String)> + Send + Sync + 'static) -> Self {
        Self { state_dir, query: Box::new(query), inner: Mutex::default() }
    }

    /// The state, with the records saved last read into it.
    fn inner(&self) -> MutexGuard<'_, Inner> {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if !inner.loaded {
            inner.loaded = true;
            match self.load() {
                Ok(Some(snapshot)) => inner.set(snapshot),
                Ok(None) => {}
                Err(error) => {
                    warn!("[Gacha] saved records: {error:#}");
                    inner.warning = Some(t!("gacha.cacheReadFailed"));
                }
            }
        }
        inner
    }

    /// `latest.json` names the file of the account shown last.
    fn load(&self) -> Result<Option<Snapshot>> {
        let latest = self.state_dir.join("latest.json");
        if matches!(fs::symlink_metadata(&latest), Err(error) if error.kind() == io::ErrorKind::NotFound) {
            return Ok(None);
        }
        let pointer: Value = json_store::read(&latest)?;
        let name = pointer["file"].as_str().unwrap_or_default();
        let key = name.strip_suffix("-complete.json").or_else(|| name.strip_suffix("-partial.json")).unwrap_or_default();
        let known = key.len() == 24 && key.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        ensure!(known, "{name}");
        Snapshot::from_json(&json_store::read(&self.state_dir.join(name))?).map(Some)
    }

    fn state(&self) -> GachaState {
        self.inner().state()
    }

    fn extract(&self, sources: &[PathBuf]) -> Result<GachaState> {
        ensure!(self.inner().request.is_none(), t!("gacha.busy"));
        let mut result = Err(Error::msg(t!("gacha.missingPath")));
        for source in sources {
            result = address::extract(source);
            if result.is_ok() {
                break;
            }
        }
        let (address, file) = result?;
        let mut inner = self.inner();
        inner.url = address.url;
        inner.source_path = Some(file);
        Ok(inner.state())
    }

    /// Shows and saves records. A failed save is only a warning: the records are still there to export.
    fn keep(&self, snapshot: Snapshot) -> GachaState {
        let account = format!("{}:{}:{}", snapshot.region().id(), snapshot.server_id(), snapshot.player_id());
        // Records with gaps never replace an account's complete ones.
        let kind = if snapshot.complete { "complete" } else { "partial" };
        let name = format!("{}-{kind}.json", &sha256(account)[..24]);
        let saved = json_store::write(&self.state_dir.join(&name), &snapshot)
            .and_then(|()| json_store::write(&self.state_dir.join("latest.json"), &json!({ "file": name })));
        let mut inner = self.inner();
        inner.set(snapshot);
        inner.warning = saved.err().map(|error| {
            warn!("[Gacha] saving records: {error:#}");
            t!("gacha.cacheSaveFailed")
        });
        inner.state()
    }

    fn publish(&self, progress: Option<GachaProgress>) {
        let mut inner = self.inner();
        inner.progress = progress;
        let busy = inner.request.is_some();
        drop(inner);
        GACHA_PROGRESS.emit(GachaProgressChanged { busy, progress });
    }

    fn fetch(&self, url: &str) -> Result<GachaState> {
        let cancel = CancelToken::new();
        let address = {
            let mut inner = self.inner();
            ensure!(inner.request.is_none(), t!("gacha.busy"));
            let address = Address::parse(if url.trim().is_empty() { &inner.url } else { url })?;
            inner.url = address.url.clone();
            inner.request = Some(cancel.clone());
            address
        };
        let result = self.fetch_pools(address, &cancel);
        self.inner().request = None;
        self.publish(None);
        result?;
        Ok(self.state())
    }

    fn fetch_pools(&self, address: Address, cancel: &CancelToken) -> Result<()> {
        let mut pools: BTreeMap<u32, Vec<Record>> = BTreeMap::new();
        let mut failed: Vec<FailedPool> = Vec::new();
        for (index, id) in POOL_IDS.into_iter().enumerate() {
            cancel.check()?;
            self.publish(Some(GachaProgress { id, current: index + 1, total: POOL_IDS.len() }));
            let language = Some(address.param("lang")).filter(|language| !language.is_empty()).unwrap_or("zh-Hans");
            let request = json!({
                "playerId": address.player_id(),
                "cardPoolId": address.param("resources_id"),
                "cardPoolType": id,
                "serverId": address.server_id(),
                "languageCode": language,
                "recordId": address.param("record_id"),
            });
            let answer = read_answer((self.query)(&address, &request, cancel));
            cancel.check()?;
            match answer {
                Ok(records) => {
                    pools.insert(id, records);
                }
                Err(Refusal::Expired) => {
                    // The other pools would only refuse as well.
                    failed.extend(POOL_IDS[index..].iter().map(|id| FailedPool { id: *id, error: Refusal::Expired.message() }));
                    break;
                }
                Err(refusal) => failed.push(FailedPool { id, error: refusal.message() }),
            }
        }
        if pools.values().all(Vec::is_empty) {
            bail!(if failed.is_empty() { t!("gacha.noRecords") } else { t!("gacha.allFailed") });
        }
        self.keep(Snapshot::new(address, pools, failed));
        Ok(())
    }

    fn cancel(&self) {
        // Outside the lock: stopping can call back.
        let request = self.inner().request.clone();
        if let Some(request) = request {
            request.cancel();
        }
    }

    fn export(&self, format: GachaExport, url: &str) -> Result<String> {
        let inner = self.inner();
        if format == GachaExport::Url {
            return Ok(Address::parse(if url.trim().is_empty() { &inner.url } else { url })?.url + "\n");
        }
        let snapshot = inner.snapshot.clone();
        drop(inner);
        let Some(snapshot) = snapshot else { bail!(t!("gacha.noSnapshot")) };
        match format {
            GachaExport::Json => Ok(serde_json::to_string_pretty(&*snapshot)? + "\n"),
            _ => Ok(gacha::markdown(&snapshot)),
        }
    }
}

impl Inner {
    fn set(&mut self, snapshot: Snapshot) {
        self.url = snapshot.url.clone();
        self.summary = Some(Arc::new(gacha::summarize(&snapshot)));
        self.snapshot = Some(Arc::new(snapshot));
    }

    fn state(&self) -> GachaState {
        GachaState {
            authorized: true,
            busy: self.request.is_some(),
            progress: self.progress,
            url: self.url.clone(),
            source_path: self.source_path.clone(),
            snapshot: self.snapshot.clone(),
            summary: self.summary.clone(),
            warning: self.warning.clone(),
        }
    }
}

/// There once the user agreed, and gone with the window that asked. Nothing is read or sent without it.
static SERVICE: Mutex<Option<Arc<Service>>> = Mutex::new(None);

fn service() -> Result<Arc<Service>> {
    let service = SERVICE.lock().unwrap_or_else(PoisonError::into_inner).clone();
    service.with_context(|| t!("gacha.consentRequired"))
}

pub fn state() -> GachaState {
    service().map(|service| service.state()).unwrap_or_default()
}

pub fn authorize(accepted: bool) -> Result<GachaState> {
    ensure!(accepted, t!("gacha.consentRequired"));
    let service = {
        let mut service = SERVICE.lock().unwrap_or_else(PoisonError::into_inner);
        let new = || Arc::new(Service::new(paths::profile_dir().join("wuwa-gacha"), ask_server));
        service.get_or_insert_with(new).clone()
    };
    Ok(service.state())
}

pub fn revoke() {
    let service = SERVICE.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(service) = service {
        service.cancel();
    }
}

pub fn extract() -> Result<GachaState> {
    let service = service()?;
    let game = settings::settings_game(Some(GAME_ID))?;
    let sources = Some(game.text("gamePath")).filter(|path| !path.is_empty()).map(PathBuf::from);
    service.extract(sources.as_slice())
}

pub fn choose_folder() -> Result<Option<GachaState>> {
    let service = service()?;
    let picked = dialogs::pick_folder(&PickOptions { title: t!("gacha.chooseFolderTitle"), ..Default::default() });
    picked.map(|folder| service.extract(&[folder])).transpose()
}

fn filter(name: String, extension: &str) -> Vec<FileFilter> {
    vec![FileFilter { name, extensions: vec![extension.into()] }]
}

pub fn choose_log() -> Result<Option<GachaState>> {
    let service = service()?;
    let options =
        PickOptions { title: t!("gacha.chooseLogTitle"), filters: filter(t!("gacha.logFilter"), "log"), ..Default::default() };
    dialogs::pick_file(&options).map(|file| service.extract(&[file])).transpose()
}

pub fn fetch(url: &str) -> Result<GachaState> {
    service()?.fetch(url)
}

pub fn cancel() {
    if let Ok(service) = service() {
        service.cancel();
    }
}

pub fn import() -> Result<Option<GachaState>> {
    let service = service()?;
    ensure!(service.inner().request.is_none(), t!("gacha.busy"));
    let options = PickOptions { title: t!("gacha.import"), filters: filter("JSON".into(), "json"), ..Default::default() };
    let Some(file) = dialogs::pick_file(&options) else { return Ok(None) };
    let snapshot = (|| {
        ensure!(fs::metadata(&file)?.len() <= 32 << 20, "too large");
        Snapshot::from_json(&serde_json::from_slice(&fs::read(&file)?)?)
    })();
    let snapshot = snapshot.map_err(|_| Error::msg(t!("gacha.invalidImport")))?;
    Ok(Some(service.keep(snapshot)))
}

pub fn address(url: &str) -> Result<String> {
    Ok(service()?.export(GachaExport::Url, url)?.trim().to_owned())
}

pub fn export(format: GachaExport, url: &str) -> Result<Option<PathBuf>> {
    let contents = service()?.export(format, url)?;
    let (name, extension, kind) = match format {
        GachaExport::Url => ("wuwa_gacha_url.txt", "txt", t!("gacha.textFilter")),
        GachaExport::Json => ("wuwa_gacha_records.json", "json", "JSON".into()),
        GachaExport::Report => ("wuwa_gacha_report.md", "md", t!("gacha.reportFilter")),
    };
    let picked = dialogs::save_file(&PickOptions {
        title: t!("gacha.exportTitle"),
        default_path: Some(name.into()),
        filters: filter(kind, extension),
    });
    let Some(file) = picked else { return Ok(None) };
    let mut temporary = file.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let temporary = PathBuf::from(temporary);
    let result = fs::write(&temporary, contents).and_then(|()| fs::rename(&temporary, &file));
    let _ = fs::remove_file(&temporary);
    result.map_err(|_| Error::msg(t!("gacha.exportFailed")))?;
    Ok(Some(file))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    use super::*;
    use crate::{
        games::wuwa::gacha::{address::tests::link, tests::records},
        support::error::canceled,
    };

    fn answer(records: Value) -> Result<(u16, String)> {
        Ok((200, json!({ "code": 0, "data": records }).to_string()))
    }

    fn only_first(request: &Value) -> Result<(u16, String)> {
        answer(if request["cardPoolType"] == 1 { records() } else { json!([]) })
    }

    #[test]
    fn every_pool_is_asked_once_with_the_agreed_fields_only() {
        let folder = tempfile::tempdir().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let service = Service::new(folder.path().into(), {
            let requests = requests.clone();
            move |address, request, _| {
                requests.lock().unwrap().push((address.region, request.clone()));
                only_first(request)
            }
        });
        let state = service.fetch(&link(true, "fixture-token")).unwrap();
        let summary = state.summary.unwrap();
        assert!(!state.busy && state.progress.is_none() && state.snapshot.unwrap().complete);
        assert_eq!((summary.total, summary.pools.len()), (10, 1));
        let requests = requests.lock().unwrap();
        assert_eq!(requests.iter().map(|(_, request)| request["cardPoolType"].as_u64().unwrap() as u32).collect::<Vec<_>>(), POOL_IDS);
        assert!(endpoint(requests[0].0).ends_with(".net/gacha/record/query"));
        let expected = json!({ "playerId": "100000001", "cardPoolId": "fixture-pool", "cardPoolType": 1,
            "serverId": "fixture-server", "languageCode": "zh-Hans", "recordId": "fixture-token" });
        assert_eq!(requests[0].1, expected);
        let next = Service::new(folder.path().into(), |_, _, _| bail!("not asked"));
        assert_eq!(*next.state().summary.unwrap(), *summary);
        let exported: Value = serde_json::from_str(&next.export(GachaExport::Json, "").unwrap()).unwrap();
        assert_eq!((&exported["url"], &exported["pools"]["1"]), (&json!(link(true, "fixture-token")), &records()));
    }

    #[test]
    fn gaps_and_refusals_keep_complete_records_and_name_no_credentials() {
        let folder = tempfile::tempdir().unwrap();
        let (mode, calls) = (Arc::new(Mutex::new("")), Arc::new(AtomicUsize::new(0)));
        let service = Service::new(folder.path().into(), {
            let (mode, calls) = (mode.clone(), calls.clone());
            move |_, request, _| {
                calls.fetch_add(1, SeqCst);
                match *mode.lock().unwrap() {
                    "expired" => Ok((200, json!({ "code": -1, "message": link(false, "fixture-token") }).to_string())),
                    "gap" if request["cardPoolType"] == 2 => bail!("no answer from {}", link(false, "fixture-token")),
                    "empty" => answer(json!([])),
                    "broken" => Ok((500, String::new())),
                    _ => only_first(request),
                }
            }
        });
        service.fetch(&link(false, "fixture-token")).unwrap();
        let complete = fs::read_dir(folder.path()).unwrap().map(|entry| entry.unwrap().path());
        let complete = complete.into_iter().find(|file| file.to_string_lossy().ends_with("-complete.json")).unwrap();
        let original = fs::read(&complete).unwrap();
        *mode.lock().unwrap() = "gap";
        let snapshot = service.fetch("").unwrap().snapshot.unwrap();
        assert!(!snapshot.complete);
        assert_eq!(snapshot.failed_pools, [FailedPool { id: 2, error: t!("gacha.requestFailed") }]);
        let partial = service.export(GachaExport::Json, "").unwrap();
        for (next, asked, message) in
            [("expired", 1, t!("gacha.allFailed")), ("empty", 11, t!("gacha.noRecords")), ("broken", 11, t!("gacha.allFailed"))]
        {
            *mode.lock().unwrap() = next;
            calls.store(0, SeqCst);
            assert_eq!(service.fetch("").unwrap_err().to_string(), message);
            assert_eq!(calls.load(SeqCst), asked);
            assert_eq!(service.export(GachaExport::Json, "").unwrap(), partial);
        }
        assert_eq!(fs::read(&complete).unwrap(), original);
    }

    #[test]
    fn a_stopped_request_leaves_the_records_and_a_second_one_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let (started, waiting) = std::sync::mpsc::channel();
        let started = Mutex::new(started);
        let service = Arc::new(Service::new(folder.path().into(), move |_, _, cancel| {
            started.lock().unwrap().send(()).unwrap();
            cancel.sleep(Duration::from_secs(20));
            Err(canceled())
        }));
        let value = json!({ "url": link(false, "x"), "pools": { "1": records() } });
        service.keep(Snapshot::from_json(&value).unwrap());
        let before = service.export(GachaExport::Json, "").unwrap();
        let request = std::thread::spawn({
            let service = service.clone();
            move || service.fetch("")
        });
        waiting.recv().unwrap();
        assert!(service.state().busy);
        assert_eq!(service.fetch("").unwrap_err().to_string(), t!("gacha.busy"));
        service.cancel();
        assert!(is_canceled(&request.join().unwrap().unwrap_err()));
        assert!(!service.state().busy);
        assert_eq!(service.export(GachaExport::Json, "").unwrap(), before);
    }

    #[test]
    fn a_damaged_file_is_reported_and_left_as_it_is() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("latest.json"), "corrupt").unwrap();
        let service = Service::new(folder.path().into(), |_, _, _| bail!("not asked"));
        let state = service.state();
        assert_eq!((state.warning, state.snapshot.is_none()), (Some(t!("gacha.cacheReadFailed")), true));
        assert_eq!(service.export(GachaExport::Report, "").unwrap_err().to_string(), t!("gacha.noSnapshot"));
        assert_eq!(fs::read(folder.path().join("latest.json")).unwrap(), b"corrupt");
    }
}
