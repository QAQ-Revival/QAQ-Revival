//! Unpacking and installing what the review of an import lists.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use super::{
    ALL_CHARACTERS, INTEGRATED_NAME, ImportItem, ImportMode, ImportRequest, ImportResult, InstalledMod, PreparedImport,
    PreparedStatus, appearance_target, batch_scan,
    folder::Folder,
    integrated::{self, IntegratedOptions},
    local::{self, LocalImport},
    shared_namespaces,
    stage::{self, CopyOptions, PublishOptions, Stage},
    target::{self, ImportTarget},
};
use crate::{
    archives::{
        disguised,
        extract::{self, ExtractOptions, PASSWORD_REQUIRED, Purpose, extension},
        hints,
        program::Failure,
        temp,
    },
    characters::directories,
    desktop::notifications::{self, ModsChanged},
    games::{arknights, definitions::ARKNIGHTS, pak, settings},
    install::{managed, paths::InstallContentType},
    mods::{appearance, conflicts, source_links, store},
    prelude::*,
    support::{
        logger::{self, Area, Level},
        operation_log,
    },
    system::{self, windows::describe_file_error},
};

/// The analysis of one item goes on.
pub static PREPARE_PROGRESS: Topic<PrepareProgress> = Topic::new();
/// The install goes on.
pub static INSTALL_PROGRESS: Topic<InstallProgress> = Topic::new();

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PrepareStatus {
    #[default]
    Pending,
    Running,
    Done,
    Skipped,
    Error,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrepareProgress {
    /// The position of the item in the review.
    pub index: usize,
    pub total: usize,
    pub status: PrepareStatus,
    pub message: String,
    pub current_bytes: u64,
    /// 0 while the amount of work is not known.
    pub total_bytes: u64,
    /// The Mod's own name, once it is known.
    pub name: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InstallProgress {
    pub current: usize,
    pub total: usize,
    pub mod_name: String,
    /// How much of the Mod being copied is there, 0 of 0 while nothing is copied.
    pub copied_bytes: u64,
    pub total_bytes: u64,
    /// Set when an item is finished.
    pub success: Option<bool>,
}

/// An archive only its password opens.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PasswordQuestion {
    /// The position of the item in the review.
    pub index: usize,
    pub name: String,
    /// The last password did not fit.
    pub wrong: bool,
}

/// The password an archive was opened with, as the store keeps it for the Mods it became.
#[derive(Clone, Serialize)]
struct Unlocked {
    file: PathBuf,
    password: String,
}

/// The unpacked archives of the open reviews, by folder. Only these are ever removed again.
static PREPARED: Mutex<BTreeMap<PathBuf, (Instant, Option<Unlocked>)>> = Mutex::new(BTreeMap::new());
/// A password is forgotten when its review stays open longer than this.
const REMEMBERED: Duration = Duration::from_secs(60 * 60);

fn prepared() -> std::sync::MutexGuard<'static, BTreeMap<PathBuf, (Instant, Option<Unlocked>)>> {
    PREPARED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Unpacks an archive, trying the passwords its author left. Returns the one that fit.
fn unpack_archive(
    file: &Path,
    folder: &Path,
    password: Option<&str>,
    cancel: &task::CancelToken,
) -> Result<Option<Unlocked>> {
    let attempt = |password: Option<&str>| {
        let password = password.map(str::to_owned);
        let options = ExtractOptions { purpose: Purpose::Batch, password, cancel: cancel.clone(), flatten: true };
        extract::extract(file, folder, &options)
    };
    let locked = |error: &Error| error_code(error) == Some(PASSWORD_REQUIRED);
    let mut used = password.map(str::to_owned);
    if let Err(error) = attempt(password) {
        if password.is_some() || !locked(&error) {
            return Err(error);
        }
        for hint in hints::supplied(file).unwrap_or_default() {
            // Nothing of a failed attempt may be left among the files.
            let _ = fs::remove_dir_all(folder);
            match attempt(Some(&hint)) {
                Ok(()) => {
                    used = Some(hint);
                    break;
                }
                Err(error) if locked(&error) => {}
                Err(error) => return Err(error),
            }
        }
        if used.is_none() {
            return Err(error);
        }
    }
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let supplied = if password.is_some() { "manual" } else { "hint" };
    logger::event(
        Area::Import,
        Level::Info,
        format!("{} · {name}", t!("settings.logs.unlock")),
        json!({ "file": file, "folder": folder, "password": used, "supplied": used.is_some().then_some(supplied) }),
    );
    Ok(used.map(|password| Unlocked { file: file.into(), password }))
}

/// The analysis of one item.
struct Analysis<'a> {
    index: usize,
    total: usize,
    item: &'a ImportItem,
    password: Option<&'a str>,
    cancel: &'a task::CancelToken,
}

impl Analysis<'_> {
    fn report(&self, progress: PrepareProgress) {
        PREPARE_PROGRESS.emit(PrepareProgress { index: self.index, total: self.total, ..progress });
    }

    fn running(&self, message: String) {
        self.report(PrepareProgress { status: PrepareStatus::Running, message, ..Default::default() });
    }

    fn run(&self) -> PreparedImport {
        let result = self.prepare().unwrap_or_else(|error| self.failed(&error));
        self.report(PrepareProgress {
            status: match result.status {
                PreparedStatus::Ready => PrepareStatus::Done,
                PreparedStatus::Skipped => PrepareStatus::Skipped,
                _ => PrepareStatus::Error,
            },
            name: result.name.clone(),
            error: result.error.clone(),
            ..Default::default()
        });
        result
    }

    fn outcome(&self, status: PreparedStatus, error: Option<String>) -> PreparedImport {
        PreparedImport { source: self.item.path.clone(), name: self.item.name.clone(), status, error, ..Default::default() }
    }

    fn failed(&self, error: &Error) -> PreparedImport {
        if is_canceled(error) {
            return self.outcome(PreparedStatus::Skipped, Some(error.to_string()));
        }
        let locked = error_code(error) == Some(PASSWORD_REQUIRED);
        let message = format!("{error:#}");
        let title = if locked && self.password.is_some() { t!("settings.logs.wrong") } else { message.clone() };
        logger::event(
            Area::Import,
            if locked { Level::Warn } else { Level::Error },
            format!("{title} · {}", self.item.name),
            json!({
                "path": self.item.path, "error": message,
                "output": error.downcast_ref::<Failure>().map(|failure| failure.output.as_str()),
            }),
        );
        self.outcome(if locked { PreparedStatus::NeedsPassword } else { PreparedStatus::Failed }, Some(message))
    }

    fn prepare(&self) -> Result<PreparedImport> {
        let item = self.item;
        let source = item.path.as_path();
        let data = fs::metadata(source).with_context(|| source.display().to_string())?;
        if let Some(chosen) = item.managed.as_ref().filter(|chosen| chosen.content_type != InstallContentType::Mod) {
            let target = managed::describe_target(chosen.content_type, &chosen.game_id, &chosen.importer);
            let target = managed::ManagedTarget { suggested: chosen.suggested, ..target };
            return Ok(PreparedImport { managed: Some(target), ..self.outcome(PreparedStatus::Ready, None) });
        }
        if data.is_dir() {
            // A folder is installed from where it is.
            return Ok(self.describe(&Folder::new(source), None));
        }
        if batch_scan::is_large_archive(source) {
            return Ok(self.outcome(PreparedStatus::TooLarge, Some(batch_scan::large_archive_message(source))));
        }
        let folder = temp::root_near(source, &format!(".qaqm-batch-{}", uuid::Uuid::new_v4()))?;
        let unpacked = self.unpack(source, &folder).and_then(|unpacked| {
            system::files::assert_has_files(&folder, "Batch decrypt")?;
            Ok(unpacked)
        });
        let Unpacked { name, unlocked } = match unpacked {
            Ok(Some(unpacked)) => unpacked,
            other => {
                let _ = fs::remove_dir_all(&folder);
                other?;
                return Ok(self.outcome(PreparedStatus::Skipped, None));
            }
        };
        let contents = Folder::new(&folder);
        let own_name = match (name, contents.folders(), contents.files()) {
            (Some(name), ..) => name,
            (None, [only], []) => only.name(),
            _ => item.name.clone(),
        };
        let described = self.describe(&contents, Some(own_name));
        prepared().insert(folder.clone(), (Instant::now(), unlocked));
        Ok(PreparedImport { prepared: Some(folder), ..described })
    }

    /// Nothing for a video that is only a video.
    fn unpack(&self, source: &Path, folder: &Path) -> Result<Option<Unpacked>> {
        let kind = extension(source);
        if self.item.disguised.unwrap_or_else(|| disguised::is_disguised(source)) {
            self.running(t!("backend.imports.batch.preparingVideoDecryption"));
            let name = disguised::extract(source, folder, self.cancel, &|progress| {
                self.report(PrepareProgress {
                    status: PrepareStatus::Running,
                    message: progress.message,
                    current_bytes: progress.current_bytes,
                    total_bytes: progress.total_bytes,
                    ..Default::default()
                });
            })?;
            return Ok(Some(Unpacked { name, unlocked: None }));
        }
        match kind.as_str() {
            "mp4" => {
                info!("{} is an ordinary video", source.display());
                return Ok(None);
            }
            "zip" => self.running(t!("backend.imports.batch.extractingZip")),
            "rar" | "7z" | "exe" => self.running(t!("backend.imports.batch.extractingArchive")),
            _ if settings::active_game_id() == ARKNIGHTS && local::is_bundle(source) => {
                fs::copy(source, folder.join(source.file_name().unwrap_or_default()))?;
                return Ok(Some(Unpacked { name: None, unlocked: None }));
            }
            _ => bail!(t!("backend.imports.batch.unsupportedFormat")),
        }
        let unlocked = unpack_archive(source, folder, self.password, self.cancel)?;
        Ok(Some(Unpacked { name: None, unlocked }))
    }

    /// Whether the contents are a pack, several Mods or one.
    fn describe(&self, folder: &Folder, name: Option<String>) -> PreparedImport {
        let item = self.item;
        let forced = item.mode == ImportMode::Integrated;
        let package = integrated::inspect_folder(folder, &settings::active_game_id());
        let candidate = forced || item.integrated.is_some() || package.is_some();
        let ambiguous = item.integrated_ambiguous
            || package.as_ref().is_some_and(|package| batch_scan::is_ambiguous(folder, &package.mods_folder));
        PreparedImport {
            name: name.unwrap_or_else(|| item.name.clone()),
            integrated: candidate.then(|| package.map(|package| package.counts).unwrap_or_default()),
            integrated_ambiguous: !forced && ambiguous,
            multi_mods: if candidate { Vec::new() } else { batch_scan::multi_mods(folder) },
            ..self.outcome(PreparedStatus::Ready, None)
        }
    }
}

struct Unpacked {
    /// The name a disguised Mod has inside.
    name: Option<String>,
    unlocked: Option<Unlocked>,
}

/// How the log counts a list of outcomes.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Counted {
    results: Vec<CountedResult>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CountedResult {
    success: bool,
    needs_password: bool,
}

/// The analysis of a review: unpacks every archive, then asks once for all missing passwords.
pub struct Preparation {
    items: Vec<ImportItem>,
    results: Vec<PreparedImport>,
    /// What the next run works on, with the passwords to try.
    open: Vec<(usize, Option<String>)>,
    cancel: task::CancelToken,
}

impl Preparation {
    pub fn new(items: Vec<ImportItem>) -> Self {
        let open = (0..items.len()).map(|index| (index, None)).collect();
        Self { results: vec![PreparedImport::default(); items.len()], items, open, cancel: Default::default() }
    }

    /// Stops [`run`](Self::run) at once, from any thread. What was unpacked so far is removed.
    pub fn cancel_token(&self) -> task::CancelToken {
        self.cancel.clone()
    }

    /// Works on everything still open and returns the archives that need a password. Nothing left
    /// to ask means it is finished. Progress goes to [`PREPARE_PROGRESS`].
    pub fn run(&mut self) -> Vec<PasswordQuestion> {
        let cancel = self.cancel.clone();
        self.run_with(|index, total, item, password| Analysis { index, total, item, password, cancel: &cancel }.run())
    }

    fn run_with(
        &mut self,
        mut analyse: impl FnMut(usize, usize, &ImportItem, Option<&str>) -> PreparedImport,
    ) -> Vec<PasswordQuestion> {
        let round = std::mem::take(&mut self.open);
        if round.is_empty() {
            return Vec::new();
        }
        let total = self.items.len();
        let paths: Vec<_> = round.iter().map(|(index, _)| &self.items[*index].path).collect();
        // The log counts the outcomes; a round itself cannot fail.
        let _ = operation_log::observe("batch:decrypt-all", &json!({ "paths": paths }), || {
            for (index, password) in round.iter().take_while(|_| !self.cancel.is_canceled()) {
                self.results[*index] = analyse(*index, total, &self.items[*index], password.as_deref());
            }
            let results = round.iter().map(|(index, _)| self.results[*index].status).map(|status| CountedResult {
                success: status == PreparedStatus::Ready,
                needs_password: status == PreparedStatus::NeedsPassword,
            });
            Ok(Counted { results: results.collect() })
        });
        if self.cancel.is_canceled() {
            self.discard();
            return Vec::new();
        }
        let locked = round.iter().filter(|(index, _)| self.results[*index].status == PreparedStatus::NeedsPassword);
        locked
            .map(|(index, password)| PasswordQuestion {
                index: *index,
                name: self.items[*index].planned().into_iter().map(|item| item.display_path).next().unwrap_or_default(),
                wrong: password.is_some(),
            })
            .collect()
    }

    /// How many items are ready to install.
    pub fn ready(&self) -> usize {
        self.results.iter().zip(&self.items).filter(|(result, item)| {
            result.source == item.path && result.status == PreparedStatus::Ready
        }).count()
    }

    /// Passwords by index. The archives without one are left out of the import. Call
    /// [`run`](Self::run) again afterwards.
    pub fn answer(&mut self, mut passwords: BTreeMap<usize, String>) {
        for (index, result) in self.results.iter_mut().enumerate() {
            if result.status != PreparedStatus::NeedsPassword {
                continue;
            }
            if let Some(password) = passwords.remove(&index).filter(|password| !password.is_empty()) {
                self.open.push((index, Some(password)));
                continue;
            }
            result.status = PreparedStatus::Skipped;
            result.error = Some(t!("characters.import.passwordSkipped"));
            let name = result.source.file_name().unwrap_or_default().to_string_lossy();
            let title = format!("{} · {name}", t!("settings.logs.skipped"));
            logger::event(Area::Import, Level::Warn, title, json!({ "file": result.source }));
        }
    }

    /// One result per item, in order. After a stop nothing is ready.
    pub fn finish(mut self) -> Vec<PreparedImport> {
        std::mem::take(&mut self.results)
    }

    /// Removes what was unpacked and leaves every item out.
    fn discard(&mut self) {
        let folders: Vec<_> = self.results.iter_mut().filter_map(|result| result.prepared.take()).collect();
        discard(&folders);
        for (result, item) in self.results.iter_mut().zip(&self.items) {
            *result = PreparedImport {
                source: item.path.clone(),
                name: item.name.clone(),
                status: PreparedStatus::Skipped,
                ..Default::default()
            };
        }
    }
}

/// A review that is closed before [`Preparation::finish`] leaves nothing behind.
impl Drop for Preparation {
    fn drop(&mut self) {
        let folders: Vec<_> = self.results.iter_mut().filter_map(|result| result.prepared.take()).collect();
        discard(&folders);
    }
}

/// For each Mod whose name its character has already, the free name it can have instead. Two of the
/// requests never get the same one. Creates nothing.
pub fn taken_names(requests: &[ImportRequest]) -> Vec<Option<String>> {
    let game_id = settings::active_game_id();
    let mut promised = HashSet::new();
    let mut free_name = |request: &ImportRequest| -> Result<Option<String>> {
        let route = target::resolve(&game_id, &request.loader)?;
        let Some(folder) = route.preview_folder(&request.character_name)? else { return Ok(None) };
        let wanted = if request.mod_name.is_empty() { "Mod" } else { &request.mod_name };
        let wanted = local::clean_name(wanted, &game_id)?;
        let key = |path: &Path| path.to_string_lossy().to_lowercase();
        let found = local::available_name_beside(&folder, &wanted, |path| promised.contains(&key(path)))?;
        promised.insert(key(&found.path));
        Ok(found.duplicate_of.map(|_| found.name))
    };
    // Packs and folders with several Mods name theirs themselves, and so does Arknights.
    let has_name = |request: &ImportRequest| request.mode == ImportMode::Single && game_id != ARKNIGHTS;
    requests.iter().map(|request| has_name(request).then(|| free_name(request).ok().flatten()).flatten()).collect()
}

/// Removes unpacked archives of a review that was closed without installing.
pub fn discard(folders: &[PathBuf]) {
    for folder in folders {
        // Removed only when an analysis made it.
        if prepared().remove(folder).is_some() {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

/// Counts the steps of a whole batch. An item can turn out to be longer than expected.
struct Progress {
    steps: Vec<usize>,
    finished: usize,
    index: usize,
}

impl Progress {
    fn new(requests: &[ImportRequest]) -> Self {
        Self { steps: requests.iter().map(|request| request.steps.max(1)).collect(), finished: 0, index: 0 }
    }

    fn report(&mut self, current: usize, total: usize, progress: InstallProgress) {
        if let Some(steps) = self.steps.get_mut(self.index) {
            *steps = total.max(*steps);
        }
        let all = self.steps.iter().sum::<usize>().max(1);
        INSTALL_PROGRESS.emit(InstallProgress { current: (self.finished + current).min(all), total: all, ..progress });
    }

    fn complete(&mut self, name: &str, success: bool, total: usize) {
        self.report(0, total, InstallProgress { mod_name: name.into(), ..Default::default() });
        let steps = self.steps.get(self.index).copied().unwrap_or(1);
        self.finished += steps;
        self.index += 1;
        self.report(0, 0, InstallProgress { mod_name: name.into(), success: Some(success), ..Default::default() });
    }
}

/// The Mods installed from one folder into one library, to find what they share.
struct Collection {
    root: PathBuf,
    loader: String,
    members: Vec<Member>,
}

struct Member {
    folder: PathBuf,
    character: String,
    request: usize,
}

/// Where a request reads from: the unpacked archive, or the source itself.
fn origin(request: &ImportRequest) -> &Path {
    request.prepared.as_deref().filter(|folder| folder.exists()).unwrap_or(&request.source)
}

struct Batch {
    game_id: String,
    requests: Vec<ImportRequest>,
    results: Vec<ImportResult>,
    /// New Mods of the current loader.
    installed: Vec<PathBuf>,
    collections: Vec<Collection>,
    cancel: task::CancelToken,
}

/// Which collection a request belongs to. Nothing when it is not part of one.
fn collection_key(request: &ImportRequest) -> Option<(String, String)> {
    let root = request.plan_root.as_deref().filter(|root| request.prepared.is_none() && !root.as_os_str().is_empty())?;
    Some((paths::comparable(root), request.loader.clone()))
}

/// The install of a review.
pub struct Installation {
    requests: Vec<ImportRequest>,
    cancel: task::CancelToken,
}

impl Installation {
    pub fn new(requests: Vec<ImportRequest>) -> Self {
        Self { requests, cancel: Default::default() }
    }

    /// Stops [`run`](Self::run), from any thread. The Mod being copied is not installed, nor is
    /// anything after it; Mods that are finished stay.
    pub fn cancel_token(&self) -> task::CancelToken {
        self.cancel.clone()
    }

    /// Installs the requests one after another and returns their outcomes, and after them the
    /// shared scripts that had to be installed for the split folders. A failure does not stop
    /// the others.
    pub fn run(self) -> Vec<ImportResult> {
        let mut batch = Batch {
            game_id: settings::active_game_id(),
            results: Vec::new(),
            installed: Vec::new(),
            collections: Vec::new(),
            requests: self.requests,
            cancel: self.cancel,
        };
        let sources: Vec<_> = batch.requests.iter().map(|request| &request.source).collect();
        let input = json!({ "paths": sources });
        let _ = operation_log::observe("batch:add-mods", &input, || {
            batch.run();
            let counted = |result: &ImportResult| CountedResult { success: result.success, needs_password: false };
            Ok(Counted { results: batch.results.iter().map(counted).collect() })
        });
        batch.results
    }
}

impl Batch {
    fn run(&mut self) {
        let refused = self.refused_collections();
        let mut progress = Progress::new(&self.requests);
        for index in 0..self.requests.len() {
            let request = self.requests[index].clone();
            let refusal = collection_key(&request).and_then(|key| refused.get(&key));
            let result = match refusal {
                Some(reason) => Err(Error::msg(reason.clone())),
                None => self.cancel.check().and_then(|()| self.install_one(index, &request, &mut progress)),
            };
            let result = result.unwrap_or_else(|error| {
                let error = describe_file_error(error, Some(&request.source), "batch-add-mod");
                ImportResult { error: Some(format!("{error:#}")), ..self.unfinished(&request) }
            });
            let steps = if result.success { result.mod_count } else { 0 };
            progress.complete(&result.mod_name, result.success, steps);
            self.close_request(&request, &result);
            self.results.push(result);
        }
        self.install_shared_scripts();
        local::prepare_loader(&self.game_id, &self.installed);
        if self.results.iter().any(|result| result.success) {
            notifications::notify_character_list_changed(ModsChanged::of(&self.game_id, ALL_CHARACTERS));
        }
    }

    /// The outcome of a request before anything is installed for it.
    fn unfinished(&self, request: &ImportRequest) -> ImportResult {
        let integrated = request.mode == ImportMode::Integrated;
        ImportResult {
            mod_name: match request.mod_name.trim() {
                "" if integrated => INTEGRATED_NAME.into(),
                name => name.into(),
            },
            character_name: if integrated { ALL_CHARACTERS.into() } else { request.character_name.trim().into() },
            ..Default::default()
        }
    }

    /// A folder split into Mods arrives as several requests. When one of them cannot go to the
    /// chosen loader, none of them is installed.
    fn refused_collections(&self) -> HashMap<(String, String), String> {
        let mut refused = HashMap::new();
        for request in &self.requests {
            let (Some(key), Some(root)) = (collection_key(request), &request.plan_root) else { continue };
            if paths::same(root, &request.source) {
                continue;
            }
            let check = || -> Result<()> {
                let route = target::resolve(&self.game_id, &request.loader)?;
                shared_namespaces::assert_separate_entry(root, &request.source, &route.id)?;
                if request.mode == ImportMode::Single {
                    route.check_members([request.source.as_path()])?;
                }
                Ok(())
            };
            if let Err(error) = check() {
                refused.insert(key, format!("{error:#}"));
            }
        }
        refused
    }

    /// Remembers a Mod taken out of a folder that others came from too.
    fn note_member(&mut self, index: usize, folder: &Path, character: &str, route: &ImportTarget) {
        let request = &self.requests[index];
        let (Some(_), Some(root)) = (collection_key(request), &request.plan_root) else { return };
        if !paths::is_inside(folder, root) || paths::same(folder, root) {
            return;
        }
        let member = Member { folder: paths::resolve(folder), character: character.into(), request: index };
        let known = self.collections.iter_mut().find(|known| paths::same(&known.root, root) && known.loader == route.id);
        match known {
            Some(collection) => collection.members.push(member),
            None => self.collections.push(Collection {
                root: paths::resolve(root),
                loader: route.id.clone(),
                members: vec![member],
            }),
        }
    }

    fn install_one(&mut self, index: usize, request: &ImportRequest, progress: &mut Progress) -> Result<ImportResult> {
        let game_id = self.game_id.clone();
        let mut result = self.unfinished(request);
        progress.report(0, 0, InstallProgress { mod_name: result.mod_name.clone(), ..Default::default() });
        if request.mode == ImportMode::Integrated {
            return self.install_pack(request, result, progress);
        }
        let route = target::resolve(&game_id, &request.loader)?;
        let character = directories::preview_install_target(&request.character_name, &game_id)?.character_name;
        result.character_name.clone_from(&character);
        let name = if result.mod_name.is_empty() { "Mod" } else { &result.mod_name };
        result.mod_name = local::clean_name(name, &game_id)?;
        if request.mode == ImportMode::Multiple {
            return self.install_several(index, request, &route, result, progress);
        }
        if game_id == ARKNIGHTS {
            return local::import(&LocalImport {
                character_name: character,
                source: origin(request).into(),
                mod_name: result.mod_name,
                loader: request.loader.clone(),
                game_id,
                appearance_section_id: request.appearance_section_id.clone(),
                character_skin_id: request.character_skin_id.clone(),
                cancel: self.cancel.clone(),
                disguised: request.disguised.filter(|_| request.prepared.is_none()),
                ..Default::default()
            });
        }
        self.install_single(index, request, &route, result, progress)
    }

    fn install_pack(
        &mut self,
        request: &ImportRequest,
        result: ImportResult,
        progress: &mut Progress,
    ) -> Result<ImportResult> {
        let options = IntegratedOptions {
            game_id: self.game_id.clone(),
            loader: request.loader.clone(),
            character_name: request.character_name.trim().into(),
            appearance: appearance_target(&request.appearance_section_id, &request.character_skin_id),
            cancel: self.cancel.clone(),
        };
        let progress = std::cell::RefCell::new(progress);
        let installed = integrated::install(origin(request), &options, &|step| {
            let report = InstallProgress { mod_name: step.mod_name, ..Default::default() };
            progress.borrow_mut().report(step.current, step.total, report);
        })?;
        let Some(installed) = installed else { bail!(t!("backend.imports.batch.integratedStructureMissing")) };
        self.installed.extend(installed.primary_mod_dirs.iter().cloned());
        Ok(ImportResult { mod_name: result.mod_name, ..installed })
    }

    fn install_several(
        &mut self,
        index: usize,
        request: &ImportRequest,
        route: &ImportTarget,
        result: ImportResult,
        progress: &mut Progress,
    ) -> Result<ImportResult> {
        let game_id = route.game_id.as_str();
        let source = origin(request);
        let (character, folder) = route.character(&request.character_name)?;
        let folder = folder.filter(|_| source.is_dir());
        let Some(folder) = folder else { bail!(t!("backend.imports.batch.multipleModSourceNotFound")) };
        let name = result.mod_name.clone();
        let mut copied = |copy: stage::CopyProgress| {
            progress.report(0, 0, InstallProgress {
                mod_name: name.clone(),
                copied_bytes: copy.copied,
                total_bytes: copy.total,
                ..Default::default()
            });
        };
        let mut copy = CopyOptions { progress: Some(&mut copied), cancel: self.cancel.clone() };
        let incoming = local::install_multiple(source, &folder, route, &character, &mut copy)?;
        let mut result = ImportResult { success: true, multiple_mods: true, character_name: character, ..result };
        for (folder, mut entry) in incoming {
            if entry.framework.as_deref().is_none_or(|framework| framework == route.id && !route.companion) {
                self.note_member(index, &folder, &result.character_name, route);
            }
            if entry.framework.is_some() {
                result.installed_mods.push(entry);
                continue;
            }
            entry.appearance_section_id = Some(self.assign_appearance(request, &entry)?);
            if game_id == ARKNIGHTS {
                let imported = arknights::service::prepare_imported_mod(&entry.target_path, true)?;
                result.skipped_versions.extend(imported.skipped);
                let names = arknights::service::describe_versions(&imported.installed);
                result.unavailable_versions.extend(arknights::service::describe_versions(&imported.unavailable));
                result.versions.extend(names.iter().cloned());
                for (target_path, name) in imported.installed.into_iter().zip(names) {
                    self.installed.push(target_path.clone());
                    let (character_name, mod_name) = (name.character_name, name.mod_name);
                    result.installed_mods.push(InstalledMod { target_path, character_name, mod_name, ..entry.clone() });
                }
            } else {
                self.installed.push(entry.target_path.clone());
                result.installed_mods.push(entry);
            }
            conflicts::clear_conflict_cache(Some(&result.character_name), game_id);
        }
        let adopted = result.installed_mods.first().filter(|_| result.installed_mods.iter().all(|entry| entry.framework.is_some()));
        result.mod_mode =
            adopted.and_then(|entry| entry.framework.clone()).unwrap_or_else(|| local::mod_mode(game_id));
        result.skipped = game_id == ARKNIGHTS && result.installed_mods.is_empty();
        result.mod_count = result.installed_mods.len();
        result.installed_mod_dirs = result.installed_mods.iter().map(|entry| entry.target_path.clone()).collect();
        Ok(result)
    }

    fn assign_appearance(&self, request: &ImportRequest, entry: &InstalledMod) -> Result<String> {
        let requested = appearance_target(&request.appearance_section_id, &request.character_skin_id);
        let assigned = appearance::assign_installed_mod(&appearance::InstalledMod {
            game_id: &self.game_id,
            character_name: &entry.character_name,
            mod_name: &entry.mod_name,
            mod_dir: &entry.target_path,
            requested: Some(&requested),
            source: if requested.is_empty() { "name-match" } else { "explicit-batch" },
            ignore_stored: false,
        })?;
        Ok(assigned.section_id)
    }

    fn install_single(
        &mut self,
        index: usize,
        request: &ImportRequest,
        route: &ImportTarget,
        result: ImportResult,
        progress: &mut Progress,
    ) -> Result<ImportResult> {
        let game_id = route.game_id.as_str();
        let (character, folder) = route.character(&request.character_name)?;
        let Some(folder) = folder else { bail!(t!("backend.imports.batch.modsDirectoryUnresolved")) };
        let mut name = result.mod_name.clone();
        // Another library is not on screen, so a taken name there gets a number.
        if route.other {
            name = local::available_name(&folder, &name)?.name;
        }
        ensure!(!stage::exists(&folder, &name), t!("backend.imports.batch.modAlreadyExists"));
        let destination = folder.join(&name);
        let stage = Stage::create(&route.root)?;
        let payload = stage.payload();
        let mut copied = |copy: stage::CopyProgress| {
            progress.report(0, 0, InstallProgress {
                mod_name: name.clone(),
                copied_bytes: copy.copied,
                total_bytes: copy.total,
                ..Default::default()
            });
        };
        let mut copy = CopyOptions { progress: Some(&mut copied), cancel: self.cancel.clone() };
        local::unpack(origin(request), &payload, game_id, request.disguised, &mut copy)?;
        system::files::assert_has_files(&payload, "Mod import")?;
        pak::assert_packages(game_id, &payload)?;
        let publish = PublishOptions { game_id, character_name: &character, loader: &route.loader };
        let result = ImportResult { success: true, mod_count: 1, character_name: character.clone(), ..result };
        if let Some(adopted) = stage::publish(&payload, &destination, publish)? {
            if adopted.framework == route.id && !route.companion {
                self.note_member(index, &request.source, &character, route);
            }
            return Ok(ImportResult {
                mod_mode: adopted.framework.clone(),
                framework: Some(adopted.framework),
                mod_name: adopted.mod_name,
                target_path: Some(adopted.target_path),
                ..result
            });
        }
        conflicts::clear_conflict_cache(Some(&character), game_id);
        self.installed.push(destination.clone());
        self.note_member(index, &request.source, &character, route);
        let entry = InstalledMod {
            character_name: character,
            mod_name: name.clone(),
            target_path: destination.clone(),
            ..Default::default()
        };
        Ok(ImportResult {
            appearance_section_id: Some(self.assign_appearance(request, &entry)?),
            mod_mode: local::mod_mode(game_id),
            mod_name: name,
            target_path: Some(destination),
            ..result
        })
    }

    /// Logs a request, keeps what is known about its archive and removes the unpacked copy.
    fn close_request(&self, request: &ImportRequest, result: &ImportResult) {
        let single = result.target_path.as_slice();
        let folders = if result.installed_mod_dirs.is_empty() { single } else { &result.installed_mod_dirs };
        let level = match result.success {
            false => Level::Error,
            true if folders.is_empty() => Level::Warn,
            true => Level::Info,
        };
        logger::event(
            Area::Import,
            level,
            format!("{} / {}", result.character_name, result.mod_name),
            json!({
                "game": self.game_id, "original": request.source, "destinations": folders,
                "results": [{
                    "success": result.success, "modName": result.mod_name, "skipped": result.skipped,
                    "error": result.error, "targetPath": result.target_path,
                }],
            }),
        );
        if let Some(folder) = &request.prepared {
            let known = prepared().remove(folder);
            if let Some((since, unlocked)) = known {
                let unlocked = unlocked.filter(|archive| archive.file == request.source && since.elapsed() < REMEMBERED);
                let remembered = unlocked.and_then(|archive| serde_json::to_string(&archive).ok());
                for folder in folders {
                    // An earlier Mod of this name can have left a password of its own.
                    if let Err(error) = store::set(&store::owner(folder), "archive-info", remembered.clone()) {
                        warn!("the archive of {} is not remembered: {error:#}", folder.display());
                    }
                }
                let _ = fs::remove_dir_all(folder);
            }
        }
        source_links::record_source_url(&request.source, folders);
    }

    /// Installs the scripts the split Mods still refer to once, as one more Mod beside them.
    fn install_shared_scripts(&mut self) {
        for collection in std::mem::take(&mut self.collections) {
            let first = collection.members.first().map(|member| member.character.clone()).unwrap_or_default();
            let result = self.install_shared(&collection).unwrap_or_else(|error| {
                let error = describe_file_error(error, Some(&collection.root), "batch-add-mod");
                Some(ImportResult { error: Some(format!("{error:#}")), character_name: first, ..Default::default() })
            });
            if let Some(result) = result {
                let name = collection.root.file_name().unwrap_or_default().to_string_lossy();
                let mod_name = if result.mod_name.is_empty() { name.into_owned() } else { result.mod_name.clone() };
                self.results.push(ImportResult { shared_namespace: true, mod_name, ..result });
            }
        }
    }

    fn install_shared(&mut self, collection: &Collection) -> Result<Option<ImportResult>> {
        let Collection { root, loader, members } = collection;
        let game_id = self.game_id.clone();
        let route = target::resolve(&game_id, loader)?;
        let folders: Vec<_> = members.iter().map(|member| member.folder.clone()).collect();
        let shared = shared_namespaces::find_shared_files(root, &folders, loader)?;
        if shared.files.is_empty() {
            return Ok(None);
        }
        // It goes to the character of the first Mod that uses it.
        let owner = &members[shared.users.first().copied().unwrap_or_default()];
        let request = self.requests[owner.request].clone();
        let (character, folder) = route.character(&owner.character)?;
        let Some(folder) = folder else { bail!(t!("backend.imports.batch.modsDirectoryUnresolved")) };
        let name = root.file_name().unwrap_or_default().to_string_lossy();
        let available = local::available_name(&folder, &name)?;
        let stage = Stage::create(&route.root)?;
        for file in &shared.files {
            let target = stage.payload().join(file);
            if let Some(folder) = target.parent() {
                fs::create_dir_all(folder)?;
            }
            fs::copy(root.join(file), target)?;
        }
        let publish = PublishOptions { game_id: &game_id, character_name: &character, loader };
        let adopted = stage::publish(&stage.payload(), &available.path, publish)?;
        let result = ImportResult { success: true, mod_count: 1, character_name: character.clone(), ..Default::default() };
        let result = match adopted {
            Some(adopted) => ImportResult {
                mod_mode: adopted.framework.clone(),
                framework: Some(adopted.framework),
                mod_name: adopted.mod_name,
                target_path: Some(adopted.target_path),
                ..result
            },
            None => {
                let entry = InstalledMod {
                    character_name: character.clone(),
                    mod_name: available.name.clone(),
                    target_path: available.path.clone(),
                    ..Default::default()
                };
                let section = self.assign_appearance(&request, &entry)?;
                conflicts::clear_conflict_cache(Some(&character), &game_id);
                self.installed.push(available.path.clone());
                ImportResult {
                    mod_mode: "d3d".into(),
                    mod_name: available.name,
                    target_path: Some(available.path),
                    appearance_section_id: Some(section),
                    ..result
                }
            }
        };
        source_links::record_source_url(&request.source, result.target_path.as_slice());
        Ok(Some(result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_review_asks_only_for_locked_archives_and_keeps_the_others() {
        let items = (0..130).map(|index| ImportItem {
            name: "mod.zip".into(),
            path: index.to_string().into(),
            ..Default::default()
        });
        let mut preparation = Preparation::new(items.collect());
        let mut attempts = Vec::new();
        let mut run = |preparation: &mut Preparation| {
            let mut count = 0;
            let questions = preparation.run_with(|index, _, item, password| {
                count += 1;
                let fits = password == Some(format!("sample-{index}").as_str());
                let locked = (98..=100).contains(&index) && !fits;
                PreparedImport {
                    source: item.path.clone(),
                    prepared: (!locked).then(|| format!("staged-{index}").into()),
                    status: if locked { PreparedStatus::NeedsPassword } else { PreparedStatus::Ready },
                    ..Default::default()
                }
            });
            attempts.push(count);
            questions.into_iter().map(|question| (question.index, question.wrong)).collect::<Vec<_>>()
        };
        assert_eq!(run(&mut preparation), [(98, false), (99, false), (100, false)]);
        assert_eq!(preparation.ready(), 127);
        let answers = [(98, "sample-98"), (99, "incorrect"), (100, "")].map(|(index, text)| (index, text.to_owned()));
        preparation.answer(BTreeMap::from(answers));
        assert_eq!(run(&mut preparation), [(99, true)]);
        assert_eq!(preparation.ready(), 128);
        preparation.answer(BTreeMap::new());
        assert_eq!(run(&mut preparation), []);
        assert_eq!(attempts, [130, 2, 0]);
        let results = preparation.finish();
        assert_eq!(results.iter().filter(|result| result.status == PreparedStatus::Ready).count(), 128);
        assert_eq!(results[98].prepared, Some("staged-98".into()));
        assert_eq!(results[99].status, PreparedStatus::Skipped);
        assert_eq!(results[129].prepared, Some("staged-129".into()));
    }

    #[test]
    fn a_stopped_review_removes_what_was_unpacked() {
        let root = tempfile::tempdir().unwrap();
        let folder = |index: usize| root.path().join(format!("prepared-{index}"));
        let items = (0..3).map(|index: usize| ImportItem { path: index.to_string().into(), ..Default::default() });
        let mut preparation = Preparation::new(items.collect());
        let cancel = preparation.cancel_token();
        let unpack = |index: usize| {
            fs::create_dir(folder(index)).unwrap();
            prepared().insert(folder(index), (Instant::now(), None));
            PreparedImport { prepared: Some(folder(index)), ..Default::default() }
        };
        assert!(preparation.run_with(|index, _, _, _| {
            if index == 1 {
                cancel.cancel();
            }
            unpack(index)
        }).is_empty());
        // The third one was never started, and nothing is left of the first two.
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
        assert_eq!(preparation.ready(), 0);
        assert!(preparation.finish().iter().all(|result| result.status == PreparedStatus::Skipped));

        let mut closed = Preparation::new(vec![ImportItem::default()]);
        closed.run_with(|index, _, _, _| unpack(index));
        assert!(folder(0).exists());
        drop(closed);
        assert!(!folder(0).exists());
    }
}
