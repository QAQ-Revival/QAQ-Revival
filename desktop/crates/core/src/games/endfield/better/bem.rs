//! BEM v1 keeps a JSON manifest before the chunk directory. Meshes and textures stay on disk.

use std::{collections::BTreeSet, fs, io::{BufReader, Read}};

use crate::prelude::*;

#[derive(Debug)]
pub(super) struct Package {
    pub path: PathBuf,
    pub id: String,
    target: String,
    legacy: bool,
    resources: BTreeSet<String>,
}

impl Package {
    pub fn overlaps(&self, other: &Self) -> bool {
        self.id == other.id
            || (self.legacy && other.legacy && self.target == other.target)
            || !self.resources.is_disjoint(&other.resources)
    }
}

fn invalid() -> Error {
    Error::msg(t!("desktop.better.invalid"))
}

fn identifier(field: &Value) -> Result<&str> {
    let value = field.as_str().ok_or_else(invalid)?;
    ensure!(
        value.len() <= 96
            && value.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            && value.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c)),
        invalid()
    );
    Ok(value)
}

fn read(path: &Path) -> Result<Package> {
    let mut file = fs::File::open(path)?;
    let mut header = [0; 40];
    file.read_exact(&mut header).map_err(|_| invalid())?;
    let minor = u16::from_le_bytes([header[10], header[11]]);
    let size = u64::from_le_bytes(header[16..24].try_into()?);
    let length = u64::from_le_bytes(header[24..32].try_into()?);
    let chunks = u32::from_le_bytes(header[32..36].try_into()?);
    ensure!(
        &header[..8] == b"BEM\0PKG\0"
            && header[8..10] == [1, 0]
            && minor <= 6
            && header[12..16] == 40u32.to_le_bytes()
            && header[36..] == [0; 4]
            && size == file.metadata()?.len()
            && size <= 2 << 30
            && (1..=4 << 20).contains(&length)
            && chunks <= if minor < 2 { 4096 } else { 16384 }
            && 40 + length + u64::from(chunks) * 32 <= size,
        invalid()
    );
    let manifest: Value = serde_json::from_reader(BufReader::new(file.take(length))).map_err(|_| invalid())?;
    ensure!(manifest["name"].is_string(), invalid());
    let target = &manifest["target"];
    ensure!(
        manifest["schema"] == 1 && target["platform"] == "windows-x64",
        invalid()
    );
    let id = identifier(&manifest["package_id"])?.to_owned();
    let mut resources = BTreeSet::new();
    let owner = if let Some(entries) = target.get("resources") {
        let kind = identifier(&target["kind"])?;
        let entries = entries.as_array().ok_or_else(invalid)?;
        ensure!(
            matches!(kind, "character" | "weapon") && (1..=32).contains(&entries.len()),
            invalid()
        );
        for entry in entries {
            let platforms = entry["platforms"].as_array().ok_or_else(invalid)?;
            if platforms.iter().any(|platform| platform == "windows-x64") {
                ensure!(resources.insert(identifier(&entry["name"])?.to_owned()), invalid());
            }
        }
        ensure!(!resources.is_empty(), t!("desktop.better.noWindows"));
        format!("{kind}:{}", identifier(&target["id"])?)
    } else {
        for key in ["world_resource", "ui_resource"] {
            ensure!(resources.insert(identifier(&target[key])?.to_owned()), invalid());
        }
        format!("character:{}", identifier(&target["character_id"])?)
    };
    Ok(Package {
        id,
        path: path.into(),
        target: owner,
        legacy: minor < 4,
        resources,
    })
}

pub(super) fn packages(folder: &Path) -> Result<Vec<Package>> {
    let mut packages = Vec::new();
    for entry in walkdir::WalkDir::new(folder).follow_root_links(false) {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type().is_file() && path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("bem")) {
            let package = read(path).with_context(|| path.display().to_string())?;
            verify(&packages, &package)?;
            packages.push(package);
        }
    }
    Ok(packages)
}

pub(super) fn verify(existing: &[Package], package: &Package) -> Result<()> {
    if let Some(other) = existing.iter().find(|other| other.overlaps(package)) {
        bail!(t!("desktop.better.conflict", first = other.id, second = package.id));
    }
    Ok(())
}

pub(super) fn check_external(path: &Path, managed: &[Package]) -> Result<()> {
    if path.is_file()
        && let Ok(other) = read(path)
    {
        verify(managed, &other)?;
    }
    Ok(())
}
