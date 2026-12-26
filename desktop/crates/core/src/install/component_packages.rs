//! The components the organization forks release by themselves, and what makes a folder one of them.

use std::{fs, sync::LazyLock};

use super::{
    component_updates::{ComponentPackage, ComponentUpdates, PackageKind},
    github::Hosts,
    mi_forks::{self, Bundle, EFMR_MARK, RuntimeBackend, contains_wide, is_xxmi_fork, pe_version, runtime_backend},
};
use crate::{prelude::*, runtime::data_paths};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Component {
    XxmiRuntime,
    EfmiCore,
    Efmr,
    XxmiRuntimeVulkan,
    WwmiDx12,
    Eff,
    EndfieldHdr,
}

const RUNTIME: &str = "d3d11.dll";

fn numbered(bundle: &Bundle) -> Option<String> {
    bundle.manifest.version.clone()
}

fn is_backend(bundle: &Bundle, backend: &str) -> bool {
    bundle.manifest.other.get("backend").is_some_and(|value| value == backend)
}

/// A downloaded DLL has to be a build of the fork with the number its manifest gives.
fn is_runtime(bundle: &Bundle, downloaded: bool) -> bool {
    mi_forks::is_runtime_package(bundle)
        && (!downloaded
            || bundle.read(RUNTIME).is_some_and(|bytes| {
                is_xxmi_fork(&bytes)
                    && runtime_backend(&bytes) == RuntimeBackend::Dx11
                    && pe_version(&bytes) == bundle.manifest.version
            }))
}

fn is_vulkan_runtime(bundle: &Bundle, downloaded: bool) -> bool {
    let is_build = |bytes: Vec<u8>| is_xxmi_fork(&bytes) && runtime_backend(&bytes) == RuntimeBackend::Vulkan;
    is_backend(bundle, "vulkan") && (!downloaded || bundle.read(RUNTIME).is_some_and(is_build))
}

fn is_core(bundle: &Bundle, _downloaded: bool) -> bool {
    let other = &bundle.manifest.other;
    let version = other.get("official").and_then(|official| official.get("version")).and_then(Value::as_str);
    version.is_some_and(|version| !version.is_empty()) && other.get("compatibleFiles").is_some_and(|files| !files.is_null())
}

fn is_efmr(bundle: &Bundle, _downloaded: bool) -> bool {
    is_backend(bundle, "vulkan-native")
        && bundle.manifest.other.get("vendor").is_some_and(|vendor| vendor == "nvidia")
        && bundle.manifest.version.as_ref().is_some_and(|version| !version.is_empty())
        && bundle.read("efmr.dll").is_some_and(|bytes| contains_wide(&bytes, EFMR_MARK))
}

impl Component {
    pub const ALL: [Self; 7] = [
        Self::XxmiRuntime,
        Self::EfmiCore,
        Self::Efmr,
        Self::XxmiRuntimeVulkan,
        Self::WwmiDx12,
        Self::Eff,
        Self::EndfieldHdr,
    ];

    pub fn kind(self) -> &'static PackageKind {
        match self {
            Self::XxmiRuntime => &PackageKind {
                name: "xxmi-runtime",
                label: "XXMI Runtime",
                repository: "XXMI-Libs-Package",
                files: &[RUNTIME],
                accepts: is_runtime,
                version: |bundle| pe_version(&fs::read(bundle.files.get(RUNTIME)?).ok()?),
            },
            Self::EfmiCore => &PackageKind {
                name: "efmi-core",
                label: "EFMI Core",
                repository: "EFMI-Package",
                files: &[],
                accepts: is_core,
                version: numbered,
            },
            Self::Efmr => &PackageKind {
                name: "efmr",
                label: "EFMR",
                repository: "EFMR",
                files: &["efmr.dll", "EFMRLoader.exe"],
                accepts: is_efmr,
                version: numbered,
            },
            Self::XxmiRuntimeVulkan => &PackageKind {
                name: "xxmi-runtime-vulkan",
                label: "XXMI Runtime (Vulkan)",
                repository: "XXMI-Libs-Vulkan",
                files: &[RUNTIME],
                accepts: is_vulkan_runtime,
                version: numbered,
            },
            Self::WwmiDx12 => &PackageKind {
                name: "wwmi-dx12-qaqr",
                label: "WWMI DX12",
                repository: "wwmi-dx12",
                files: &["wwmi_dx12.addon64"],
                accepts: |_, _| true,
                version: numbered,
            },
            Self::Eff => &PackageKind {
                name: "eff",
                label: "EFF",
                repository: "EFF",
                files: &["EFFLoader.exe", "plugin/eff.dll"],
                accepts: |_, _| true,
                version: numbered,
            },
            Self::EndfieldHdr => &PackageKind {
                name: "endfield-hdr",
                label: "Endfield HDR",
                repository: "renodx",
                files: &["dxgi.dll", "renodx-endfield.addon64"],
                accepts: |_, _| true,
                version: numbered,
            },
        }
    }

    /// The name of its package: the folder below `local-components` and below [`downloads_folder`].
    pub fn package_name(self) -> &'static str {
        self.kind().name
    }
}

/// Where downloaded packages are kept, as `<package name>/<source commit>`.
pub fn downloads_folder() -> PathBuf {
    data_paths::loader_data_root("Components")
}

fn updates(component: Component) -> &'static ComponentUpdates {
    static MADE: LazyLock<Vec<ComponentUpdates>> = LazyLock::new(|| {
        let make = |component: Component| {
            let name = component.package_name();
            let (shipped, store) = (paths::components_dir().join(name), downloads_folder().join(name));
            ComponentUpdates::new(component.kind(), shipped, store, Hosts::default())
        };
        Component::ALL.into_iter().map(make).collect()
    });
    // `ALL` lists the components in the order they are declared.
    &MADE[component as usize]
}

/// The package of a component, one object for the life of the program.
pub fn component_package(component: Component) -> &'static dyn ComponentPackage {
    updates(component)
}

/// The package in use, and whether it is a downloaded release instead of the copy shipped with the manager.
pub fn active_package(component: Component) -> Result<(Bundle, bool)> {
    updates(component).choose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::component_updates::tests::{Github, Package, package};

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    /// The least a package holds to be taken for its component, with the number it ships under and a later one.
    fn sample(component: Component) -> (Vec<(&'static str, Vec<u8>)>, Value, [&'static str; 2]) {
        let mark = mi_forks::VULKAN_MARK;
        match component {
            Component::XxmiRuntime => unreachable!("tested with the updates themselves"),
            Component::Efmr => (
                vec![("efmr.dll", wide(EFMR_MARK)), ("EFMRLoader.exe", b"loader".into()), ("Core/EFMI/main.ini", b"core".into())],
                json!({ "backend": "vulkan-native", "vendor": "nvidia" }),
                ["1.1.0.1", "1.1.0.2"],
            ),
            Component::EfmiCore => (
                vec![("Core/EFMI/MergedSkeleton.ini", b"ini".into())],
                json!({ "official": { "version": "1.5.0", "files": [] }, "compatibleFiles": {} }),
                ["1.5.0.4", "1.5.0.5"],
            ),
            // Its upstream went from 1.3.4-nhd.N to numbers of its own.
            Component::XxmiRuntimeVulkan => (
                vec![(RUNTIME, wide(&format!("https://github.com/Mira-Tools/XXMI-Libs-Vulkan {mark}"))), ("dxcompiler.dll", b"dxc".into())],
                json!({ "backend": "vulkan" }),
                ["1.3.4-nhd.44.76", "2.0.0.77"],
            ),
            Component::WwmiDx12 => {
                (vec![("wwmi_dx12.addon64", b"add-on".into())], json!({}), ["2026.11.2.5", "2026.11.3.1"])
            }
            Component::Eff => (
                vec![("EFFLoader.exe", b"loader".into()), ("plugin/eff.dll", b"eff".into())],
                json!({}),
                ["2.0.14.9", "2.0.15.1"],
            ),
            Component::EndfieldHdr => (
                vec![("dxgi.dll", b"ReShade".into()), ("renodx-endfield.addon64", b"RenoDX".into())],
                json!({}),
                ["0.1.0.3", "0.1.0.4"],
            ),
        }
    }

    fn packed(component: Component, version: Option<&str>, commit: char, files: Option<Vec<(&str, Vec<u8>)>>) -> Package {
        let (own, extra, _) = sample(component);
        package(component.kind().repository, version, commit, files.unwrap_or(own), extra)
    }

    struct Fixture {
        folder: tempfile::TempDir,
        github: Github,
        updates: ComponentUpdates,
        name: &'static str,
    }

    fn fixture(component: Component) -> Fixture {
        let (folder, github, name) = (tempfile::tempdir().unwrap(), Github::start(), component.package_name());
        let root = paths::resolve(folder.path());
        let updates = ComponentUpdates::new(component.kind(), root.join("shipped"), root.join("store"), github.hosts());
        Fixture { folder, github, updates, name }
    }

    impl Fixture {
        fn ship(&self, package: &Package) {
            package.write(&self.folder.path().join("shipped"));
        }
        fn release(&self, package: &Package) {
            self.github.release(self.name, package);
        }
        fn active(&self) -> (Option<String>, bool) {
            let (bundle, downloaded) = self.updates.choose().unwrap();
            (bundle.manifest.version, downloaded)
        }
    }

    #[test]
    fn every_component_takes_a_later_release_until_the_manager_ships_it() {
        for component in Component::ALL {
            assert_eq!(updates(component).kind().name, component.package_name());
            if component == Component::XxmiRuntime {
                continue;
            }
            let (.., [held, next]) = sample(component);
            let test = fixture(component);
            test.ship(&packed(component, Some(held), 'a', None));
            assert_eq!(test.active(), (Some(held.into()), false), "{component:?}");
            test.release(&packed(component, Some(next), 'b', None));
            test.updates.check(true);
            let state = test.updates.state(Some(held));
            assert_eq!((state.error, state.latest.as_deref()), (None, Some(next)), "{component:?}");
            assert!(state.update_available);
            test.updates.update(Some(held)).unwrap();
            assert_eq!(test.active(), (Some(next.into()), true), "{component:?}");
            assert!(!test.updates.state(Some(next)).update_available);
            test.ship(&packed(component, Some(next), 'b', None));
            assert_eq!(test.active(), (Some(next.into()), false), "{component:?}");
        }
    }

    #[test]
    fn a_download_that_is_not_the_component_it_claims_to_be_never_replaces_the_shipped_copy() {
        use Component::*;
        let dll = |text: String| vec![(RUNTIME, wide(&text))];
        let vulkan = mi_forks::VULKAN_MARK;
        let cases: [(Component, Vec<(&str, Vec<u8>)>); 6] = [
            // A DX11 build under the Vulkan runtime's name, and one that is not a build of the fork.
            (XxmiRuntimeVulkan, dll(mi_forks::FORK_MARK.into())),
            (XxmiRuntimeVulkan, dll(vulkan.into())),
            // EFMR without its loader, and the native runtime from before EFMR under the new name.
            (Efmr, vec![("efmr.dll", wide(EFMR_MARK))]),
            (Efmr, vec![("efmr.dll", wide(mi_forks::NATIVE_VULKAN_MARK)), ("EFMRLoader.exe", b"loader".into())]),
            (Eff, vec![("plugin/eff.dll", b"eff alone".into())]),
            (EndfieldHdr, vec![("dxgi.dll", b"ReShade alone".into())]),
        ];
        for (component, files) in cases {
            let (.., [held, next]) = sample(component);
            let test = fixture(component);
            test.ship(&packed(component, Some(held), 'a', None));
            test.release(&packed(component, Some(next), 'b', Some(files)));
            test.updates.check(true);
            assert!(test.updates.state(Some(held)).update_available, "{component:?}");
            let error = test.updates.update(Some(held)).unwrap_err();
            assert_eq!(error_code(&error), Some("invalidPackage"), "{component:?}");
            assert_eq!(test.active(), (Some(held.into()), false), "{component:?}");
            let left: Vec<_> = fs::read_dir(test.folder.path().join("store")).unwrap().flatten().collect();
            assert_eq!(left.len(), 1, "only the catalog is left");
        }
    }

    #[test]
    fn a_shipped_copy_without_a_number_serves_and_any_release_is_newer() {
        let test = fixture(Component::Eff);
        test.ship(&packed(Component::Eff, None, 'a', None));
        assert_eq!(test.active(), (None, false));
        test.release(&packed(Component::Eff, Some("2.0.14.9"), 'b', None));
        test.updates.check(true);
        test.updates.update(None).unwrap();
        assert_eq!(test.active(), (Some("2.0.14.9".into()), true));
    }
}
