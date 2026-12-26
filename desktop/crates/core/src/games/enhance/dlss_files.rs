//! What a game's own folder says about DLSS, and the DLSS 5 model a user supplies.

use std::{fs, sync::LazyLock};

use regex::Regex;

use crate::{prelude::*, system::windows::{file_version, trusted_organization}};

/// The DLSS 5 model.
pub const MODEL: &str = "nvngx_dlssnr.dll";
const NVIDIA: &str = "NVIDIA Corporation";
const MAX_DEPTH: usize = 9;
const MAX_FOLDERS: usize = 4000;

/// NVIDIA's DLSS libraries below a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DlssFiles {
    pub upscaling: Option<PathBuf>,
    pub ray_reconstruction: Option<PathBuf>,
    pub frame_generation: Option<PathBuf>,
    pub neural_rendering: Option<PathBuf>,
}

impl DlssFiles {
    fn slot(&mut self, name: &str) -> Option<&mut Option<PathBuf>> {
        Some(match name {
            "nvngx_dlss.dll" => &mut self.upscaling,
            "nvngx_dlssd.dll" => &mut self.ray_reconstruction,
            "nvngx_dlssg.dll" => &mut self.frame_generation,
            MODEL => &mut self.neural_rendering,
            _ => return None,
        })
    }
}

/// Looks for DLSS level by level, so the copy the game loads wins over one buried in a backup. Folders
/// of game content are left out: they hold no libraries and most of the files.
pub fn find_dlss(root: &Path) -> DlssFiles {
    static CONTENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:content|paks?|streamingassets|persistent|persistentdata|saved|webcaches?|anticheatexpert|crashsight.*|logs?|mods|.*\.app)$").unwrap()
    });
    let mut found = DlssFiles::default();
    let mut level = vec![root.to_owned()];
    let mut folders = 0;
    for _ in 0..=MAX_DEPTH {
        let mut next = Vec::new();
        for folder in &level {
            folders += 1;
            if folders > MAX_FOLDERS {
                return found;
            }
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                let (name, Ok(kind)) = (entry.file_name(), entry.file_type()) else { continue };
                let name = name.to_string_lossy();
                if kind.is_dir() {
                    if !CONTENT.is_match(&name) {
                        next.push(entry.path());
                    }
                } else if kind.is_file()
                    && name.as_bytes().get(..6).is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"nvngx_"))
                    && let Some(slot) = found.slot(&name.to_lowercase())
                {
                    slot.get_or_insert_with(|| entry.path());
                }
            }
        }
        if next.is_empty() {
            break;
        }
        level = next;
    }
    found
}

/// Read the Windows version resource, not the first occurrence of a byte pattern in model data.
pub(super) fn model_version(file: &Path) -> Option<String> {
    let info = file_version(file)?;
    let [major, minor, patch, build] = info.numbers;
    if !info.product_name.eq_ignore_ascii_case("NVIDIA DLSSNR") || major == 0 {
        return None;
    }
    Some(if build == 0 { format!("{major}.{minor}.{patch}") } else { info.text() })
}

pub(super) type SignerOf = fn(&Path) -> Option<String>;
pub(super) const SIGNER_OF: SignerOf = trusted_organization;

pub(super) fn inspect_model(file: &Path, signer_of: SignerOf, version_of: fn(&Path) -> Option<String>) -> Result<String> {
    let version = version_of(file).with_context(|| t!("backend.enhance.model.notModel"))?;
    ensure!(
        signer_of(file).is_some_and(|organization| organization.eq_ignore_ascii_case(NVIDIA)),
        t!("backend.enhance.model.notSigned")
    );
    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dlss_is_found_in_a_plug_in_folder_and_not_in_game_content() {
        let folder = tempfile::tempdir().unwrap();
        let write = |path: &str| {
            let file = folder.path().join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, "x").unwrap();
            file
        };
        let plugin = write("Engine/Plugins/Runtime/Nvidia/DLSS/Binaries/ThirdParty/Win64/nvngx_dlss.dll");
        write("Client/Content/nvngx_dlssg.dll");
        assert_eq!(find_dlss(folder.path()), DlssFiles { upscaling: Some(plugin), ..Default::default() });
        let near = write("Client/Binaries/NVNGX_DLSS.dll");
        assert_eq!(find_dlss(folder.path()).upscaling, Some(near));
        assert_eq!(find_dlss(Path::new("")), DlssFiles::default());
    }
}
