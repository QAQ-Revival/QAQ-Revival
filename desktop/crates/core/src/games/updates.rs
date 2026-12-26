//! Whether a game's client and its components are up to date: checking them once an hour, and what there is to update.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime},
};

use super::{
    endfield::{
        hdr, service as endfield,
        vulkan::{self, RuntimeChannel},
    },
    definitions::{ENDFIELD, NEVERNESS, SILVER_PALACE, WUTHERING_WAVES},
    enhance::service as enhance,
    launch::{self, LaunchRequest},
    pak,
    settings,
    update_versions::{self as versions, Ask, ClientFiles, LocalClient},
    wuwa::{
        dx12,
        dx12_components::Dx12Component,
    },
};
use crate::{
    install::external::{AURORA, DLSS5, Package, newer},
    install::xxmi::{self, ComponentSource, ImporterPart, ImporterStatus, LocalKind, OfficialRelease, Variant},
    json_store,
    prelude::*,
    support::hash::sha256,
};

/// Sent with the record of a game when a check begins or ends, or its settings change.
pub static GAME_UPDATES_CHANGED: Topic<GameUpdates> = Topic::new();

/// Whose version of the client counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClientRegion {
    #[default]
    Auto,
    Cn,
    Global,
    Bilibili,
}

impl ClientRegion {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Cn, Self::Global, Self::Bilibili];

    /// Its key below `games.updates.regions`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Cn => "cn",
            Self::Global => "global",
            Self::Bilibili => "bilibili",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClientState {
    #[default]
    Unchecked,
    Unconfigured,
    RegionRequired,
    Unsupported,
    Incomplete,
    Current,
    Available,
    /// The installed version is newer than the published one.
    Ahead,
    Unknown,
    Verify,
    Error,
}

impl ClientState {
    /// Its key below `games.updates.states`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Unchecked => "unchecked",
            Self::Unconfigured => "unconfigured",
            Self::RegionRequired => "regionRequired",
            Self::Unsupported => "unsupported",
            Self::Incomplete => "incomplete",
            Self::Current => "current",
            Self::Available => "available",
            Self::Ahead => "ahead",
            Self::Unknown => "unknown",
            Self::Verify => "verify",
            Self::Error => "error",
        }
    }
}

/// The game's client, installed and published.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClientVersion {
    /// Empty when it could not be read.
    pub installed: String,
    pub latest: String,
    pub pre_download: String,
    /// Nothing while the server is not known.
    pub region: Option<ClientRegion>,
    pub state: ClientState,
    pub update_available: bool,
}

/// What the last check of a game found.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameUpdates {
    pub game_id: String,
    /// Check by itself, once an hour.
    pub enabled: bool,
    pub region: ClientRegion,
    pub checking: bool,
    /// The file with the settings could not be read and is left as it is.
    pub storage_error: bool,
    /// Milliseconds since 1970, nothing before the first check of this installation.
    pub last_checked_at: Option<i64>,
    pub client: ClientVersion,
    /// The importer's packages could not be checked completely.
    pub importer_failed: bool,
    /// Some part could not be checked, the client among them.
    pub partial: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UpdateSource {
    /// The game itself, which its own launcher updates.
    Client,
    Component(ComponentSource),
}

/// One thing with a newer version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateItem {
    /// The id of its version row, such as `runtime-official`.
    pub id: String,
    pub source: UpdateSource,
    pub name: String,
    /// The renderer it belongs to, for a component there is one of for each: `DX11`, `DX12`, `Vulkan over DX12`.
    pub backend: Option<&'static str>,
    pub variant: Option<Variant>,
    pub installed: Option<String>,
    pub latest: Option<String>,
    /// [`update`] can install it. Otherwise its page has a question first.
    pub updatable: bool,
    /// The settings page it is on.
    pub page: &'static str,
}

/// The settings page with the versions of a game's importer.
const COMPONENTS_PAGE: &str = "loader-components";
/// The item of the game itself.
const CLIENT: &str = "client";
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);

/// A component that has releases of its own: how to look for them, what is newer, and how to install it.
pub struct Source {
    pub id: ComponentSource,
    /// Asks for new releases. False when a part of them could not be asked, which the component's status explains.
    pub check: fn(force: bool) -> Result<bool>,
    /// What can be updated, from the last check. The network is not asked.
    pub items: fn() -> Result<Vec<UpdateItem>>,
    pub update: fn(item: &str) -> Result<()>,
}

static VULKAN: Source = Source {
    id: ComponentSource::Vulkan,
    check: |force| {
        let status = vulkan::check_updates(force)?;
        Ok(status.updates.error.is_none() && status.fork_updates.error.is_none())
    },
    items: vulkan_items,
    update: |item| match item {
        "vulkan-official" => vulkan::update().map(drop),
        // Without a newer release the build at hand replaces the older one in use.
        _ if vulkan::status()?.fork_updates.update_available => vulkan::update_fork().map(drop),
        _ => vulkan::set_channel(RuntimeChannel::Fork).map(drop),
    },
};

static EFMR: Source = Source {
    id: ComponentSource::Efmr,
    check: |force| Ok(endfield::efmr().check_updates(force).updates.error.is_none()),
    items: efmr_items,
    update: |_| {
        let efmr = endfield::efmr();
        match efmr.status().updates.update_available {
            true => efmr.update().map(drop),
            false => efmr.install().map(drop),
        }
    },
};

static EFF: Source = Source {
    id: ComponentSource::Eff,
    check: |force| {
        let status = endfield::eff().check_updates(force)?;
        Ok(status.updates.error.is_none() && status.fork_updates.error.is_none())
    },
    items: eff_items,
    update: |item| match item {
        "eff-official" => endfield::eff().update().map(drop),
        _ => endfield::eff().update_fork().map(drop),
    },
};

static HDR: Source = Source {
    id: ComponentSource::Hdr,
    check: |force| Ok(hdr::check_updates(force)?.fork_updates.error.is_none()),
    items: hdr_items,
    update: |_| hdr::update_fork().map(drop),
};

static DX12: Source = Source {
    id: ComponentSource::Dx12,
    check: |force| {
        let status = dx12::check_updates(force)?;
        let updates = &status.updates;
        Ok(updates.errors.is_empty() && updates.storage_error.is_none() && status.channel.fork_updates.error.is_none())
    },
    items: dx12_items,
    update: |item| match item {
        "addon-official" => dx12::update_component(Dx12Component::Addon).map(drop),
        "reshade-official" => dx12::update_component(Dx12Component::Reshade).map(drop),
        _ => dx12::update_fork().map(drop),
    },
};

/// The components of a game besides its importer.
fn sources(game_id: &str) -> Vec<&'static Source> {
    match game_id {
        "endfield" => vec![&EFMR, &VULKAN, &EFF, &HDR],
        "wuthering-waves" => vec![&DX12],
        _ => Vec::new(),
    }
}

fn shared(game_id: &str) -> Option<&'static Package> {
    match game_id {
        ENDFIELD | WUTHERING_WAVES => Some(&DLSS5),
        NEVERNESS | SILVER_PALACE => Some(&AURORA),
        _ => None,
    }
}

pub fn check_shared(game_id: &str) -> Result<String> {
    let package = shared(game_id).with_context(|| t!("desktop.packages.unavailable"))?;
    let latest = package.check(true)?.version;
    package.changed();
    Ok(latest)
}

fn shared_item(game_id: &str) -> Option<UpdateItem> {
    let package = shared(game_id)?;
    let (installed, latest, name, page, updatable) = match package.source {
        ComponentSource::Aurora => {
            let loader = pak::loader(game_id).ok()?;
            (loader.version?, loader.latest?, "Aurora", "pak", loader.managed && !loader.custom)
        }
        ComponentSource::Dlss5 => (enhance::installed_model()?, package.latest()?, "DLSS 5", "enhance", true),
        _ => return None,
    };
    if !newer(&latest, &installed) {
        return None;
    }
    let mut item = component_item(package.id, package.source, name, None, page, (Some(installed), Some(latest)));
    item.updatable = updatable;
    Some(item)
}

fn has_importer(game_id: &str) -> bool {
    crate::install::paths::IMPORTER_GAMES.iter().any(|(_, game)| *game == game_id)
}

fn filled(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

/// The runtime and the Core. Several games have a runtime for each renderer, so it names the one it belongs to.
fn importer_items(game_id: &str) -> Result<Vec<UpdateItem>> {
    let status = xxmi::status(game_id)?;
    let mut items = Vec::new();
    for component in &status.components {
        let (id, backend) = match component.id {
            ImporterPart::Runtime => ("runtime", ["endfield", "wuthering-waves"].contains(&game_id).then_some("DX11")),
            ImporterPart::Core => ("core", None),
        };
        let item = |variant, installed, latest, updatable| UpdateItem {
            id: format!("{id}-{}", if variant == Variant::Fork { "fork" } else { "official" }),
            source: UpdateSource::Component(ComponentSource::Importer),
            name: component.name.clone(),
            backend,
            variant: Some(variant),
            installed,
            latest,
            updatable,
            page: COMPONENTS_PAGE,
        };
        let release = &component.updates;
        if release.update_available && !release.installed.is_empty() {
            items.push(item(Variant::Official, filled(&release.installed), filled(&release.latest), true));
        }
        let outdated = component.local.kind == LocalKind::Outdated;
        let released = component.fork_updates.as_ref().filter(|updates| updates.update_available);
        if component.switchable && (outdated || released.is_some()) {
            let held = component.fork.as_ref().and_then(|fork| fork.version.clone());
            let installed = if outdated { component.local.version.clone() } else { held.clone() };
            let latest = released.map_or(held, |updates| updates.latest.clone());
            // Replacing files nobody can bring back is asked about on the page.
            let updatable = released.is_some() || component.can_use_fork && !component.confirm_replace;
            items.push(item(Variant::Fork, installed, latest, updatable));
        }
    }
    Ok(items)
}

/// An item of a component with one build, or with an official and a repaired one.
fn component_item(
    id: &str,
    source: ComponentSource,
    name: &str,
    variant: Option<Variant>,
    page: &'static str,
    (installed, latest): (Option<String>, Option<String>),
) -> UpdateItem {
    UpdateItem {
        id: id.into(),
        source: UpdateSource::Component(source),
        name: name.into(),
        backend: None,
        variant,
        installed,
        latest,
        updatable: true,
        page,
    }
}

fn efmr_items() -> Result<Vec<UpdateItem>> {
    let status = endfield::efmr().status();
    let released = status.updates.update_available;
    if !status.installed || !released && !status.outdated {
        return Ok(Vec::new());
    }
    // Without a release, files older than the package at hand are replaced from it.
    let latest = if released { status.updates.latest } else { status.package.and_then(|package| package.version) };
    Ok(vec![component_item("efmr", ComponentSource::Efmr, "EFMR", None, "efmr", (status.version, latest))])
}

fn eff_items() -> Result<Vec<UpdateItem>> {
    let status = endfield::eff().status()?;
    let item = |id, variant, versions| component_item(id, ComponentSource::Eff, "EFF", Some(variant), "eff", versions);
    let mut items = Vec::new();
    if status.updates.update_available {
        let versions = (filled(&status.official_version), status.updates.available);
        items.push(item("eff-official", Variant::Official, versions));
    }
    if status.fork_updates.update_available {
        let held = status.fork.and_then(|fork| fork.version);
        items.push(item("eff-fork", Variant::Fork, (held, status.fork_updates.latest)));
    }
    Ok(items)
}

fn hdr_items() -> Result<Vec<UpdateItem>> {
    let status = hdr::status()?;
    if !status.fork_updates.update_available {
        return Ok(Vec::new());
    }
    let versions = (status.available.and_then(|build| build.version), status.fork_updates.latest);
    Ok(vec![component_item("hdr", ComponentSource::Hdr, "RenoDX + ReShade", None, "endfield-hdr", versions)])
}

fn vulkan_items() -> Result<Vec<UpdateItem>> {
    let status = vulkan::status()?;
    let item = |variant, installed, latest| UpdateItem {
        id: if variant == Variant::Fork { "vulkan-fork" } else { "vulkan-official" }.into(),
        source: UpdateSource::Component(ComponentSource::Vulkan),
        name: "XXMI-Libs".into(),
        backend: Some("Vulkan over DX12"),
        variant: Some(variant),
        installed,
        latest,
        updatable: true,
        page: COMPONENTS_PAGE,
    };
    let mut items = Vec::new();
    if status.updates.update_available {
        items.push(item(Variant::Official, filled(&status.official_version), status.updates.available.clone()));
    }
    let outdated = status.channel == Some(RuntimeChannel::Outdated);
    if status.fork_updates.update_available || outdated {
        let held = status.fork.as_ref().and_then(|fork| fork.version.clone());
        let installed = if outdated { Some(t!("settings.efmiVulkan.kinds.outdated")) } else { held.clone() };
        let released = Some(&status.fork_updates).filter(|updates| updates.update_available);
        items.push(item(Variant::Fork, installed, released.map_or(held, |updates| updates.latest.clone())));
    }
    Ok(items)
}

fn dx12_items() -> Result<Vec<UpdateItem>> {
    let status = dx12::status()?;
    let item = |id: &str, component: Dx12Component, variant, installed, latest| UpdateItem {
        id: id.into(),
        source: UpdateSource::Component(ComponentSource::Dx12),
        name: component.name().into(),
        backend: Some("DX12"),
        variant,
        installed,
        latest,
        updatable: true,
        page: COMPONENTS_PAGE,
    };
    let mut items = Vec::new();
    for (component, id, variant) in [
        (Dx12Component::Addon, "addon-official", Some(Variant::Official)),
        (Dx12Component::Reshade, "reshade-official", None),
    ] {
        let Some(update) = status.updates.components.get(&component).filter(|update| update.update_available) else {
            continue;
        };
        let latest = update.available_version.clone().or_else(|| filled(&update.bundled_version));
        items.push(item(id, component, variant, filled(&update.current_version), latest));
    }
    let fork = &status.channel.fork_updates;
    if fork.update_available {
        let held = status.channel.fork.as_ref().map(|fork| fork.version.clone());
        items.push(item("addon-fork", Dx12Component::Addon, Some(Variant::Fork), held, fork.latest.clone()));
    }
    Ok(items)
}

/// What `game-updates.json` holds of a game. The earlier manager reads the same file.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Record {
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    region: Option<ClientRegion>,
    /// Names the installation that was checked. Another one makes the versions found worthless.
    fingerprint: String,
    last_attempt_at: i64,
    last_checked_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    client: Option<StoredClient>,
    components: Vec<OfficialRelease>,
    failed_sources: Vec<ComponentSource>,
    mi_error: String,
}

impl Record {
    /// What was found is dropped when it cannot be read; the user's choices are not.
    fn of(saved: &Value) -> Self {
        Self::deserialize(saved).unwrap_or_else(|_| Self {
            enabled: saved.get("enabled").and_then(Value::as_bool),
            region: saved.get("region").and_then(|region| ClientRegion::deserialize(region).ok()),
            ..Self::default()
        })
    }
}

/// The client in the form of the file: a server that is not known is an empty text there.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct StoredClient {
    id: String,
    installed: String,
    region: String,
    state: ClientState,
    latest: String,
    pre_download: String,
    update_available: bool,
}

impl From<ClientVersion> for StoredClient {
    fn from(client: ClientVersion) -> Self {
        Self {
            id: "client".into(),
            installed: client.installed,
            region: client.region.map_or("", ClientRegion::key).into(),
            state: client.state,
            latest: client.latest,
            pre_download: client.pre_download,
            update_available: client.update_available,
        }
    }
}

impl From<StoredClient> for ClientVersion {
    fn from(client: StoredClient) -> Self {
        Self {
            region: ClientRegion::ALL.into_iter().find(|region| region.key() == client.region),
            installed: client.installed,
            latest: client.latest,
            pre_download: client.pre_download,
            state: client.state,
            update_available: client.update_available,
        }
    }
}

/// The file with the records. `None` when it could not be read; it is left as it is then.
type Records = Option<Map<String, Value>>;

fn file() -> PathBuf {
    paths::profile_dir().join("game-updates.json")
}

fn load(file: &Path) -> Records {
    if !file.exists() {
        return Some(Map::new());
    }
    let saved: Value = json_store::read(file).inspect_err(|error| warn!("[updates] {}: {error:#}", file.display())).ok()?;
    saved.get("games")?.as_object()?;
    match saved {
        Value::Object(saved) => Some(saved),
        _ => None,
    }
}

static RECORDS: Mutex<Option<Records>> = Mutex::new(None);

fn records() -> MutexGuard<'static, Option<Records>> {
    let mut records = RECORDS.lock().unwrap_or_else(PoisonError::into_inner);
    records.get_or_insert_with(|| load(&file()));
    records
}

fn stored(game_id: &str) -> Record {
    let records = records();
    let record = records.as_ref().and_then(Option::as_ref).and_then(|saved| saved.get("games")?.get(game_id));
    record.map(Record::of).unwrap_or_default()
}

fn is_broken() -> bool {
    matches!(*records(), Some(None))
}

/// Changes the record of a game and writes the file. Fields of the record nobody knows here stay.
fn persist(game_id: &str, change: impl FnOnce(&mut Record)) -> Result<()> {
    let mut records = records();
    let Some(Some(saved)) = records.as_mut() else { bail!(t!("games.updates.storageError")) };
    let mut next = saved.clone();
    let games = next.entry("games").or_insert_with(|| json!({}));
    let before = games.get(game_id).cloned().unwrap_or_else(|| json!({}));
    let mut record = Record::of(&before);
    change(&mut record);
    let mut fields = before.as_object().cloned().unwrap_or_default();
    if let Value::Object(changed) = serde_json::to_value(&record)? {
        fields.extend(changed);
    }
    games[game_id] = Value::Object(fields);
    json_store::write(&file(), &next)?;
    *saved = next;
    Ok(())
}

/// An installation as it is now, beside what is stored of it.
struct Installation {
    record: Record,
    region: ClientRegion,
    local: LocalClient,
    fingerprint: String,
}

impl Installation {
    fn read(game_id: &str) -> Result<Self> {
        let game = settings::settings_game(Some(game_id))?;
        let files = ClientFiles {
            game_id: game_id.into(),
            game_path: game.text("gamePath"),
            official_launcher_path: game.text("officialLauncherPath"),
        };
        let record = stored(game_id);
        let region = record.region.unwrap_or_default();
        let local = versions::local_client(&files, region);
        // The zero is a part of records that exist already.
        let named = json!([files.game_path, files.official_launcher_path, region, local, 0]);
        Ok(Self { fingerprint: sha256(named.to_string()), record, region, local })
    }

    /// The versions found belong to this installation.
    fn is_checked(&self) -> bool {
        self.record.fingerprint == self.fingerprint
    }
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    since.as_millis() as i64
}

/// A check that is running, for those who ask for the same one.
type Running = Arc<(Mutex<bool>, Condvar)>;

static RUNNING: Mutex<Option<HashMap<String, Running>>> = Mutex::new(None);

fn running() -> MutexGuard<'static, Option<HashMap<String, Running>>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_running(game_id: &str) -> bool {
    running().as_ref().is_some_and(|running| running.contains_key(game_id))
}

/// Holds a game's check. Dropping it, also after a panic, lets those who wait go on.
struct Turn {
    game_id: String,
    running: Running,
}

impl Turn {
    /// Nothing when another check of the game runs. It has ended then.
    fn take(game_id: &str) -> Option<Self> {
        let other = {
            let mut all = running();
            let all = all.get_or_insert_default();
            match all.get(game_id) {
                Some(other) => other.clone(),
                None => {
                    let running = Running::default();
                    all.insert(game_id.into(), running.clone());
                    return Some(Self { game_id: game_id.into(), running });
                }
            }
        };
        let (done, signal) = &*other;
        let done = done.lock().unwrap_or_else(PoisonError::into_inner);
        drop(signal.wait_while(done, |done| !*done));
        None
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(all) = running().as_mut() {
            all.remove(&self.game_id);
        }
        let (done, signal) = &*self.running;
        *done.lock().unwrap_or_else(PoisonError::into_inner) = true;
        signal.notify_all();
    }
}

fn view(game_id: &str, installation: &Installation) -> GameUpdates {
    let record = Some(&installation.record).filter(|_| installation.is_checked());
    let client = record.and_then(|record| record.client.clone()).map(ClientVersion::from);
    let client = client.unwrap_or_else(|| installation.local.unchecked());
    let failed = record.is_some_and(|record| {
        !record.failed_sources.is_empty() || record.components.iter().any(|release| !release.error.is_empty())
    });
    GameUpdates {
        game_id: game_id.into(),
        enabled: installation.record.enabled != Some(false),
        region: installation.region,
        checking: is_running(game_id),
        storage_error: is_broken(),
        last_checked_at: record.map(|record| record.last_checked_at).filter(|at| *at > 0),
        importer_failed: record.is_some_and(|record| !record.mi_error.is_empty()),
        partial: failed || client.state == ClientState::Error,
        client,
    }
}

pub fn state(game_id: &str) -> Result<GameUpdates> {
    Ok(view(game_id, &Installation::read(game_id)?))
}

/// Checks the client and every component. Without `manual` nothing happens within an hour of the last check or while
/// the user turned the checks off. Failures are part of the record.
pub fn check(game_id: &str, manual: bool) -> Result<GameUpdates> {
    let importer: Option<CheckImporter> = if has_importer(game_id) { Some(&xxmi::check) } else { None };
    check_with(game_id, manual, &versions::ask, importer, &sources(game_id))
}

type CheckImporter<'a> = &'a (dyn Fn(&str, bool) -> Result<ImporterStatus> + Sync);

fn check_with(
    game_id: &str,
    manual: bool,
    ask: Ask,
    importer: Option<CheckImporter>,
    sources: &[&'static Source],
) -> Result<GameUpdates> {
    let before = Installation::read(game_id)?;
    let wanted = |installation: &Installation| manual || installation.record.enabled != Some(false);
    if !is_running(game_id) {
        let age = now() - before.record.last_attempt_at;
        let recent = before.is_checked() && (0..CHECK_EVERY.as_millis() as i64).contains(&age);
        if is_broken() || !wanted(&before) || recent && !manual {
            return Ok(view(game_id, &before));
        }
    }
    let Some(turn) = Turn::take(game_id) else {
        let latest = Installation::read(game_id)?;
        // The other check was for an installation or a server that changed while it ran.
        let missed = latest.fingerprint == before.fingerprint && !latest.is_checked();
        if missed && wanted(&latest) && !is_broken() {
            return check_with(game_id, manual, ask, importer, sources);
        }
        return Ok(view(game_id, &latest));
    };
    GAME_UPDATES_CHANGED.emit(view(game_id, &before));
    let result = look(game_id, &before, manual, ask, importer, sources);
    drop(turn);
    let state = state(game_id)?;
    GAME_UPDATES_CHANGED.emit(state.clone());
    result.map(|()| state)
}

/// Asks everybody at the same time and writes down what they said.
fn look(
    game_id: &str,
    before: &Installation,
    manual: bool,
    ask: Ask,
    importer: Option<CheckImporter>,
    sources: &[&'static Source],
) -> Result<()> {
    let (client, importer, others) = std::thread::scope(|scope| {
        let client = scope.spawn(|| versions::check_client(game_id, &before.local, ask));
        let importer = importer.map(|check| scope.spawn(move || check(game_id, manual)));
        let mut others: Vec<_> = sources
            .iter()
            .map(|source| {
                let check = source.check;
                (source.id, scope.spawn(move || check(manual)))
            })
            .collect();
        if let Some(package) = shared(game_id) {
            others.push((package.source, scope.spawn(move || {
                let installed = match package.source {
                    ComponentSource::Aurora => pak::loader(game_id)?.found,
                    _ => enhance::installed_model().is_some(),
                };
                if manual || installed {
                    package.check(manual)?;
                }
                Ok(true)
            })));
        }
        (
            client.join().ok(),
            importer.map(|check| {
                check.join().unwrap_or_else(|_| Err(Error::msg("the check of the importer panicked")))
            }),
            others.into_iter().map(|(id, check)| (id, check.join())).collect::<Vec<_>>(),
        )
    });
    // The installation or the server changed meanwhile, so none of this is about it.
    if Installation::read(game_id)?.fingerprint != before.fingerprint {
        return Ok(());
    }
    let mut failed_sources = Vec::new();
    for (id, result) in others {
        match result {
            Ok(Ok(true)) => {}
            Ok(Ok(false)) | Err(_) => failed_sources.push(id),
            Ok(Err(error)) => {
                warn!("[updates] {game_id} {id:?}: {error:#}");
                failed_sources.push(id);
            }
        }
    }
    let mut importer_failed = false;
    let mut components = None;
    match importer {
        Some(Ok(status)) if !status.busy => {
            let mut repaired = status.components.iter().filter_map(|component| component.fork_updates.as_ref());
            if repaired.any(|updates| updates.error.is_some()) {
                failed_sources.push(ComponentSource::Importer);
            }
            components = Some(releases(&status));
        }
        Some(Ok(_)) => importer_failed = true,
        Some(Err(error)) => {
            warn!("[updates] {game_id} importer: {error:#}");
            importer_failed = true;
        }
        None => {}
    }
    let client = client.unwrap_or_else(|| ClientVersion { state: ClientState::Error, ..before.local.unchecked() });
    persist(game_id, |record| {
        let known = record.fingerprint == before.fingerprint;
        record.fingerprint = before.fingerprint.clone();
        record.last_attempt_at = now();
        record.last_checked_at = record.last_attempt_at;
        record.client = Some(client.into());
        match components {
            Some(components) => record.components = components,
            None if !known => record.components.clear(),
            None => {}
        }
        record.failed_sources = failed_sources;
        record.mi_error = if importer_failed { "checkFailed".into() } else { String::new() };
    })
}

fn releases(status: &ImporterStatus) -> Vec<OfficialRelease> {
    status.components.iter().map(|component| component.updates.clone()).collect()
}

pub fn configure(game_id: &str, enabled: bool, region: ClientRegion) -> Result<GameUpdates> {
    persist(game_id, |record| {
        if record.region.unwrap_or_default() != region {
            record.fingerprint.clear();
            record.last_attempt_at = 0;
        }
        record.enabled = Some(enabled);
        record.region = Some(region);
    })?;
    let state = state(game_id)?;
    GAME_UPDATES_CHANGED.emit(state.clone());
    Ok(state)
}

/// The official releases the last check found for the importer, while they belong to this installation.
pub fn checked_components(game_id: &str) -> Vec<OfficialRelease> {
    let installation = Installation::read(game_id).ok().filter(Installation::is_checked);
    installation.map(|installation| installation.record.components).unwrap_or_default()
}

/// Puts the versions installed now beside the releases a check found. Rows that were not read stay as they are, and a
/// read without releases does not make the found ones forgotten.
pub fn merge_installed(checked: Vec<OfficialRelease>, installed: Vec<OfficialRelease>) -> Vec<OfficialRelease> {
    let mut rows = checked;
    for item in installed {
        let Some(row) = rows.iter_mut().find(|row| row.id == item.id) else {
            rows.push(item);
            continue;
        };
        if row.latest.is_empty() {
            *row = item;
            continue;
        }
        let update_available = if row.installed == item.installed {
            row.update_available
        } else {
            versions::compare(&row.latest, &item.installed) == Some(std::cmp::Ordering::Greater)
        };
        let error = if row.error.is_empty() { item.error.clone() } else { row.error.clone() };
        *row = OfficialRelease { latest: row.latest.clone(), update_available, error, ..item };
    }
    rows
}

/// Reads what is installed again after a change of the importer. Nobody is asked for releases.
pub fn refresh_importer(game_id: &str) {
    let refresh = || -> Result<GameUpdates> {
        let installation = Installation::read(game_id)?;
        if installation.is_checked() && !is_broken() && has_importer(game_id) {
            let status = xxmi::status(game_id)?;
            if !status.busy {
                persist(game_id, |record| {
                    let checked = std::mem::take(&mut record.components);
                    record.components = merge_installed(checked, releases(&status));
                })?;
            }
        }
        state(game_id)
    };
    match refresh() {
        Ok(state) => GAME_UPDATES_CHANGED.emit(state),
        Err(error) => warn!("[updates] {game_id}: {error:#}"),
    }
}

/// What can be updated, from the files on disk and the last check. Nothing is asked for. A component that cannot be
/// read is left out and named in the log.
pub fn available(game_id: &str) -> Vec<UpdateItem> {
    available_for(game_id, state(game_id))
}

pub(crate) fn available_for(game_id: &str, state: Result<GameUpdates>) -> Vec<UpdateItem> {
    let mut items = Vec::new();
    match state {
        Ok(state) if state.client.update_available => items.push(UpdateItem {
            id: CLIENT.into(),
            source: UpdateSource::Client,
            name: t!("games.updates.client"),
            backend: None,
            variant: None,
            installed: filled(&state.client.installed),
            latest: filled(&state.client.latest),
            updatable: true,
            page: "game-paths",
        }),
        Ok(_) => {}
        Err(error) => warn!("[updates] {game_id}: {error:#}"),
    }
    items.extend(shared_item(game_id));
    let mut add = |id: ComponentSource, found: Result<Vec<UpdateItem>>| match found {
        Ok(found) => items.extend(found),
        Err(error) => warn!("[updates] {game_id} {id:?}: {error:#}"),
    };
    if has_importer(game_id) {
        add(ComponentSource::Importer, importer_items(game_id));
    }
    for source in sources(game_id) {
        add(source.id, (source.items)());
    }
    items
}

/// How many updates the last checks found, by game. Reads the stored records only.
pub fn stored_counts() -> BTreeMap<String, usize> {
    let records = records();
    let games = records.as_ref().and_then(Option::as_ref).and_then(|saved| saved.get("games")?.as_object());
    let count = |record: &Value| {
        let record = Record::of(record);
        let client = record.client.is_some_and(|client| client.update_available);
        usize::from(client) + record.components.iter().filter(|release| release.update_available).count()
    };
    games.into_iter().flatten().map(|(game, record)| (game.clone(), count(record))).collect()
}

/// Installs one item of [`available`]. The client's opens its launcher.
pub fn update(game_id: &str, item: &str) -> Result<()> {
    if item == CLIENT {
        return launch::launch(LaunchRequest::Official, Some(game_id)).map(drop);
    }
    if item == AURORA.id || item == DLSS5.id {
        ensure!(shared_item(game_id).is_some_and(|found| found.id == item && found.updatable), t!("desktop.packages.refresh"));
        return if item == AURORA.id { pak::install_aurora(game_id) } else { enhance::install_model() };
    }
    for source in sources(game_id) {
        if (source.items)()?.iter().any(|found| found.id == item) {
            return (source.update)(item);
        }
    }
    let part = if item.starts_with("runtime") { ImporterPart::Runtime } else { ImporterPart::Core };
    if item.ends_with("official") {
        return xxmi::update_official(game_id, part).map(drop);
    }
    let status = xxmi::status(game_id)?;
    let component = status.components.iter().find(|component| component.id == part);
    let released = component.and_then(|component| component.fork_updates.as_ref());
    if released.is_some_and(|updates| updates.update_available) {
        return xxmi::update_fork(game_id, part).map(drop);
    }
    xxmi::change(game_id, part, Variant::Fork, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::testing;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const GAME: &str = "genshin-impact";

    /// A configured game with its client in a folder of its own.
    fn installation(folder: &Path, version: &str) {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("YuanShen.exe"), "program").unwrap();
        std::fs::write(folder.join("config.ini"), format!("[General]\ngame_version={version}\n")).unwrap();
        config::update(|config| {
            config.set("games", json!([{ "id": GAME, "gamePath": folder.join("YuanShen.exe") }]));
            Ok(())
        })
        .unwrap();
    }

    /// Forgets what was read, as a restart does.
    fn restart() {
        *RECORDS.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn branches(_: &str, _: Option<&Value>) -> Result<Value> {
        Ok(json!({ "retcode": 0, "data": { "game_branches":
            [{ "game": { "id": "1Z8W5NHUQb" }, "main": { "tag": "7.2.0" } }] } }))
    }

    fn release(id: &str, installed: &str, latest: &str) -> OfficialRelease {
        OfficialRelease {
            id: id.into(),
            installed: installed.into(),
            latest: latest.into(),
            update_available: installed != latest,
            ..Default::default()
        }
    }

    #[test]
    fn a_check_lasts_an_hour_and_belongs_to_one_installation() {
        let _lock = testing::exclusive();
        let _ = std::fs::remove_file(file());
        restart();
        let folder = tempfile::tempdir().unwrap();
        installation(folder.path(), "7.1.0");
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        let ask: Ask = &|address, body| {
            ASKED.fetch_add(1, Ordering::SeqCst);
            branches(address, body)
        };
        let broken: CheckImporter = &|_, _| bail!("offline");
        let check = |manual| check_with(GAME, manual, ask, Some(broken), &[]).unwrap();

        let first = check(false);
        assert!(first.client.update_available && first.importer_failed && !first.checking);
        assert_eq!(stored_counts().get(GAME), Some(&1));
        check(false);
        assert_eq!(ASKED.load(Ordering::SeqCst), 1, "within the hour");
        check(true);
        assert_eq!(ASKED.load(Ordering::SeqCst), 2, "the user asked");
        persist(GAME, |record| record.last_attempt_at -= CHECK_EVERY.as_millis() as i64).unwrap();
        check(false);
        assert_eq!(ASKED.load(Ordering::SeqCst), 3, "an hour later");

        configure(GAME, false, ClientRegion::Cn).unwrap();
        restart();
        assert!(!state(GAME).unwrap().enabled);
        check(false);
        assert_eq!(ASKED.load(Ordering::SeqCst), 3, "switched off");
        check(true);
        installation(folder.path(), "7.2.0");
        let updated = state(GAME).unwrap();
        assert_eq!((updated.client.latest.as_str(), updated.client.state), ("", ClientState::Unchecked));
        assert_eq!(updated.last_checked_at, None);
    }

    #[test]
    fn an_answer_for_another_server_is_not_kept() {
        let _lock = testing::exclusive();
        let _ = std::fs::remove_file(file());
        restart();
        let folder = tempfile::tempdir().unwrap();
        installation(folder.path(), "7.1.0");
        let ask: Ask = &|address, body| {
            configure(GAME, false, ClientRegion::Global)?;
            branches(address, body)
        };
        let state = check_with(GAME, true, ask, None, &[]).unwrap();
        assert_eq!((state.region, state.client.latest.as_str()), (ClientRegion::Global, ""));
    }

    #[test]
    fn an_unreadable_file_is_left_alone() {
        let _lock = testing::exclusive();
        std::fs::write(file(), "{ broken").unwrap();
        restart();
        let folder = tempfile::tempdir().unwrap();
        installation(folder.path(), "7.1.0");
        let never: Ask = &|_, _| panic!("asked although nothing can be stored");
        assert!(check_with(GAME, true, never, None, &[]).unwrap().storage_error);
        assert!(configure(GAME, false, ClientRegion::Cn).is_err());
        assert_eq!(std::fs::read_to_string(file()).unwrap(), "{ broken");
        let _ = std::fs::remove_file(file());
        restart();
    }

    #[test]
    fn found_releases_survive_an_update_and_a_partial_read() {
        let checked = vec![release("XXMI", "1.0", "2.0"), release("EFMI", "1.0", "2.0")];
        let read = vec![OfficialRelease { latest: String::new(), update_available: false, ..release("XXMI", "2.0", "") }];
        let merged = merge_installed(checked, read);
        assert!(merged.iter().all(|row| row.latest == "2.0"));
        let left: Vec<_> = merged.iter().filter(|row| row.update_available).map(|row| row.id.as_str()).collect();
        assert_eq!(left, ["EFMI"]);
    }
}
