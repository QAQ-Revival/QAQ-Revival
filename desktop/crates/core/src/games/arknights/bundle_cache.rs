//! Whether the bundles of the last build can be launched, reused or only thrown away.
//!
//! The worker checks each bundle it reuses by content: the game's original, the ordered inputs
//! and the bundle's own bytes. A rebuilt tools package therefore keeps the bundles. Its hash
//! changes with every build, so it cannot be the key. The tools declare a new generation when the
//! same inputs must produce different bundles; only that starts over.

use std::{fs, sync::LazyLock};

use regex::Regex;

use super::{service::SkippedMod, stat::Kind};
use crate::{mods::store, prelude::*, support::js};

const SCHEMA: u32 = 3;
/// Schema 2 recorded the hash of the tools instead; every build that wrote it came from this one.
const SCHEMA_2_GENERATION: &str = "incremental-bundle-build-v1";
const V2: &str = "incremental-bundle-build-v2";

/// `.qaqr-build-state.json` beside the bundles.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BuildState {
    pub schema_version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource_fingerprint: Option<String>,
    pub build_generation: Option<String>,
    pub game_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_version: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub partial_bindings: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundle_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_mods: Option<Vec<SkippedMod>>,
    /// The folder is being built in: its bundles may be taken over, but it is no build to launch.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub building: bool,
}

/// What a build is made for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    pub generation: String,
    pub game_path: String,
    pub resource_fingerprint: String,
    pub game_version: String,
    /// The tools let a Mod do without the effect textures an update took out of its bundle.
    pub partial_bindings: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    /// The worker may take bundles from this build, also for a game that moved.
    pub reusable: bool,
    /// The build can be used as it is.
    pub unchanged: bool,
}

/// The generation the tools declare. A package without one keeps the rule that any other package
/// starts over.
pub fn build_generation(manifest: &Value) -> String {
    let declared = manifest["capabilities"].as_array().into_iter().flatten().filter_map(Value::as_str).find(|name| {
        name.strip_prefix("incremental-bundle-build-v")
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()))
    });
    declared.map_or_else(|| store::digest(js::stringify(manifest).as_bytes()), str::to_owned)
}

/// Another version of the game's bundles is always built for. The game puts updated bundles beside
/// those it was installed with, so the originals a build was made from can all still be there,
/// unchanged, while the game no longer loads them. A build that left Mods out is tried again only
/// then, or when the tools can take more of them: trying on every launch made each one a build.
pub fn evaluate(state: Option<&BuildState>, target: &Target) -> Verdict {
    static V3: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^incremental-bundle-build-v3(?:\+stock)?$").expect("a valid pattern"));
    static V4: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^incremental-bundle-build-v[4567](?:\+stock)?(?:\+[0-9a-f]{16})?$").expect("a valid pattern")
    });
    let Some(state) = state else { return Verdict::default() };
    let previous = match state.schema_version {
        SCHEMA => state.build_generation.as_deref().unwrap_or_default(),
        2 => SCHEMA_2_GENERATION,
        _ => "",
    };
    let next = target.generation.as_str();
    let same = !next.is_empty() && previous == next;
    // v2 checks the texture layout of v1 bundles before it reuses them. v3 and later verify the
    // enhancement per bundle, so switching it does not wipe unrelated audio and interface.
    let reusable = same
        || (previous == SCHEMA_2_GENERATION && next == V2)
        || ((V3.is_match(next) || V4.is_match(next)) && (previous == V2 || V3.is_match(previous)))
        || (V4.is_match(next) && V4.is_match(previous));
    let complete = state.skipped_mods.as_ref().is_none_or(Vec::is_empty);
    let settled = state.game_version.as_deref().unwrap_or_default() == target.game_version
        && (complete || (!target.game_version.is_empty() && state.partial_bindings == target.partial_bindings));
    let unchanged = same
        && settled
        && state.game_path == target.game_path
        && state.resource_fingerprint.as_deref() == Some(&target.resource_fingerprint);
    Verdict { reusable, unchanged }
}

/// The state of a finished build.
pub fn record(target: &Target, bundles: usize, resources: usize, skipped: Vec<SkippedMod>) -> BuildState {
    BuildState {
        schema_version: SCHEMA,
        resource_fingerprint: Some(target.resource_fingerprint.clone()),
        build_generation: Some(target.generation.clone()),
        game_path: target.game_path.clone(),
        game_version: Some(target.game_version.clone()),
        partial_bindings: target.partial_bindings,
        bundle_count: Some(bundles),
        resource_count: Some(resources),
        skipped_mods: Some(skipped),
        building: false,
    }
}

/// The state of a folder while it is built in.
pub fn started(target: &Target) -> BuildState {
    BuildState {
        schema_version: SCHEMA,
        build_generation: Some(target.generation.clone()),
        game_path: target.game_path.clone(),
        building: true,
        ..BuildState::default()
    }
}

/// What builds of earlier versions left beside the bundles when they did not reach their end.
/// Those worked in a folder of their own and moved it into place; their bundles are taken over.
pub fn leftover_builds(root: &Path) -> Vec<PathBuf> {
    static LEFTOVER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:\.qaqr-bundles-[a-z0-9_]{8}|bundle-build-[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})$")
            .expect("a valid pattern")
    });
    // A linked folder is no real one here, so it is neither read nor removed.
    let children = super::files::read_folder(root).unwrap_or_default().into_iter();
    let folders = children.filter(|child| child.kind == Kind::Folder && LEFTOVER.is_match(&child.name));
    let mut found: Vec<_> = folders.map(|child| root.join(child.name)).collect();
    found.sort();
    found
}

/// Removes folders. One that is still in use is left to the next finished build.
pub fn discard(folders: &[PathBuf]) {
    for folder in folders {
        let _ = fs::remove_dir_all(folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(commit: &str, capabilities: &[&str]) -> Value {
        json!({ "protocol": 1, "sourceCommit": commit, "capabilities": capabilities, "files": { "loader/ArkLoader.exe": commit } })
    }

    fn at(generation: &str) -> Target {
        Target {
            generation: build_generation(&manifest("aaaa", &["current-pc-bundle-rebuild", generation])),
            game_path: r"D:\Games\Arknights\Arknights.exe".into(),
            resource_fingerprint: "resources".into(),
            ..Target::default()
        }
    }

    fn version(number: u32) -> Target {
        at(&format!("incremental-bundle-build-v{number}"))
    }

    fn verdict(state: &BuildState, target: &Target) -> (bool, bool) {
        let Verdict { reusable, unchanged } = evaluate(Some(state), target);
        (reusable, unchanged)
    }

    #[test]
    fn only_a_new_generation_starts_over() {
        let state = record(&version(1), 2409, 28458, Vec::new());
        assert_eq!(verdict(&state, &version(1)), (true, true));
        assert_eq!(verdict(&state, &Target { resource_fingerprint: "edited".into(), ..version(1) }), (true, false));
        assert_eq!(verdict(&state, &Target { game_path: r"E:\Arknights.exe".into(), ..version(1) }), (true, false));
        assert_eq!(verdict(&state, &version(3)), (false, false));
        // v2 checks v1 bundles again, but never launches their manifest.
        assert_eq!(verdict(&state, &version(2)), (true, false));
        assert_eq!(verdict(&record(&version(2), 1, 1, Vec::new()), &version(1)), (false, false));
        assert_eq!(evaluate(None, &version(1)), Verdict::default());
    }

    #[test]
    fn enhancement_switches_keep_the_bundles_of_compatible_generations() {
        let plus = |target: Target, text: &str| Target { generation: target.generation + text, ..target };
        let stock = |number| plus(version(number), "+stock");
        for (from, to) in [
            (version(3), stock(3)),
            (stock(3), version(3)),
            (version(3), version(4)),
            (stock(3), stock(4)),
            (version(5), plus(stock(7), "+0123456789abcdef")),
        ] {
            assert_eq!(verdict(&record(&from, 0, 0, Vec::new()), &to), (true, false));
        }
        assert_eq!(verdict(&record(&version(4), 0, 0, Vec::new()), &version(3)), (false, false));
    }

    #[test]
    fn builds_recorded_by_older_managers_carry_over() {
        let state: BuildState = serde_json::from_value(json!({
            "schemaVersion": 2, "resourceFingerprint": "resources", "componentFingerprint": "c",
            "gamePath": version(1).game_path, "bundleCount": 1, "resourceCount": 1,
        }))
        .unwrap();
        assert_eq!(verdict(&state, &version(1)), (true, true));
        assert_eq!(verdict(&state, &version(3)), (false, false));
        assert_eq!(verdict(&BuildState { schema_version: 1, ..state }, &version(1)), (false, false));
        // Without a generation the whole package is the key.
        let whole = |commit| Target { generation: build_generation(&manifest(commit, &[])), ..version(1) };
        let state = record(&whole("aaaa"), 1, 1, Vec::new());
        assert_eq!(verdict(&state, &whole("aaaa")), (true, true));
        assert_eq!(verdict(&state, &whole("bbbb")), (false, false));
    }

    #[test]
    fn a_build_that_left_mods_out_is_kept_until_the_game_or_the_tools_change() {
        let game = |version_text: &str| Target { game_version: version_text.into(), ..version(1) };
        let skipped = || vec![SkippedMod { r#mod: "lost".into(), details: Map::new() }];
        let state = record(&game("26-11-22"), 1, 1, skipped());
        assert_eq!(verdict(&state, &game("26-11-22")), (true, true));
        assert_eq!(verdict(&state, &game("26-12-05")), (true, false));
        assert_eq!(verdict(&record(&game(""), 1, 1, skipped()), &game("")), (true, false));
        assert_eq!(verdict(&BuildState { game_version: None, ..state.clone() }, &game("26-11-22")), (true, false));
        let partial = Target { partial_bindings: true, ..game("26-11-22") };
        assert_eq!(verdict(&state, &partial), (true, false));
        assert_eq!(verdict(&record(&partial, 1, 1, skipped()), &partial), (true, true));
        // A game update is built for even when no Mod was left out.
        let complete = record(&game("26-11-22"), 1, 1, Vec::new());
        assert_eq!(verdict(&complete, &game("26-12-05")), (true, false));
        assert_eq!(verdict(&complete, &partial), (true, true));
    }

    #[test]
    fn a_folder_being_built_in_lends_its_bundles_and_is_never_launched() {
        let state = started(&version(1));
        assert_eq!(verdict(&state, &version(1)), (true, false));
        assert_eq!(
            js::stringify(&state),
            r#"{"schemaVersion":3,"buildGeneration":"incremental-bundle-build-v1","gamePath":"D:\\Games\\Arknights\\Arknights.exe","building":true}"#
        );
    }

    #[test]
    fn leftover_builds_are_found_by_their_exact_names() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let builds = [".qaqr-bundles-s0e9ne2l", "bundle-build-0f8fad5b-d9cb-469f-a165-70867728950e"].map(|name| root.join(name));
        let kept = ["PC-Bundles", "PC-Bundles.previous", "bundle-build-notes", ".qaqr-bundles-"].map(|name| root.join(name));
        for folder in builds.iter().chain(&kept) {
            fs::create_dir_all(folder.join("bundles")).unwrap();
        }
        fs::write(root.join(".qaqr-bundles-aaaaaaaa"), "a file, not a build").unwrap();
        assert_eq!(leftover_builds(root), builds);
        discard(&builds);
        assert!(leftover_builds(root).is_empty() && kept.iter().all(|folder| folder.exists()));
        assert!(leftover_builds(&root.join("missing")).is_empty());
    }
}
