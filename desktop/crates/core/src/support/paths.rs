//! Where things are.
//!
//! | | installed | from the build folder |
//! | --- | --- | --- |
//! | [`profile_dir`] | `%APPDATA%\QAQ-Revival` | `desktop\target\dev-profile`, never the user's; `QAQR_USER_DATA` names another |
//! | [`data_root`] | `<install>\data` | `desktop\target\dev-data`; tests set `QAQR_DATA_DIR` |
//! | [`resources_dir`] | `<install>\resources` | `runtime-resources` of the repository |
//! | [`components_dir`] | `<install>\local-components` | `local-components` of the repository |

use std::{
    env,
    path::{Component, Path, PathBuf},
    sync::OnceLock,
};

/// The repository when running from `desktop\target`, or nothing for an installed manager.
pub fn repository() -> Option<&'static Path> {
    static REPOSITORY: OnceLock<Option<PathBuf>> = OnceLock::new();
    REPOSITORY
        .get_or_init(|| {
            let executable = env::current_exe().ok()?;
            let target = executable.ancestors().find(|folder| folder.ends_with("target"))?;
            let desktop = target.parent()?;
            if desktop.join("crates").is_dir() { desktop.parent().map(Path::to_path_buf) } else { None }
        })
        .as_deref()
}

pub fn install_dir() -> &'static Path {
    static INSTALL: OnceLock<PathBuf> = OnceLock::new();
    INSTALL.get_or_init(|| {
        env::current_exe().ok().and_then(|file| file.parent().map(Path::to_path_buf)).unwrap_or_default()
    })
}

fn overridden(names: &[&str]) -> Option<PathBuf> {
    names.iter().find_map(|name| env::var_os(name).filter(|value| !value.is_empty())).map(resolve)
}

/// Tests get folders of their own; see `support::testing`.
#[cfg(test)]
fn overridden_or_test(names: &[&str], folder: &str) -> Option<PathBuf> {
    overridden(names).or_else(|| Some(super::testing::run_folder().join(folder)))
}
#[cfg(not(test))]
fn overridden_or_test(names: &[&str], _folder: &str) -> Option<PathBuf> {
    overridden(names)
}

/// Settings and small state files, Electron's `userData`.
pub fn profile_dir() -> &'static Path {
    static PROFILE: OnceLock<PathBuf> = OnceLock::new();
    PROFILE.get_or_init(|| {
        overridden_or_test(&["QAQR_USER_DATA", "QAQM_USER_DATA"], "profile")
            .unwrap_or_else(|| match repository() {
                // A program on trial repairs and migrates what it finds, which must not be the user's.
                Some(repository) => repository.join("desktop/target/dev-profile"),
                None => PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join("QAQ-Revival"),
            })
    })
}

/// Mods and loader data.
pub fn data_root() -> &'static Path {
    static DATA: OnceLock<PathBuf> = OnceLock::new();
    DATA.get_or_init(|| {
        overridden_or_test(&["QAQR_DATA_DIR"], "data").unwrap_or_else(|| match repository() {
            Some(repository) => repository.join("desktop/target/dev-data"),
            None => install_dir().join("data"),
        })
    })
}

/// Files shipped with the manager, Electron's `process.resourcesPath`.
pub fn resources_dir() -> &'static Path {
    static RESOURCES: OnceLock<PathBuf> = OnceLock::new();
    RESOURCES.get_or_init(|| {
        overridden(&["QAQR_RESOURCES_DIR"]).unwrap_or_else(|| match repository() {
            Some(repository) => repository.join("runtime-resources"),
            None => install_dir().join("resources"),
        })
    })
}

/// A helper program shipped with the manager. An installation has them where Electron managers had theirs: the
/// updater of those accepts no other place, and shortcuts in Steam name the bridge there.
pub fn helper_program(name: &str) -> PathBuf {
    if let Some(repository) = repository() {
        let built = repository.join("build/helpers").join(name);
        if built.is_file() {
            return built;
        }
    }
    let installed = resources_dir().join(r"app\resources").join(name);
    if installed.is_file() { installed } else { resources_dir().join(name) }
}

/// Loader packages shipped with the manager.
pub fn components_dir() -> &'static Path {
    static COMPONENTS: OnceLock<PathBuf> = OnceLock::new();
    COMPONENTS.get_or_init(|| {
        overridden(&["QAQR_COMPONENTS_DIR"]).unwrap_or_else(|| match repository() {
            Some(repository) => repository.join("local-components"),
            None => install_dir().join("local-components"),
        })
    })
}

/// Node's `path.resolve`: absolute, without `.` and `..`, with backslashes. Does not touch the disk.
pub fn resolve(path: impl AsRef<Path>) -> PathBuf {
    let path = path.as_ref();
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut output = PathBuf::new();
    for part in absolute.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                output.pop();
            }
            part => output.push(part),
        }
    }
    output
}

/// A path in the form paths are compared in: resolved and in lower case. Empty for an empty path.
pub fn comparable(path: impl AsRef<Path>) -> String {
    let path = path.as_ref();
    let text = path.to_string_lossy();
    if text.trim().is_empty() { String::new() } else { resolve(text.trim()).to_string_lossy().to_lowercase() }
}

pub fn same(left: impl AsRef<Path>, right: impl AsRef<Path>) -> bool {
    let left = comparable(left);
    !left.is_empty() && left == comparable(right)
}

/// True for the folder itself and for everything below it.
pub fn is_inside(path: impl AsRef<Path>, folder: impl AsRef<Path>) -> bool {
    let (path, folder) = (comparable(path), comparable(folder));
    if path.is_empty() || folder.is_empty() {
        return false;
    }
    path == folder || path.starts_with(&format!("{}\\", folder.trim_end_matches('\\')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_ignores_case_and_dots() {
        assert!(same(r"C:\Games\Mods\", r"c:/games/x/../mods"));
        assert!(is_inside(r"C:\Games\Mods\A", r"c:\games\mods"));
        assert!(!is_inside(r"C:\Games\ModsBackup", r"C:\Games\Mods"));
        assert!(!same("", ""));
    }
}
