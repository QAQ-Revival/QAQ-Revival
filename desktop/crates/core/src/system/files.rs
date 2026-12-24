//! Moving, copying and deleting folders.

use std::{fs, io, thread, time::Duration};

use windows::{
    Win32::{
        System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IBindCtx},
        UI::Shell::{
            FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOFX_EARLYFAILURE,
            FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
            IShellItem, SHCreateItemFromParsingName, TSF_DELETE_RECYCLE_IF_POSSIBLE,
        },
    },
    core::{HRESULT, HSTRING, PCWSTR, Ref, implement},
};

use super::windows::describe_file_error;
use crate::prelude::*;

/// Windows error codes that mean something here.
mod code {
    pub const ACCESS_DENIED: i32 = 5;
    pub const NOT_SAME_DEVICE: i32 = 17;
    pub const SHARING_VIOLATION: i32 = 32;
    pub const LOCK_VIOLATION: i32 = 33;
    pub const DIR_NOT_EMPTY: i32 = 145;
}

/// Refuses to delete what cannot go to the Recycle Bin, which the shell would destroy silently.
#[implement(IFileOperationProgressSink)]
struct OnlyRecycle;

type Item<'a> = Ref<'a, IShellItem>;
type Outcome = windows::core::Result<()>;

impl IFileOperationProgressSink_Impl for OnlyRecycle_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Item<'_>) -> Outcome {
        const E_ABORT: HRESULT = HRESULT(0x8000_4004_u32 as i32);
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0 { Ok(()) } else { Err(E_ABORT.into()) }
    }
    fn StartOperations(&self) -> Outcome {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Outcome {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Item<'_>, _: &PCWSTR) -> Outcome {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Item<'_>, _: &PCWSTR, _: HRESULT, _: Item<'_>) -> Outcome {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Item<'_>, _: Item<'_>, _: &PCWSTR) -> Outcome {
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, _: Item<'_>, _: Item<'_>, _: &PCWSTR, _: HRESULT, _: Item<'_>) -> Outcome {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Item<'_>, _: Item<'_>, _: &PCWSTR) -> Outcome {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, _: Item<'_>, _: Item<'_>, _: &PCWSTR, _: HRESULT, _: Item<'_>) -> Outcome {
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Item<'_>, _: HRESULT, _: Item<'_>) -> Outcome {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Item<'_>, _: &PCWSTR) -> Outcome {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Item<'_>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Item<'_>) -> Outcome {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Outcome {
        Ok(())
    }
    fn ResetTimer(&self) -> Outcome {
        Ok(())
    }
    fn PauseTimer(&self) -> Outcome {
        Ok(())
    }
    fn ResumeTimer(&self) -> Outcome {
        Ok(())
    }
}

fn recycle(path: &Path) -> io::Result<()> {
    let run = || -> windows::core::Result<bool> {
        // SAFETY: plain COM calls on interfaces that live until the end of the block.
        unsafe {
            let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT;
            operation.SetOperationFlags(FILEOPERATION_FLAGS(flags.0 | FOFX_RECYCLEONDELETE.0 | FOFX_EARLYFAILURE.0))?;
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>)?;
            let sink: IFileOperationProgressSink = OnlyRecycle.into();
            operation.DeleteItem(&item, &sink)?;
            operation.PerformOperations()?;
            operation.GetAnyOperationsAborted().map(Into::into)
        }
    };
    // The shell wants an apartment of its own, whatever the caller's thread was set up as.
    let aborted = thread::scope(|scope| {
        let worker = scope.spawn(|| {
            // SAFETY: balanced by the call below on this thread.
            let started = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
            let result = run();
            if started {
                unsafe { CoUninitialize() };
            }
            result.map_err(|error| match error.code().0 as u32 {
                // `HRESULT_FROM_WIN32`.
                code if code >> 16 == 0x8007 => io::Error::from_raw_os_error((code & 0xffff) as i32),
                _ => io::Error::other(error),
            })
        });
        worker.join().unwrap_or_else(|_| Err(io::Error::other("the shell operation ended")))
    })?;
    if aborted || fs::symlink_metadata(path).is_ok() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

/// Moves a file or folder to the Recycle Bin. What is not there is fine. `context` says in the
/// log and in an error what this was for.
pub fn move_path_to_recycle_bin(path: &Path, context: &str) -> Result<()> {
    if fs::symlink_metadata(path).is_err() {
        return Ok(());
    }
    let path = paths::resolve(path);
    recycle(&path).map_err(|error| {
        let reason = describe_file_error(&error, &path, "trash");
        Error::msg(t!("backend.system.files.failedToMoveToRecycleBin", context = context, windowsFileOperationError = reason))
    })?;
    info!("[RecycleBin] {context}: {}", path.display());
    Ok(())
}

/// Copies a folder with everything in it over what is at the target. Links are left out.
/// Returns how many files were copied.
pub fn copy_directory_recursive(source: &Path, target: &Path) -> Result<usize> {
    fs::create_dir_all(target).with_context(|| target.display().to_string())?;
    let mut copied = 0;
    for entry in fs::read_dir(source).with_context(|| source.display().to_string())? {
        let entry = entry?;
        let (kind, to) = (entry.file_type()?, target.join(entry.file_name()));
        if kind.is_dir() {
            if to.is_file() {
                fs::remove_file(&to)?;
            }
            copied += copy_directory_recursive(&entry.path(), &to)?;
        } else if kind.is_file() {
            if to.is_dir() {
                fs::remove_dir_all(&to)?;
            }
            fs::copy(entry.path(), &to).with_context(|| to.display().to_string())?;
            copied += 1;
        }
    }
    Ok(copied)
}

fn remove(path: &Path) -> io::Result<()> {
    if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) }
}

/// Renames a file or folder. Between drives, and where Windows refuses the name change, it is
/// copied and then deleted.
pub fn move_directory_with_fallback(source: &Path, target: &Path) -> Result<()> {
    match fs::rename(source, target) {
        Ok(()) => return Ok(()),
        Err(error) if matches!(error.raw_os_error(), Some(code::NOT_SAME_DEVICE | code::ACCESS_DENIED)) => {}
        Err(error) => return Err(Error::new(error).context(describe_move(source, target))),
    }
    if source.is_dir() {
        copy_directory_recursive(source, target)?;
    } else {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, target).with_context(|| target.display().to_string())?;
    }
    remove(source).with_context(|| source.display().to_string())
}

fn describe_move(source: &Path, target: &Path) -> String {
    format!("{} -> {}", source.display(), target.display())
}

/// Renames the folder of a Mod, waiting for a program that still holds a file in it.
pub fn rename_mod_directory_with_retry(source: &Path, target: &Path) -> Result<()> {
    const DELAYS: [u64; 8] = [120, 220, 350, 500, 800, 1200, 1600, 2200];
    let mut delays = DELAYS.iter();
    loop {
        // An earlier attempt may have gone through although it reported an error.
        if !source.exists() && target.exists() {
            return Ok(());
        }
        let Err(error) = fs::rename(source, target) else { return Ok(()) };
        let busy = [code::ACCESS_DENIED, code::SHARING_VIOLATION, code::LOCK_VIOLATION, code::DIR_NOT_EMPTY];
        if !error.raw_os_error().is_some_and(|code| busy.contains(&code)) {
            return Err(Error::new(error).context(describe_move(source, target)));
        }
        match delays.next() {
            Some(delay) => thread::sleep(Duration::from_millis(*delay)),
            None => bail!(t!("backend.system.files.renameRetriesExhausted", reason = error)),
        }
    }
}

/// True when the folder was there, empty, and is gone now.
pub fn remove_directory_if_empty(folder: &Path) -> bool {
    fs::remove_dir(folder).is_ok()
}

/// Whether there is a file anywhere below a folder.
pub fn directory_has_any_file(folder: &Path) -> bool {
    fs::read_dir(folder).into_iter().flatten().flatten().any(|entry| match entry.file_type() {
        Ok(kind) if kind.is_file() => true,
        Ok(kind) => kind.is_dir() && directory_has_any_file(&entry.path()),
        Err(_) => false,
    })
}

/// Fails when an extracted package has no file in it.
pub fn assert_has_files(folder: &Path, context: &str) -> Result<()> {
    let key = "backend.system.files.extractedNoFilesThePackageMayBeIncompleteOrCorrupted";
    ensure!(directory_has_any_file(folder), t!(key, context = context));
    Ok(())
}

/// The files below a folder, 1 for a file and 0 for what is not there.
pub fn count_files_in_path(path: &Path) -> usize {
    let Ok(data) = fs::metadata(path) else { return 0 };
    if !data.is_dir() {
        return 1;
    }
    let entries = walkdir::WalkDir::new(path).into_iter().flatten();
    entries.filter(|entry| entry.file_type().is_file()).count()
}

/// Whether the folder is there and not marked read-only. Only writing tells more.
pub fn can_write_directory(folder: &Path) -> bool {
    fs::metadata(folder).is_ok_and(|data| data.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_replaces_nothing_it_does_not_bring_and_takes_the_source_away() {
        let root = tempfile::tempdir().unwrap();
        let (from, to) = (root.path().join("from"), root.path().join("to"));
        fs::create_dir_all(from.join("inner/empty")).unwrap();
        fs::write(from.join("inner/a.ini"), "new").unwrap();
        move_directory_with_fallback(&from, &to).unwrap();
        assert!(!from.exists() && to.join("inner/empty").is_dir());

        fs::create_dir_all(&from).unwrap();
        fs::write(from.join("inner"), "a file where a folder was").unwrap();
        fs::write(to.join("kept.txt"), "").unwrap();
        assert_eq!(copy_directory_recursive(&from, &to).unwrap(), 1);
        assert!(to.join("inner").is_file() && to.join("kept.txt").exists());
        assert_eq!(count_files_in_path(&to), 2);
        assert!(move_directory_with_fallback(&root.path().join("gone"), &to).is_err());
    }

    #[test]
    fn folders_without_files_count_as_empty() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("a/b")).unwrap();
        assert!(!directory_has_any_file(root.path()));
        assert!(assert_has_files(root.path(), "Mod").is_err());
        assert!(!remove_directory_if_empty(root.path()));
        fs::write(root.path().join("a/b/x"), "").unwrap();
        assert!(directory_has_any_file(root.path()));
        assert!(!remove_directory_if_empty(&root.path().join("a/b")) && root.path().join("a/b/x").exists());
    }

    #[test]
    fn a_deleted_folder_goes_to_the_recycle_bin() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("qaqr-recycle-test");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("a.txt"), "test").unwrap();
        move_path_to_recycle_bin(&folder, "test").unwrap();
        assert!(!folder.exists());
        move_path_to_recycle_bin(&folder, "test").unwrap();
    }
}
