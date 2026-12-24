//! What an installed build of a loader must be for each feature. Disk evidence only: "supported"
//! says nothing about whether the loader is selected or the game runs.

use crate::games::{
    arknights::launch_option::LaunchOption,
    endfield::{eff_control, efmr_control},
};

/// What a feature needs of the installed build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Requirement {
    MinimumVersion([u32; 4]),
    /// A capability the build declares by name.
    Protocol(&'static str),
}

impl std::fmt::Display for Requirement {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MinimumVersion([a, b, c, d]) => write!(formatter, "≥ {a}.{b}.{c}.{d}"),
            Self::Protocol(name) => formatter.write_str(name),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Feature {
    /// `capabilities.features.<id>`.
    pub id: &'static str,
    pub requirement: Requirement,
}

/// A plug-in with files of its own beside a loader. It has no switch and no Mod folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plugin {
    pub id: &'static str,
    pub label: &'static str,
    pub packages: &'static [&'static str],
}

const ACTIVITY: &str = "QAQR.Activity.v1";

fn versions(features: &[(&'static str, [u32; 4])]) -> Vec<Feature> {
    features.iter().map(|(id, first)| Feature { id, requirement: Requirement::MinimumVersion(*first) }).collect()
}

fn protocols(features: &[(&'static str, &'static str)]) -> Vec<Feature> {
    features.iter().map(|(id, name)| Feature { id, requirement: Requirement::Protocol(name) }).collect()
}

/// The features of a loader that not every build has.
pub fn features(loader: &str) -> Vec<Feature> {
    match loader {
        "efmr" => versions(&[
            ("control", efmr_control::SPEC.first_version),
            ("depthOfField", [1, 1, 0, 254]),
            ("cameraPath", [1, 1, 0, 255]),
            ("outline", [1, 1, 0, 256]),
            ("squadWeather", [1, 1, 0, 257]),
            ("shortcuts", [1, 1, 0, 260]),
            ("cameraPad", [1, 1, 0, 261]),
            ("slotOutline", [1, 1, 0, 262]),
            ("dollyZoom", [1, 1, 0, 262]),
            ("squadGlobalWetness", [1, 1, 0, 263]),
        ]),
        "eff" => versions(&[("control", eff_control::SPEC.first_version)]),
        "arknights" => protocols(&[
            ("inPlaceBuild", "in-place-bundle-build-v1"),
            ("incrementalValidation", "incremental-bundle-validation-v1"),
            ("bindingCheck", "binding-check-v1"),
            ("singleReload", "single-mod-reload-v2"),
            ("multiReload", "multi-mod-reload-v1"),
            ("preview", "preview-serve-v1"),
            ("resize", LaunchOption::Window.capability()),
            ("mouse", LaunchOption::Mouse.capability()),
        ]),
        "gimi" | "zzmi" | "srmi" | "efmi" | "wwmi" | "apmi" => protocols(&[("activity", ACTIVITY)]),
        _ => Vec::new(),
    }
}

/// The packages the manager installs a loader from.
pub fn packages(loader: &str) -> &'static [&'static str] {
    match loader {
        "efmr" => &["efmr"],
        "eff" => &["eff"],
        "arknights" => &["arknights-tools"],
        "gimi" | "zzmi" | "srmi" | "wwmi" => &["xxmi-runtime"],
        "efmi" => &["xxmi-runtime", "xxmi-runtime-vulkan", "efmi-core"],
        "apmi" => &["xxmi-runtime", "apmi-core", "efmr"],
        _ => &[],
    }
}

pub fn plugins(loader: &str) -> &'static [Plugin] {
    match loader {
        "efmi" => &[Plugin { id: "endfield-hdr", label: "RenoDX", packages: &["endfield-hdr"] }],
        "wwmi" => &[Plugin { id: "wwmi-dx12", label: "WWMI DX12", packages: &["wwmi-dx12-qaqr"] }],
        _ => &[],
    }
}

/// What is known of an installed build. Packages and logs may be of another one.
#[derive(Clone, Copy, Debug, Default)]
pub struct InstalledBuild<'a> {
    pub version: Option<&'a str>,
    pub protocols: Option<&'a [String]>,
    /// The runtime publishes which Mods are drawn.
    pub activity: Option<bool>,
}

/// Four numbers a version resource can hold; a version of three has 0 as its last one.
fn parse(version: &str) -> Option<[u32; 4]> {
    let number = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit()).then(|| part.parse::<u16>().ok()).flatten();
    let numbers: Option<Vec<u32>> = version.split('.').map(|part| number(part).map(u32::from)).collect();
    match numbers?.as_slice() {
        [a, b, c] => Some([*a, *b, *c, 0]),
        [a, b, c, d] => Some([*a, *b, *c, *d]),
        _ => None,
    }
}

impl InstalledBuild<'_> {
    /// Nothing when the build does not tell.
    pub fn supports(&self, requirement: Requirement) -> Option<bool> {
        match requirement {
            Requirement::MinimumVersion(first) => Some(parse(self.version?)? >= first),
            Requirement::Protocol(ACTIVITY) => self.activity,
            Requirement::Protocol(name) => Some(self.protocols?.iter().any(|protocol| protocol == name)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::definitions::BUILTIN_GAMES;

    fn support(loader: &str, version: &str, id: &str) -> Option<bool> {
        let feature = features(loader).into_iter().find(|feature| feature.id == id).unwrap();
        InstalledBuild { version: Some(version), ..Default::default() }.supports(feature.requirement)
    }

    #[test]
    fn a_version_supports_what_came_with_it_or_before() {
        assert_eq!(support("efmr", "1.1.0.253", "depthOfField"), Some(false));
        assert_eq!(support("efmr", "1.1.0.254", "depthOfField"), Some(true));
        assert_eq!(support("efmr", "1.10.0.1", "squadGlobalWetness"), Some(true));
        assert_eq!(support("eff", "2.0.35", "control"), Some(false));
        assert_eq!(support("eff", "2.0.35.14", "control"), Some(true));
        assert_eq!(support("eff", "unknown", "control"), None);
        let old = [String::from("preview-serve-v1")];
        let build = InstalledBuild { protocols: Some(&old), ..Default::default() };
        let mut supported = features("arknights");
        supported.retain(|feature| build.supports(feature.requirement) == Some(true));
        assert_eq!(supported.iter().map(|feature| feature.id).collect::<Vec<_>>(), ["preview"]);
    }

    #[test]
    fn every_feature_has_its_text() {
        let loaders = BUILTIN_GAMES.iter().flat_map(|game| game.loaders);
        for feature in loaders.flat_map(|loader| features(loader.id)) {
            let key = format!("capabilities.features.{}", feature.id);
            assert_ne!(crate::t!(key), key);
        }
    }
}
