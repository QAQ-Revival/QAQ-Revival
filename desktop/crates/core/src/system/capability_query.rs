//! The matrix of loaders, their installed builds and what those can do.

use std::sync::{
    Arc, Mutex, OnceLock, PoisonError,
    atomic::{AtomicU64, Ordering},
};

use chrono::Utc;

pub use super::diagnostic_report::{PackageInfo, PackageOrigin, PackageStatus};
use super::{
    diagnostic_capabilities::{InstalledBuild, Requirement, features, packages, plugins},
    diagnostic_report::{self, LoaderState},
};
use crate::{
    games::definitions::{BUILTIN_GAMES, LaunchMode},
    install::{mi_forks::RuntimeBackend, xxmi::COMPONENTS_CHANGED},
    prelude::*,
};

/// How long an answer stands, in milliseconds.
const FRESH: i64 = 120_000;

#[derive(Clone, Debug, PartialEq)]
pub struct CapabilityMatrix {
    pub games: Vec<GameCapabilities>,
    /// False when the configuration could not be read, so nothing is known about switches.
    pub config_known: bool,
    pub active_game_id: Option<String>,
    /// Milliseconds since 1970.
    pub checked_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameCapabilities {
    pub id: String,
    pub name: String,
    /// The primary loader the game's Mods belong to.
    pub current_loader: Option<String>,
    /// Nothing when the game starts without a loader.
    pub launch_mode: Option<LaunchMode>,
    /// The loaders, each followed by its plug-ins.
    pub loaders: Vec<LoaderCard>,
}

/// What is known of one loader. Nothing in an `Option<bool>` means it could not be told.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoaderCard {
    pub id: String,
    pub label: String,
    pub installed: Option<bool>,
    pub enabled: Option<bool>,
    pub version: Option<String>,
    pub build: Option<String>,
    pub backend: Option<RuntimeBackend>,
    pub matches_package: Option<bool>,
    /// EFMR only: its two programs apart.
    pub runtime_matches_package: Option<bool>,
    pub loader_matches_package: Option<bool>,
    /// EFMI only.
    pub core: Option<CoreInfo>,
    pub rows: Vec<CapabilityRow>,
    /// What to say below the card, ends of `capabilities.advice.<code>`.
    pub advice: Vec<&'static str>,
    pub packages: Vec<PackageInfo>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CapabilityRow {
    /// `capabilities.features.<id>`.
    pub id: &'static str,
    pub requirement: Requirement,
    pub state: CapabilityState,
}

/// `capabilities.states.<name>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityState {
    Missing,
    Unknown,
    Supported,
    Outdated,
    NoProtocol,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreChannel {
    Official,
    Fork,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoreInfo {
    pub version: Option<String>,
    pub channel: Option<CoreChannel>,
}

fn rows(id: &str, state: &LoaderState) -> Vec<CapabilityRow> {
    let build =
        InstalledBuild { version: state.version.as_deref(), protocols: state.protocols.as_deref(), activity: state.activity };
    let tell = |requirement| match (state.installed, build.supports(requirement), requirement) {
        (Some(false), ..) => CapabilityState::Missing,
        (None, ..) | (_, None, _) => CapabilityState::Unknown,
        (_, Some(true), _) => CapabilityState::Supported,
        (_, _, Requirement::MinimumVersion(_)) => CapabilityState::Outdated,
        (_, _, Requirement::Protocol(_)) => CapabilityState::NoProtocol,
    };
    let row = |feature: super::diagnostic_capabilities::Feature| CapabilityRow {
        id: feature.id,
        requirement: feature.requirement,
        state: tell(feature.requirement),
    };
    features(id).into_iter().map(row).collect()
}

/// The findings about a loader, and what its features say when there are none.
fn advice(state: &LoaderState, rows: &[CapabilityRow], packages: &[PackageInfo]) -> Vec<&'static str> {
    let mut advice = Vec::new();
    if packages.iter().any(|package| matches!(package.status, PackageStatus::Invalid | PackageStatus::Unreadable)) {
        advice.push("packageInvalid");
    }
    advice.extend(&state.findings);
    let has = |state: CapabilityState| rows.iter().any(|row| row.state == state);
    if has(CapabilityState::Outdated) {
        advice.push("versionTooOld");
    }
    if has(CapabilityState::NoProtocol) && !advice.contains(&"buildUnsupported") {
        advice.push("protocolMissing");
    }
    if advice.is_empty() {
        if state.installed == Some(false) {
            advice.push("notInstalled");
        } else if state.installed.is_none() || has(CapabilityState::Unknown) {
            advice.push("unknown");
        }
    }
    advice
}

fn card(id: &str, label: &str, state: LoaderState, names: &[&str], known: &[PackageInfo]) -> LoaderCard {
    let packages: Vec<_> = names.iter().filter_map(|name| known.iter().find(|package| package.name == *name)).cloned().collect();
    let rows = rows(id, &state);
    LoaderCard {
        id: id.to_owned(),
        label: label.to_owned(),
        installed: state.installed,
        enabled: state.enabled,
        advice: advice(&state, &rows, &packages),
        version: state.version,
        build: state.build,
        backend: state.backend,
        matches_package: state.matches_package,
        runtime_matches_package: state.runtime_matches_package,
        loader_matches_package: state.loader_matches_package,
        core: state.core,
        rows,
        packages,
    }
}

fn look() -> CapabilityMatrix {
    let report = diagnostic_report::inspect();
    let games = BUILTIN_GAMES.iter().map(|game| {
        let mut loaders = Vec::new();
        for loader in game.loaders {
            let state = |id: &'static str| report.loaders.get(&(game.id, id)).cloned().unwrap_or_default();
            loaders.push(card(loader.id, loader.label, state(loader.id), packages(loader.id), &report.packages));
            let plugins = plugins(loader.id).iter();
            loaders.extend(plugins.map(|plugin| card(plugin.id, plugin.label, state(plugin.id), plugin.packages, &report.packages)));
        }
        let launch = report.games.get(game.id).copied().unwrap_or_default();
        GameCapabilities {
            id: game.id.to_owned(),
            name: game.short_name.to_owned(),
            current_loader: launch.current_loader.map(str::to_owned),
            launch_mode: launch.mode,
            loaders,
        }
    });
    CapabilityMatrix {
        games: games.collect(),
        config_known: report.config_known,
        active_game_id: report.active_game_id,
        checked_at: Utc::now().timestamp_millis(),
    }
}

static CACHED: Mutex<Option<Arc<CapabilityMatrix>>> = Mutex::new(None);
/// Counts the changes that make an answer stale.
static CHANGES: AtomicU64 = AtomicU64::new(0);

/// The matrix, at most two minutes old unless `refresh`. Callers at the same time share one look.
pub fn read(refresh: bool) -> Result<Arc<CapabilityMatrix>> {
    static LOOKING: Mutex<()> = Mutex::new(());
    static WATCHING: OnceLock<Subscription> = OnceLock::new();
    WATCHING.get_or_init(|| COMPONENTS_CHANGED.listen(|_| invalidate()));
    let asked = Utc::now().timestamp_millis();
    let cached = |since: i64| CACHED.lock().unwrap_or_else(PoisonError::into_inner).clone().filter(|matrix| matrix.checked_at >= since);
    if let Some(matrix) = cached(asked - FRESH).filter(|_| !refresh) {
        return Ok(matrix);
    }
    let _looking = LOOKING.lock().unwrap_or_else(PoisonError::into_inner);
    // Whoever looked while this call waited has the answer.
    if let Some(matrix) = cached(asked) {
        return Ok(matrix);
    }
    loop {
        let changes = CHANGES.load(Ordering::SeqCst);
        let matrix = Arc::new(look());
        if changes == CHANGES.load(Ordering::SeqCst) {
            *CACHED.lock().unwrap_or_else(PoisonError::into_inner) = Some(matrix.clone());
            return Ok(matrix);
        }
    }
}

/// Forgets the matrix after a loader was switched, installed or updated. A look under way starts
/// again.
pub fn invalidate() {
    CHANGES.fetch_add(1, Ordering::SeqCst);
    *CACHED.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(version: &str) -> LoaderState {
        LoaderState { installed: Some(true), enabled: Some(true), version: Some(version.into()), ..Default::default() }
    }

    #[test]
    fn the_installed_build_decides_and_advice_follows_from_it() {
        let current = card("efmr", "EFMR", state("1.1.0.262"), &["efmr"], &[]);
        let find = |card: &LoaderCard, id: &str| card.rows.iter().find(|row| row.id == id).unwrap().state;
        assert_eq!(find(&current, "dollyZoom"), CapabilityState::Supported);
        assert_eq!(find(&current, "squadGlobalWetness"), CapabilityState::Outdated);
        assert_eq!(current.advice, ["versionTooOld"]);

        let missing = card("efmr", "EFMR", LoaderState { installed: Some(false), ..Default::default() }, &[], &[]);
        assert!(missing.rows.iter().all(|row| row.state == CapabilityState::Missing));
        assert_eq!(missing.advice, ["notInstalled"]);

        let old = LoaderState { protocols: Some(vec!["preview-serve-v1".into()]), findings: vec!["buildUnsupported"], ..state("1.0.0") };
        let tools = card("arknights", "Arknights", old, &[], &[]);
        assert_eq!(find(&tools, "mouse"), CapabilityState::NoProtocol);
        assert_eq!(tools.advice, ["buildUnsupported"]);

        let unknown = card("gimi", "GIMI", state(""), &[], &[]);
        assert_eq!((find(&unknown, "activity"), unknown.advice), (CapabilityState::Unknown, vec!["unknown"]));
    }

    #[test]
    fn a_package_that_cannot_be_used_is_named_with_the_loader() {
        let package = PackageInfo { name: "efmr", origin: None, status: PackageStatus::Invalid, version: None, build: None };
        let broken = LoaderState { findings: vec!["loaderMissing"], ..state("1.1.0.263") };
        let current = card("efmr", "EFMR", broken, &["efmr"], &[package]);
        assert_eq!(current.advice, ["packageInvalid", "loaderMissing"]);
        assert_eq!(current.packages.len(), 1);
    }
}
