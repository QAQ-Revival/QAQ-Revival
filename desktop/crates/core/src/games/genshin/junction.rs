//! Folder junctions, the links that need no administrator.

use std::{
    fs::{self, OpenOptions},
    io,
    os::windows::{fs::OpenOptionsExt as _, io::AsRawHandle as _},
    path::Path,
};

use windows::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT},
    System::{
        IO::DeviceIoControl,
        Ioctl::FSCTL_SET_REPARSE_POINT,
        SystemServices::IO_REPARSE_TAG_MOUNT_POINT,
    },
};

/// Creates the folder `link` that leads to `target`.
pub fn create(link: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir(link)?;
    let result = set_target(link, target);
    if result.is_err() {
        let _ = fs::remove_dir(link);
    }
    result
}

fn set_target(link: &Path, target: &Path) -> io::Result<()> {
    let target = crate::paths::resolve(target);
    let target = target.to_string_lossy();
    let wide = |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    // The path the file system follows, and the one shown to people, each with an end mark.
    let (real, shown) = (wide(&format!(r"\??\{target}")), wide(&target));
    let too_long = |_| io::Error::from(io::ErrorKind::InvalidInput);
    let length = |bytes: usize| u16::try_from(bytes).map_err(too_long);
    let mut data = IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes().to_vec();
    let numbers = [
        length(8 + real.len() + 2 + shown.len() + 2)?,
        0,
        0,
        length(real.len())?,
        length(real.len() + 2)?,
        length(shown.len())?,
    ];
    data.extend(numbers.into_iter().flat_map(u16::to_le_bytes));
    for path in [real, shown] {
        data.extend(path);
        data.extend([0, 0]);
    }
    let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    let folder = OpenOptions::new().write(true).custom_flags(flags.0).open(link)?;
    let mut returned = 0;
    // SAFETY: the handle is open and the buffer outlives the synchronous call.
    unsafe {
        DeviceIoControl(
            HANDLE(folder.as_raw_handle()),
            FSCTL_SET_REPARSE_POINT,
            Some(data.as_ptr().cast()),
            data.len() as u32,
            None,
            0,
            Some(&mut returned),
            None,
        )?;
    }
    Ok(())
}
