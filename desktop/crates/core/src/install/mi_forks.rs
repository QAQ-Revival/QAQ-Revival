//! The files of loader components: what a build is, reading a package, replacing files.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use memchr::memmem;
use sha2::{Digest, Sha256};

use crate::{json_store, prelude::*};

/// Every build of the forks names its repository in the version resource.
/// The DX11 fork is XXMI-Libs-Package, the Vulkan one XXMI-Libs-Vulkan.
pub const FORK_MARK: &str = "Mira-Tools/XXMI-Libs-";
const LEGACY_FORK_MARK: &str = "QAQ-Revival/XXMI-Libs-";
/// Only builds with the Vulkan backend read this setting, whichever branch or release they came from.
pub const VULKAN_MARK: &str = "extended_rendering";
/// The native Vulkan runtime as EFMI's `d3d11.dll`, before it became EFMR. Known so it can be moved out.
pub const NATIVE_VULKAN_MARK: &str = "QAQ-Revival/EF-Vulkan-Libs";
pub const EFMR_MARK: &str = "QAQ-Revival/EFMR";

/// Error codes of this module, `settings.mi.fork.<code>`.
pub const INVALID_BUNDLE: &str = "invalidBundle";
pub const BUNDLE_MISSING: &str = "bundleMissing";
pub const WRITE_FAILED: &str = "writeFailed";

fn failure(code: &'static str) -> Error {
    coded(code, t!(format!("settings.mi.fork.{code}")))
}

/// Whether a program holds `text` as UTF-16, the form of its resources and wide literals.
pub fn contains_wide(bytes: &[u8], text: &str) -> bool {
    let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    memmem::find(bytes, &wide).is_some()
}

/// The version script embeds the Git remote at build time. Installed DLLs may predate the organization rename.
pub fn is_xxmi_fork(bytes: &[u8]) -> bool {
    contains_wide(bytes, FORK_MARK) || contains_wide(bytes, LEGACY_FORK_MARK)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuntimeBackend {
    #[serde(rename = "dx11")]
    Dx11,
    /// The DX12 bridge, whose package kept this name.
    #[serde(rename = "vulkan")]
    Vulkan,
    #[serde(rename = "vulkan-native")]
    VulkanNative,
}

pub fn runtime_backend(bytes: &[u8]) -> RuntimeBackend {
    if contains_wide(bytes, NATIVE_VULKAN_MARK) {
        RuntimeBackend::VulkanNative
    } else if contains_wide(bytes, VULKAN_MARK) {
        RuntimeBackend::Vulkan
    } else {
        RuntimeBackend::Dx11
    }
}

/// The four numbers at `offset` bytes behind the start of the fixed version information.
/// `FILEVERSION` is at 8 and `PRODUCTVERSION` at 16.
pub fn version_numbers(bytes: &[u8], offset: usize) -> Option<[u16; 4]> {
    let start = memmem::find(bytes, &[0xbd, 0x04, 0xef, 0xfe])? + offset;
    let word = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    Some([word(start + 2)?, word(start)?, word(start + 6)?, word(start + 4)?])
}

/// The file version of a DLL or program.
pub fn pe_version(bytes: &[u8]) -> Option<String> {
    version_numbers(bytes, 8).map(|parts| parts.map(|part| part.to_string()).join("."))
}

pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The digest of a file, or nothing when it cannot be read.
pub fn file_sha256(file: &Path) -> Option<String> {
    crate::support::hash::sha256_file(file).ok()
}

/// Refuses a path that goes through a link, which could lead the write elsewhere.
pub fn ensure_plain(file: &Path) -> Result<()> {
    let file = paths::resolve(file);
    // The root itself cannot be a link.
    for current in file.ancestors().filter(|folder| folder.parent().is_some()) {
        if fs::symlink_metadata(current).is_ok_and(|data| data.file_type().is_symlink()) {
            return Err(failure(INVALID_BUNDLE));
        }
    }
    Ok(())
}

/// Writes a file in one step through a temporary one beside it. No contents removes the file.
pub fn write_atomic(file: &Path, contents: Option<&[u8]>) -> Result<()> {
    ensure_plain(file)?;
    let Some(contents) = contents else {
        return match fs::remove_file(file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        };
    };
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut temporary = file.as_os_str().to_owned();
    temporary.push(format!(".qaqr-update-{}", uuid::Uuid::new_v4()));
    let temporary = PathBuf::from(temporary);
    let result = fs::write(&temporary, contents).and_then(|()| fs::rename(&temporary, file));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    Ok(result?)
}

/// One file of [`replace_files`]. No contents removes it.
#[derive(Clone, Debug)]
pub struct Replacement {
    pub relative: String,
    pub contents: Option<Vec<u8>>,
}

impl Replacement {
    pub fn write(relative: impl Into<String>, contents: Vec<u8>) -> Self {
        Self { relative: relative.into(), contents: Some(contents) }
    }
    pub fn remove(relative: impl Into<String>) -> Self {
        Self { relative: relative.into(), contents: None }
    }
}

/// Replaces files below `root` and puts all of them back when one fails. What they held before is
/// kept in memory only: a crash mid-way leaves a mixed set, which status reports and a repeat repairs.
pub fn replace_files(root: &Path, plans: &[Replacement]) -> Result<()> {
    let mut written: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
    let result = plans.iter().try_for_each(|plan| -> Result<()> {
        let target = root.join(&plan.relative);
        let before = if target.exists() { Some(fs::read(&target)?) } else { None };
        written.push((target.clone(), before));
        write_atomic(&target, plan.contents.as_deref())?;
        ensure!(file_sha256(&target) == plan.contents.as_deref().map(sha256), "{}", target.display());
        Ok(())
    });
    result.map_err(|error| {
        warn!("replacing files below {}: {error:#}", root.display());
        for (target, before) in written.iter().rev() {
            // What stays behind is reported by the component's status.
            let _ = write_atomic(target, before.as_deref());
        }
        failure(WRITE_FAILED)
    })
}

/// `component.json` of a package. Fields only one component has are in `other`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub source: String,
    pub source_commit: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub local_build: bool,
    /// Digests by path relative to the package.
    pub files: BTreeMap<String, String>,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Manifest {
    /// The first 12 characters of the source commit, as pages show it.
    pub fn build(&self) -> String {
        self.source_commit.chars().take(12).collect()
    }
}

/// A package on disk whose files match its manifest.
#[derive(Clone, Debug, Default)]
pub struct Bundle {
    pub manifest: Manifest,
    /// The files by the path the manifest gives them.
    pub files: BTreeMap<String, PathBuf>,
}

impl Bundle {
    pub fn read(&self, relative: &str) -> Option<Vec<u8>> {
        fs::read(self.files.get(relative)?).ok()
    }
}

/// Whether a text is lower-case hexadecimal of this length, the form of digests and commits.
pub fn is_hex(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The error for a package that is not there.
pub fn missing_bundle() -> Error {
    failure(BUNDLE_MISSING)
}

/// The folder of a package shipped with the manager, `local-components/<name>`.
pub fn bundle_directory(name: &str) -> Result<PathBuf> {
    let directory = paths::components_dir().join(name);
    if directory.join("component.json").exists() { Ok(directory) } else { Err(missing_bundle()) }
}

/// The address the manifest of a package names for a repository on GitHub.
pub fn source_of(repository: &str) -> String {
    format!("https://github.com/Mira-Tools/{repository}")
}

/// An existing package may predate the organization rename. Its repository must still match exactly.
pub fn matches_source(actual: &str, expected: &str) -> bool {
    actual == expected
        || matches!(
            (actual.strip_prefix("https://github.com/QAQ-Revival/"), expected.strip_prefix("https://github.com/Mira-Tools/")),
            (Some(old), Some(new)) if old == new
        )
}

pub fn load_bundle_at(directory: &Path, repository: &str) -> Result<Bundle> {
    load_package(directory, &source_of(repository))
}

/// Whether a package holds a runtime this manager can use, with the official builds it takes the place of.
pub fn is_runtime_package(bundle: &Bundle) -> bool {
    let other = &bundle.manifest.other;
    other.get("activityProtocol").is_some_and(|protocol| protocol == 1)
        && other.get("compatibleRuntimeHashes").is_some_and(Value::is_array)
        && bundle.files.contains_key("d3d11.dll")
}

/// Reads a package whose manifest names `source`, the address of the repository it was built from.
pub fn load_package(directory: &Path, source: &str) -> Result<Bundle> {
    let directory = paths::resolve(directory);
    ensure_plain(&directory)?;
    let invalid = || failure(INVALID_BUNDLE);
    let manifest: Manifest = json_store::read(&directory.join("component.json"))?;
    if !matches_source(&manifest.source, source) || !is_hex(&manifest.source_commit, 40) {
        return Err(invalid());
    }
    let mut files = BTreeMap::new();
    for (relative, digest) in &manifest.files {
        let file = paths::resolve(directory.join(relative));
        if file == directory || !file.starts_with(&directory) || !is_hex(digest, 64) {
            return Err(invalid());
        }
        ensure_plain(&file)?;
        if file_sha256(&file).as_ref() != Some(digest) {
            return Err(invalid());
        }
        files.insert(relative.clone(), file);
    }
    Ok(Bundle { manifest, files })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_replacement_puts_every_file_back() {
        let folder = tempfile::tempdir().unwrap();
        let root = paths::resolve(folder.path());
        fs::write(root.join("a.dll"), "old").unwrap();
        fs::create_dir(root.join("taken")).unwrap();
        let plans = [
            Replacement::write("a.dll", b"new".to_vec()),
            Replacement::write("sub/b.dll", b"new".to_vec()),
            Replacement::write("taken", b"new".to_vec()),
        ];
        assert_eq!(error_code(&replace_files(&root, &plans).unwrap_err()), Some(WRITE_FAILED));
        assert_eq!(fs::read(root.join("a.dll")).unwrap(), b"old");
        assert!(!root.join("sub/b.dll").exists());
        replace_files(&root, &[Replacement::write("a.dll", b"new".to_vec()), Replacement::remove("gone.dll")]).unwrap();
        assert_eq!(fs::read(root.join("a.dll")).unwrap(), b"new");
    }

    #[test]
    fn a_package_counts_only_while_its_files_match() {
        let folder = tempfile::tempdir().unwrap();
        let write = |source: &str| {
            fs::write(folder.path().join("x.dll"), "contents").unwrap();
            let manifest = json!({ "source": source, "sourceCommit": "c".repeat(40), "version": "1.2.3.4",
                "backend": "vulkan", "files": { "x.dll": sha256(b"contents") } });
            fs::write(folder.path().join("component.json"), manifest.to_string()).unwrap();
        };
        write("https://github.com/QAQ-Revival/EFF");
        assert!(load_bundle_at(folder.path(), "EFF").is_ok());
        assert!(load_bundle_at(folder.path(), "EFMR").is_err());
        write("https://github.com/Mira-Tools/EFF");
        let bundle = load_bundle_at(folder.path(), "EFF").unwrap();
        assert_eq!((bundle.manifest.build().as_str(), &bundle.manifest.other["backend"]), ("cccccccccccc", &json!("vulkan")));
        assert_eq!(bundle.read("x.dll").unwrap(), b"contents");
        fs::write(folder.path().join("x.dll"), "tampered").unwrap();
        assert!(load_bundle_at(folder.path(), "EFF").is_err());
        write("https://github.com/elsewhere/EFF");
        assert!(load_bundle_at(folder.path(), "EFF").is_err());
    }

    #[test]
    fn xxmi_version_resources_identify_both_organization_names() {
        for repo in ["XXMI-Libs-Package", "XXMI-Libs-Vulkan"] {
            for owner in ["Mira-Tools", "QAQ-Revival", "other"] {
                let url = format!("https://github.com/{owner}/{repo}");
                let bytes: Vec<u8> = url.encode_utf16().flat_map(u16::to_le_bytes).collect();
                assert_eq!(is_xxmi_fork(&bytes), owner != "other", "{url}");
            }
        }
    }

    #[test]
    fn a_runtime_tells_its_version_and_backend() {
        let mut bytes = b"MZ".to_vec();
        for word in [0xfeef04bd_u32, 0x10000, 0x10001, 0x105, 0x20000, 0xc0006] {
            bytes.extend(word.to_le_bytes());
        }
        assert_eq!(pe_version(&bytes).as_deref(), Some("1.1.0.261"));
        assert_eq!(version_numbers(&bytes, 16), Some([2, 0, 12, 6]));
        assert_eq!(pe_version(b"nothing"), None);
        assert_eq!(runtime_backend(&bytes), RuntimeBackend::Dx11);
        bytes.extend("extended_rendering".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(runtime_backend(&bytes), RuntimeBackend::Vulkan);
    }
}
