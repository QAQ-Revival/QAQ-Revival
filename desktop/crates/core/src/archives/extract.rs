//! Unpacking archives with the programs that come with the manager.

use std::{fs, sync::LazyLock};

use regex::Regex;

use super::{program::{Output, Program}, zip};
use crate::{imports::integrated, prelude::*};

/// The code of the error for a missing or wrong password. Only [`Purpose::Batch`] asks for one.
pub const PASSWORD_REQUIRED: &str = "ARCHIVE_PASSWORD";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Purpose {
    /// One Mod.
    #[default]
    Mod,
    /// The analysis of an import, which can ask the user for a password.
    Batch,
    /// Files of a loader; only the texts of the errors differ.
    Update,
}

#[derive(Clone)]
pub struct ExtractOptions {
    /// Drops a folder that holds everything else. The folder of an integrated pack stays.
    pub flatten: bool,
    pub purpose: Purpose,
    pub password: Option<String>,
    pub cancel: task::CancelToken,
}

impl Default for ExtractOptions {
    fn default() -> Self {
        Self { flatten: true, purpose: Purpose::Mod, password: None, cancel: Default::default() }
    }
}

const BANDIZIP: &str = r"C:\Program Files\Bandizip\bz.exe";
const WINRAR: [&str; 2] = [r"C:\Program Files\WinRAR\UnRAR.exe", r"C:\Program Files (x86)\WinRAR\UnRAR.exe"];

fn unrar() -> Option<PathBuf> {
    let installed = WINRAR.iter().map(PathBuf::from);
    std::iter::once(paths::resources_dir().join("UnRAR.exe")).chain(installed).find(|file| file.is_file())
}

/// The lower-case extension without its dot.
pub(crate) fn extension(file: &Path) -> String {
    file.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// Fails with [`PASSWORD_REQUIRED`] when the program asked for a password or refused one.
fn check_password(output: &Output, purpose: Purpose) -> Result<()> {
    static ASKED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)enter password\s*\(|wrong password|incorrect password|输入密码|密码不正确|密碼不正確|輸入密碼").unwrap()
    });
    // UnRAR ends with 11 for a wrong password.
    let refused = output.code == 11 || ASKED.is_match(&output.stdout) || ASKED.is_match(&output.stderr);
    ensure!(
        purpose != Purpose::Batch || output.success() || !refused,
        coded(PASSWORD_REQUIRED, t!("characters.import.passwordRequired"))
    );
    Ok(())
}

/// Unpacks `archive` into `target`, which is created when missing: RAR and self-extracting files
/// with UnRAR, everything else with 7-Zip and then Bandizip if it is installed.
pub fn extract(archive: &Path, target: &Path, options: &ExtractOptions) -> Result<()> {
    fs::create_dir_all(target)?;
    info!("Extracting {} to {}", archive.display(), target.display());
    // The bundled 7-Zip has no decoder for RAR.
    if matches!(extension(archive).as_str(), "rar" | "exe") {
        extract_rar(archive, target, options)?;
    } else {
        extract_seven_zip(archive, target, options)?;
    }
    if options.flatten {
        flatten_single_subfolder(target);
    }
    Ok(())
}

fn extract_rar(archive: &Path, target: &Path, options: &ExtractOptions) -> Result<()> {
    let update = options.purpose == Purpose::Update;
    let rar = extension(archive) == "rar";
    let Some(unrar) = unrar() else {
        ensure!(!update, t!("backend.install.managed.updateUnrarMissing", archiveType = extension(archive).to_uppercase()));
        let label = if rar { "backend.archives.extract.rarArchive" } else { "backend.archives.extract.selfExtractingArchive" };
        bail!(t!("backend.archives.extract.unrarMissing", label = t!(label)));
    };
    // `-p-` fails at once where nobody can be asked for a password.
    let silent = (options.purpose != Purpose::Batch).then_some("-p-");
    let output = Program::new(unrar)
        .arguments(["x", "-y", "-o+"])
        .arguments(silent)
        .argument(archive)
        .argument(folder_argument(target))
        .password(options.password.as_deref())
        .cancel(&options.cancel)
        .run()?;
    report("UnRAR", &output, options);
    check_password(&output, options.purpose)?;
    let key = if update { "backend.install.managed.updateUnrarFailed" } else { "backend.archives.extract.unrarExtractionFailed" };
    ensure!(output.success(), t!(key, code = output.code, stderr = output.complaint()));
    Ok(())
}

/// UnRAR takes a path for a folder only when it ends in a backslash.
fn folder_argument(folder: &Path) -> std::ffi::OsString {
    let mut argument = folder.as_os_str().to_owned();
    argument.push("\\");
    argument
}

fn extract_seven_zip(archive: &Path, target: &Path, options: &ExtractOptions) -> Result<()> {
    let update = options.purpose == Purpose::Update;
    let output = unpack(archive, target).password(options.password.as_deref()).cancel(&options.cancel).run()?;
    report("7-Zip", &output, options);
    check_password(&output, options.purpose)?;
    if output.success() {
        return Ok(());
    }
    if Path::new(BANDIZIP).is_file() {
        let second = Program::new(BANDIZIP)
            .argument("x")
            .argument(archive)
            .option("-o:", target)
            .arguments(["-y", "-aoa"])
            .cancel(&options.cancel)
            .run()?;
        report("Bandizip", &second, options);
        let key = if update { "backend.install.managed.updateExtractorsFailed" } else { "backend.archives.extract.extractorsFailed" };
        ensure!(second.success(), t!(key, code = output.code, code2 = second.code));
        return Ok(());
    }
    let key = if update { "backend.install.managed.updateSevenZipFailed" } else { "backend.archives.extract.sevenZipExitedWithCode" };
    bail!(t!(key, code = output.code, stderr = output.complaint()));
}

/// The call of 7-Zip that unpacks everything over what is there.
pub(super) fn unpack<'a>(archive: &Path, target: &Path) -> Program<'a> {
    Program::new(zip::seven_zip())
        .argument("x")
        .argument(archive)
        .option("-o", target)
        .arguments(["-y", "-aoa", "-sccUTF-8"])
}

/// What a program printed can repeat the password, so it is logged only without one.
fn report(program: &str, output: &Output, options: &ExtractOptions) {
    info!("{program} ended with {}", output.code);
    if options.password.is_none() && !output.success() {
        info!("{}", output.complaint().trim());
    }
}

/// Moves the contents of a single folder up, unless it is `Mods` or wraps an integrated pack.
pub fn flatten_single_subfolder(folder: &Path) {
    if let Err(error) = flatten(folder) {
        warn!("{} was not flattened: {error:#}", folder.display());
    }
}

fn flatten(folder: &Path) -> Result<()> {
    let entries = fs::read_dir(folder)?.collect::<std::io::Result<Vec<_>>>()?;
    let [entry] = entries.as_slice() else { return Ok(()) };
    let mut inner = entry.path();
    if !inner.is_dir()
        || entry.file_name().eq_ignore_ascii_case("mods")
        || integrated::find_mods_folder(&inner, 1).is_some()
    {
        return Ok(());
    }
    if inner.join(entry.file_name()).exists() {
        // The contents have an entry of the folder's own name: it has to make room first.
        let aside = folder.join(format!(".qaqr-{}", uuid::Uuid::new_v4()));
        fs::rename(&inner, &aside)?;
        inner = aside;
    }
    for child in fs::read_dir(&inner)? {
        let child = child?;
        fs::rename(child.path(), folder.join(child.file_name()))?;
    }
    fs::remove_dir(inner)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archives::{disguised::pack, hints};

    #[test]
    fn a_locked_archive_asks_for_its_password_only_during_the_analysis() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        fs::create_dir_all(root.join("安可 Mod/Textures")).unwrap();
        fs::write(root.join("安可 Mod/mod.ini"), "[Present]").unwrap();
        fs::write(root.join("安可 Mod/Textures/a.dds"), "dds").unwrap();
        // A ZIP can only have an ASCII password.
        for (name, password) in [("locked.7z", "密码 1"), ("locked.zip", "pass 1")] {
            let argument = format!("-p{password}");
            pack(["a", name, "安可 Mod", argument.as_str()], Some(root)).unwrap();
            let options = |password: Option<&str>| ExtractOptions {
                purpose: Purpose::Batch,
                password: password.map(str::to_owned),
                ..Default::default()
            };
            let attempt = |password| extract(&root.join(name), &root.join(format!("{name}-out")), &options(password));
            for wrong in [None, Some("wrong")] {
                let error = attempt(wrong).unwrap_err();
                assert_eq!(error_code(&error), Some(PASSWORD_REQUIRED), "{name} {wrong:?}: {error:#}");
            }
            fs::remove_dir_all(root.join(format!("{name}-out"))).unwrap();
            attempt(Some(password)).unwrap();
            // The only folder in it is dropped.
            assert_eq!(fs::read(root.join(format!("{name}-out/Textures/a.dds"))).unwrap(), b"dds");
            let error = extract(&root.join(name), &root.join("mod"), &ExtractOptions::default()).unwrap_err();
            assert_eq!(error_code(&error), None);
            assert!(hints::supplied(&root.join(name)).unwrap().is_empty());
        }
    }

    #[test]
    fn a_rar_with_a_chinese_name_is_unpacked() {
        let Some(repository) = paths::repository() else { return };
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("安可 Normal.RAR");
        fs::copy(repository.join("tests/fixtures/import-mod.rar"), &archive).unwrap();
        let target = folder.path().join("解压 到");
        extract(&archive, &target, &ExtractOptions::default()).unwrap();
        assert!(walkdir::WalkDir::new(&target).into_iter().flatten().any(|entry| entry.file_name() == "mod.ini"));
        fs::write(&archive, "This is not an archive").unwrap();
        let error = extract(&archive, &target, &ExtractOptions::default()).unwrap_err();
        assert!(error.to_string().contains("UnRAR"), "{error}");
    }

    #[test]
    fn only_a_single_folder_is_dropped() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let write = |name: &str| {
            let file = root.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "").unwrap();
        };
        write("same/Mod/Mod/mod.ini");
        write("pack/Download/Mods/X/one/a.ini");
        write("mods/Mods/readme.txt");
        write("two/A/a.ini");
        write("two/b.ini");
        for name in ["same", "pack", "mods", "two"] {
            flatten_single_subfolder(&root.join(name));
        }
        assert!(root.join("same/Mod/mod.ini").exists() && fs::read_dir(root.join("same")).unwrap().count() == 1);
        assert!(root.join("pack/Download/Mods/X/one/a.ini").exists());
        assert!(root.join("mods/Mods/readme.txt").exists() && root.join("two/A/a.ini").exists());
    }
}
