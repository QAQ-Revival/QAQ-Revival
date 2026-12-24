//! Moving, copying and deleting files, and showing them in Explorer.

use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Error, Result, anyhow, bail};
use windows::{
    Win32::{
        Foundation::{E_ABORT, S_OK},
        Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle},
        System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree},
        UI::Shell::{
            FILEOPERATION_FLAGS, FOF_NO_UI, FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation,
            IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
            SHCreateItemFromParsingName, SHOpenFolderAndSelectItems, SHParseDisplayName,
            TSF_DELETE_RECYCLE_IF_POSSIBLE,
        },
    },
    core::{HRESULT, HSTRING, PCWSTR, Ref, implement},
};

use super::windows::{Apartment, describe_file_error};
use crate::support::paths;

const ACCESS_DENIED: i32 = 5;
const NOT_SAME_DEVICE: i32 = 17;
const SHARING_VIOLATION: i32 = 32;
const LOCK_VIOLATION: i32 = 33;
const NOT_EMPTY: i32 = 145;

/// Moves a file or folder to the Recycle Bin. Something that does not exist is fine. What the
/// Recycle Bin cannot take stays where it is and the call fails: nothing is deleted for good.
/// `context` says why in the log.
pub fn move_path_to_recycle_bin(path: impl AsRef<Path>, context: &str) -> Result<()> {
    let path = path.as_ref();
    if path.as_os_str().is_empty() || fs::symlink_metadata(path).is_err() {
        return Ok(());
    }
    let path = paths::resolve(path);
    let target = path.clone();
    // The shell needs a thread that is a single-threaded apartment of its own.
    let result = std::thread::spawn(move || recycle(&target)).join().unwrap_or_else(|_| Err(anyhow!("IFileOperation")));
    match result {
        Ok(()) => {
            log::info!("[RecycleBin] {context}: {}", path.display());
            Ok(())
        }
        Err(error) => {
            let reason = describe_file_error(error, Some(&path), "trash");
            Err(anyhow!(crate::t!("desktop.files.trashFailed", reason = reason)))
        }
    }
}

fn recycle(path: &Path) -> Result<()> {
    let _apartment = Apartment::enter();
    // SAFETY: plain COM calls on the thread that made the objects.
    unsafe {
        let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        let flags = FOF_NO_UI.0 | (FOFX_ADDUNDORECORD | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE).0 as u32;
        operation.SetOperationFlags(FILEOPERATION_FLAGS(flags as _))?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).map_err(os_error)?;
        let sink: IFileOperationProgressSink = OnlyRecycle.into();
        operation.DeleteItem(&item, &sink)?;
        operation.PerformOperations().map_err(os_error)?;
        if operation.GetAnyOperationsAborted()?.as_bool() {
            // Aborted by the sink or because a file is in use.
            bail!(if fs::symlink_metadata(path).is_ok() {
                crate::t!("desktop.files.notRecyclable")
            } else {
                String::new()
            });
        }
    }
    Ok(())
}

/// The shell reports file errors as COM ones; the user's explanation needs the file error.
fn os_error(error: windows::core::Error) -> Error {
    let code = error.code().0 as u32;
    match code & 0xffff_0000 {
        0x8007_0000 => io::Error::from_raw_os_error((code & 0xffff) as i32).into(),
        // COPYENGINE_E_ACCESS_DENIED_SRC and COPYENGINE_E_SHARING_VIOLATION_SRC
        0x8027_0000 if code & 0xffff == 0x21 => io::Error::from_raw_os_error(ACCESS_DENIED).into(),
        0x8027_0000 if matches!(code & 0xffff, 0x24 | 0x25) => io::Error::from_raw_os_error(SHARING_VIOLATION).into(),
        _ => error.into(),
    }
}

/// Stops the operation before anything that would be deleted instead of recycled.
#[implement(IFileOperationProgressSink)]
struct OnlyRecycle;

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for OnlyRecycle_Impl {
    fn PreDeleteItem(&self, flags: u32, _item: Ref<IShellItem>) -> windows::core::Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0 { Ok(()) } else { Err(E_ABORT.into()) }
    }
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _result: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Shows a file or folder selected in its folder.
pub fn reveal(path: &Path) -> Result<()> {
    let path = paths::resolve(path);
    let _apartment = Apartment::enter();
    let mut item = std::ptr::null_mut();
    // SAFETY: the list Windows returned is freed once.
    unsafe {
        SHParseDisplayName(&HSTRING::from(path.as_path()), None, &mut item, 0, None)
            .with_context(|| failed_to_open(&path))?;
        let shown = SHOpenFolderAndSelectItems(item, None, 0);
        CoTaskMemFree(Some(item.cast()));
        shown.with_context(|| failed_to_open(&path))
    }
}

fn failed_to_open(path: &Path) -> String {
    crate::t!("desktop.files.openFailed", path = path.display())
}

/// Opens a folder in Explorer, or a file with its program.
pub fn open_path(path: &Path) -> Result<()> {
    if !path.exists() {
        bail!("{}{}", crate::t!("backend.ipc.shell.pathMissingPrefix"), path.display());
    }
    super::launch::open_document(paths::resolve(path).as_os_str()).with_context(|| failed_to_open(path))
}

/// Opens an address in the browser, or in the program that handles its scheme. Paths and
/// `file:` addresses are refused: they could start a program.
pub fn open_url(address: &str) -> Result<()> {
    let url = url::Url::parse(address.trim()).ok().filter(|url| url.scheme().len() > 1 && url.scheme() != "file");
    let Some(url) = url else { bail!(crate::t!("desktop.files.openFailed", path = address)) };
    super::launch::open_document(OsStr::new(url.as_str()))
        .with_context(|| crate::t!("desktop.files.openFailed", path = address))
}

/// Copies a folder with everything in it over what is at the target. A file of the target gives
/// way to a folder of the source and the other way round. Links are left out. Returns how many
/// files were copied.
pub fn copy_directory_recursive(source: &Path, target: &Path) -> Result<usize> {
    fs::create_dir_all(target).with_context(|| target.display().to_string())?;
    let mut copied = 0;
    for entry in fs::read_dir(source).with_context(|| source.display().to_string())? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let copy = target.join(entry.file_name());
        if kind.is_dir() {
            if copy.is_file() {
                fs::remove_file(&copy)?;
            }
            copied += copy_directory_recursive(&entry.path(), &copy)?;
        } else if kind.is_file() {
            if copy.is_dir() {
                remove_path(&copy)?;
            }
            fs::copy(entry.path(), &copy).with_context(|| copy.display().to_string())?;
            copied += 1;
        }
    }
    Ok(copied)
}

pub fn can_write_directory(folder: &Path) -> bool {
    fs::metadata(folder).is_ok_and(|data| data.is_dir() || !data.permissions().readonly())
}

/// `EXDEV` or `EPERM`: another disk, or a folder Windows does not rename.
fn needs_copy(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(NOT_SAME_DEVICE | ACCESS_DENIED))
}

fn describe_move(source: &Path, target: &Path) -> String {
    format!("{} -> {}", source.display(), target.display())
}

/// Renames a file or folder, or copies it and removes the source when it cannot be renamed.
pub fn move_directory_with_fallback(source: &Path, target: &Path) -> Result<()> {
    match fs::rename(source, target) {
        Err(error) if needs_copy(&error) => {}
        result => return result.with_context(|| describe_move(source, target)),
    }
    if source.is_dir() {
        copy_directory_recursive(source, target)?;
    } else {
        fs::copy(source, target).with_context(|| describe_move(source, target))?;
    }
    remove_path(source).with_context(|| source.display().to_string())
}

/// Moves a file or folder over what `target` holds. `before_removal` runs when the files were
/// copied and only the source is left to remove. Returns how many files were moved.
pub fn move_path_with_fallback(
    source: &Path,
    target: &Path,
    before_removal: impl FnOnce() -> Result<()>,
) -> Result<usize> {
    let files = count_files_in_path(source);
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)?;
    }
    match fs::rename(source, target) {
        Ok(()) => return Ok(files),
        Err(error) if !needs_copy(&error) => return Err(Error::new(error).context(describe_move(source, target))),
        Err(_) => {}
    }
    let copied = if source.is_dir() {
        copy_directory_recursive(source, target)?
    } else {
        fs::copy(source, target).map(|_| 1)?
    };
    before_removal()?;
    if let Err(error) = remove_path(source) {
        log::warn!("the moved source {} was not removed: {error}", source.display());
    }
    Ok(files.max(copied))
}

/// Runs a file operation again while another program has the file open for a moment.
pub fn retry<T>(delays: &[u64], mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut delays = delays.iter();
    loop {
        let error = match operation() {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        let is_brief =
            matches!(error.raw_os_error(), Some(ACCESS_DENIED | SHARING_VIOLATION | LOCK_VIOLATION | NOT_EMPTY));
        match delays.next().filter(|_| is_brief) {
            Some(delay) => std::thread::sleep(Duration::from_millis(*delay)),
            None => return Err(error),
        }
    }
}

/// Renames a Mod's folder. Explorer, a thumbnail or the game may hold it for a moment, so this
/// tries for about seven seconds.
pub fn rename_mod_directory_with_retry(source: &Path, target: &Path) -> Result<()> {
    let result = retry(&[120, 220, 350, 500, 800, 1200, 1600, 2200], || {
        // An earlier try may have worked although Windows reported an error.
        if !source.exists() && target.exists() { Ok(()) } else { fs::rename(source, target) }
    });
    match result {
        Err(error)
            if matches!(error.raw_os_error(), Some(ACCESS_DENIED | SHARING_VIOLATION | LOCK_VIOLATION | NOT_EMPTY)) =>
        {
            Err(anyhow!(crate::t!("backend.system.files.renameRetriesExhausted", reason = error)))
        }
        result => result.with_context(|| describe_move(source, target)),
    }
}

/// Deletes a file or a folder with everything in it for good. Something that does not exist is
/// fine. A link is removed, not what it points to.
pub fn remove_path(path: &Path) -> io::Result<()> {
    retry(&[50, 100, 200, 400], || {
        let result = match fs::symlink_metadata(path) {
            Err(error) => Err(error),
            Ok(data) if data.is_dir() => fs::remove_dir_all(path),
            // A link to a folder is removed like a folder.
            Ok(data) if data.is_symlink() => fs::remove_file(path).or_else(|_| fs::remove_dir(path)),
            Ok(_) => fs::remove_file(path),
        };
        match result {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    })
}

/// True when the folder was empty and is gone.
pub fn remove_directory_if_empty(folder: &Path) -> bool {
    // Windows itself refuses a folder that holds something.
    fs::remove_dir(folder).is_ok()
}

/// Whether there is a file in the folder, at any depth.
pub fn directory_has_any_file(folder: &Path) -> bool {
    let Ok(entries) = fs::read_dir(folder) else { return false };
    let mut folders = Vec::new();
    for entry in entries.flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_file() => return true,
            Ok(kind) if kind.is_dir() => folders.push(entry.path()),
            _ => {}
        }
    }
    folders.iter().any(|folder| directory_has_any_file(folder))
}

/// Fails when unpacking produced nothing. `context` names the package.
pub fn assert_has_files(folder: &Path, context: &str) -> Result<()> {
    if !directory_has_any_file(folder) {
        bail!(crate::t!(
            "backend.system.files.extractedNoFilesThePackageMayBeIncompleteOrCorrupted",
            context = context
        ));
    }
    Ok(())
}

/// How many files a folder holds at any depth, or 1 for a file. 0 when it cannot be read.
pub fn count_files_in_path(path: &Path) -> usize {
    match fs::metadata(path) {
        Ok(data) if data.is_file() => 1,
        Ok(data) if data.is_dir() => {
            let mut count = 0;
            let mut folders = vec![path.to_path_buf()];
            while let Some(folder) = folders.pop() {
                for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                    match entry.file_type() {
                        Ok(kind) if kind.is_file() => count += 1,
                        Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                        _ => {}
                    }
                }
            }
            count
        }
        _ => 0,
    }
}

/// What tells a file or folder apart from every other on its disk, whatever its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FileIdentity {
    /// The serial number of the volume, Node's `dev`.
    pub volume: u32,
    /// Node's `ino`.
    pub index: u64,
    /// How many names the file has.
    pub links: u32,
}

pub fn file_identity(path: &Path) -> io::Result<FileIdentity> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    // No access is asked for, so a file another program holds can be identified too.
    let file = fs::OpenOptions::new().access_mode(0).custom_flags(BACKUP_SEMANTICS).open(path)?;
    let mut data = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open and `data` outlives the call.
    unsafe { GetFileInformationByHandle(windows::Win32::Foundation::HANDLE(file.as_raw_handle()), &mut data) }?;
    Ok(FileIdentity {
        volume: data.dwVolumeSerialNumber,
        index: u64::from(data.nFileIndexHigh) << 32 | u64::from(data.nFileIndexLow),
        links: data.nNumberOfLinks,
    })
}

/// A path beside `path` that does not exist yet, for work that is moved into place at the end.
pub fn temporary_beside(path: &Path, purpose: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{purpose}-{}", uuid::Uuid::new_v4().simple()));
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(file: &Path, text: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    #[test]
    fn a_folder_goes_to_the_recycle_bin_and_a_missing_one_is_fine() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("中文 mod");
        write(&folder.join("a/mod.ini"), "x");
        move_path_to_recycle_bin(&folder, "test").unwrap();
        assert!(!folder.exists());
        move_path_to_recycle_bin(&folder, "test").unwrap();
    }

    #[test]
    fn a_file_in_use_is_neither_recycled_nor_deleted() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("held.ini");
        write(&file, "x");
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        let error = move_path_to_recycle_bin(&file, "test").unwrap_err();
        assert!(!error.to_string().is_empty());
        assert!(file.exists());
        drop(held);
    }

    #[test]
    fn moving_over_a_folder_replaces_files_and_folders_of_the_same_name() {
        let root = tempfile::tempdir().unwrap();
        let (source, target) = (root.path().join("source"), root.path().join("target"));
        write(&source.join("a/one.txt"), "new");
        write(&source.join("b"), "file");
        write(&target.join("a"), "file");
        write(&target.join("b/two.txt"), "old");
        write(&target.join("kept.txt"), "old");
        assert_eq!(copy_directory_recursive(&source, &target).unwrap(), 2);
        assert_eq!(fs::read_to_string(target.join("a/one.txt")).unwrap(), "new");
        assert!(target.join("b").is_file() && target.join("kept.txt").exists());
        assert_eq!(count_files_in_path(&target), 3);
        let moved = root.path().join("deep/er/moved");
        assert_eq!(move_path_with_fallback(&source, &moved, || Ok(())).unwrap(), 2);
        assert!(!source.exists() && moved.join("a/one.txt").exists());
    }

    #[test]
    fn empty_folders_count_as_nothing() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("a/b")).unwrap();
        assert!(!directory_has_any_file(root.path()));
        assert!(assert_has_files(root.path(), "包").unwrap_err().to_string().contains("包"));
        assert!(!remove_directory_if_empty(&root.path().join("a")));
        assert!(remove_directory_if_empty(&root.path().join("a/b")));
        assert!(!remove_directory_if_empty(&root.path().join("missing")));
    }

    #[test]
    fn a_renamed_folder_keeps_its_identity() {
        let root = tempfile::tempdir().unwrap();
        let (before, after) = (root.path().join("a"), root.path().join("b"));
        write(&before.join("x"), "x");
        let identity = file_identity(&before).unwrap();
        rename_mod_directory_with_retry(&before, &after).unwrap();
        assert_eq!(file_identity(&after).unwrap(), identity);
        rename_mod_directory_with_retry(&before, &after).unwrap();
        fs::hard_link(after.join("x"), after.join("y")).unwrap();
        assert_eq!(file_identity(&after.join("y")).unwrap().links, 2);
    }

    #[test]
    fn paths_are_not_addresses() {
        for address in ["C:\\Windows\\notepad.exe", "file:///C:/Windows/notepad.exe", "notepad", ""] {
            assert!(open_url(address).is_err(), "{address}");
        }
    }
}
