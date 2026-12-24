//! A Mod packed into a file that plays as a video, and logs saved for a report.

use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{BufWriter, Write, copy},
};

use crate::{
    archives::disguised::{self, DIRECT_7Z_THRESHOLD, MAGIC, PASSWORD},
    dialogs,
    prelude::*,
    support::logger,
    system::{files::open_path, windows::desktop_folder},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedMod {
    pub output_path: PathBuf,
    pub size: u64,
}

/// Asks where to save and packs the Mod. Nothing when the user closed the dialog.
pub fn export_encrypted_mod(mod_path: &Path, mod_name: &str) -> Result<Option<ExportedMod>> {
    ensure!(mod_path.is_dir(), t!("backend.developer.export.modFolderMissing"));
    let folder_name = mod_path.file_name().unwrap_or_default().to_string_lossy();
    let name = if mod_name.is_empty() { &folder_name } else { mod_name };
    // A title may hold characters no file can have.
    let name = file_name(name);
    let output = dialogs::save_file(&dialogs::PickOptions {
        title: t!("backend.developer.export.exportEncryptedMod"),
        default_path: Some(desktop_folder().join(format!("{name}.mp4"))),
        filters: vec![dialogs::FileFilter {
            name: t!("backend.developer.export.disguisedVideoFilter"),
            extensions: vec!["mp4".into()],
        }],
    });
    let Some(output) = output else { return Ok(None) };
    let size = pack(mod_path, &name, &output)?;
    info!("exported {} to {} ({size} bytes)", mod_path.display(), output.display());
    Ok(Some(ExportedMod { output_path: output, size }))
}

/// Writes the layout [`disguised`] describes. The archives grow beside the output, which has to
/// have room for the Mod anyway.
fn pack(mod_path: &Path, name: &str, output: &Path) -> Result<u64> {
    let folder = output.parent().unwrap_or(output).join(format!(".qaqm-export-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&folder)?;
    let result = pack_in(&folder, mod_path, name, output);
    let _ = fs::remove_dir_all(&folder);
    if result.is_err() {
        // Half a file would pass for a video.
        let _ = fs::remove_file(output);
    }
    result
}

fn pack_in(folder: &Path, mod_path: &Path, name: &str, output: &Path) -> Result<u64> {
    let size = disguised::folder_size(mod_path);
    let video = disguised::pick_cover_video(size.bytes);
    let source = disguised::archive_source(mod_path);
    let direct = size.bytes >= DIRECT_7Z_THRESHOLD;
    let password = format!("-p{PASSWORD}");
    let archive_name = format!("{name}.7z");
    let archive = folder.join(&archive_name);
    let run = |arguments: &[&OsStr], folder: &Path| disguised::pack(arguments, Some(folder));
    let text = OsStr::new;

    if direct {
        let arguments = ["-r", &password, "-mhe=on", "-mx=0"].map(text);
        run(&[&[text("a"), archive.as_os_str(), text(&source.include)], &arguments[..]].concat(), &source.folder)?;
    } else {
        let inner = folder.join(format!("{name}.zip"));
        let include = text(&source.include);
        run(&[text("a"), text("-tzip"), inner.as_os_str(), include, text("-r"), text("-mx=0")], &source.folder)?;
        let options = [password.as_str(), "-mhe=on", "-mx=0"].map(text);
        run(&[&[text("a"), archive.as_os_str(), inner.as_os_str()], &options[..]].concat(), folder)?;
        fs::remove_file(inner)?;
    }

    let mut file = BufWriter::with_capacity(1 << 20, File::create(output)?);
    let mut expected = MAGIC.len() as u64;
    if let Some(video) = &video {
        expected += copy(&mut File::open(video)?, &mut file)?;
    }
    file.write_all(MAGIC)?;
    expected += disguised::write_encoded_zip(&archive, &archive_name, &mut file)?;
    file.into_inner().map_err(|error| error.into_error())?.sync_all()?;
    let written = fs::metadata(output)?.len();
    ensure!(written == expected, t!("backend.developer.export.encryptedExportSizeVerificationFailed"));
    Ok(written)
}

/// A name without the characters Windows forbids.
fn file_name(name: &str) -> String {
    let name: String = name.chars().map(|letter| if "<>:\"/\\|?*".contains(letter) { '_' } else { letter }).collect();
    if name.is_empty() { "unknown".into() } else { name }
}

/// Writes a log below `logs\<category>` and returns its path.
pub fn save_log(category: &str, mod_name: &str, content: &str) -> Result<PathBuf> {
    let category = if category.is_empty() { "general".into() } else { file_name(category) };
    let folder = logger::directory().join(category);
    fs::create_dir_all(&folder)?;
    let time = chrono::Utc::now().format("%Y-%m-%dT%H-%M-%S");
    let name: String = file_name(mod_name).chars().take(80).collect();
    let file = folder.join(format!("{time}_{name}.log"));
    fs::write(&file, content)?;
    Ok(file)
}

pub fn open_logs_folder() -> Result<()> {
    let folder = logger::directory();
    fs::create_dir_all(&folder)?;
    open_path(&folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exported_mod_can_be_unpacked_again() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("Dress 裙子");
        fs::create_dir_all(source.join("textures")).unwrap();
        fs::write(source.join("mod.ini"), "[A]").unwrap();
        fs::write(source.join("textures/中.dds"), vec![7; 100_000]).unwrap();
        let output = folder.path().join("out/Dress.mp4");
        fs::create_dir(output.parent().unwrap()).unwrap();
        let size = pack(&source, "Dress 裙子", &output).unwrap();
        assert_eq!(size, fs::metadata(&output).unwrap().len());
        assert_eq!(fs::read_dir(output.parent().unwrap()).unwrap().count(), 1, "the archives in between are gone");
        assert!(disguised::is_disguised(&output));
        let target = folder.path().join("unpacked");
        disguised::extract(&output, &target, &task::CancelToken::new(), &|_| {}).unwrap();
        let files: Vec<_> = walkdir::WalkDir::new(&target).into_iter().flatten().filter(|entry| entry.file_type().is_file()).collect();
        assert!(files.iter().any(|file| file.path().ends_with("mod.ini")), "{files:?}");
        let texture = files.iter().find(|file| file.path().ends_with("textures/中.dds")).unwrap();
        assert_eq!(fs::read(texture.path()).unwrap(), vec![7; 100_000]);
    }

    #[test]
    fn names_become_file_names() {
        assert_eq!(["a/b: c?", ""].map(file_name), ["a_b_ c_", "unknown"]);
    }
}
