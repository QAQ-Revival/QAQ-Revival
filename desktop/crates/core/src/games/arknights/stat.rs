//! What Windows records about a file, in the units Node reports it in. The Electron manager
//! writes these values to the database and to the deployment marker.

use std::{
    ffi::c_void,
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, OwnedHandle},
    },
    path::Path,
    sync::OnceLock,
};

use windows::{
    Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
            FileBasicInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
        },
        System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
    },
    core::{s, w},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File,
    /// A symbolic link or a junction, which is never followed.
    Link,
    Other,
}

/// `fs.lstatSync(path, { bigint: true })`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stat {
    pub kind: Kind,
    pub size: u64,
    pub device: u64,
    pub file: u64,
    pub modified_ns: i64,
    /// The change time, which Rust's metadata does not have.
    pub changed_ns: i64,
}

impl Stat {
    pub fn modified_ms(&self) -> f64 {
        milliseconds(self.modified_ns)
    }

    pub fn changed_ms(&self) -> f64 {
        milliseconds(self.changed_ns)
    }

    /// The volume and file number, which a renamed or moved file keeps.
    pub fn identity(&self) -> String {
        format!("{}:{}", self.device, self.file)
    }

    fn new(attributes: u32, size: i64, device: u32, file: u64, modified: i64, changed: i64) -> Self {
        let has = |flag: windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES| attributes & flag.0 != 0;
        let kind = if has(FILE_ATTRIBUTE_REPARSE_POINT) {
            Kind::Link
        } else if has(FILE_ATTRIBUTE_DIRECTORY) {
            Kind::Folder
        } else if has(FILE_ATTRIBUTE_DEVICE) {
            Kind::Other
        } else {
            Kind::File
        };
        Self {
            kind,
            size: if kind == Kind::Folder { 0 } else { size as u64 },
            device: device.into(),
            file,
            modified_ns: since_1970(modified),
            changed_ns: since_1970(changed),
        }
    }
}

/// Node's `mtimeMs`: seconds and nanoseconds are added as floating point numbers.
fn milliseconds(nanoseconds: i64) -> f64 {
    const SECOND: i64 = 1_000_000_000;
    nanoseconds.div_euclid(SECOND) as f64 * 1000. + nanoseconds.rem_euclid(SECOND) as f64 / 1_000_000.
}

/// Nanoseconds from a count of 100 nanoseconds since 1601.
fn since_1970(time: i64) -> i64 {
    (time - 116_444_736_000_000_000) * 100
}

/// `FILE_STAT_BASIC_INFORMATION`, which the bindings do not have.
#[repr(C)]
#[derive(Default)]
struct StatBasic {
    file: i64,
    created: i64,
    accessed: i64,
    written: i64,
    changed: i64,
    allocated: i64,
    size: i64,
    attributes: u32,
    reparse_tag: u32,
    links: u32,
    device_type: u32,
    characteristics: u32,
    reserved: u32,
    volume: i64,
    file_128: [u8; 16],
}

type ByName = unsafe extern "system" fn(*const u16, i32, *mut c_void, u32) -> i32;

/// `GetFileInformationByName`, which answers without opening the file. Windows 10 lacks it, so
/// it is looked up instead of linked.
fn by_name() -> Option<ByName> {
    static FUNCTION: OnceLock<Option<ByName>> = OnceLock::new();
    *FUNCTION.get_or_init(|| {
        // SAFETY: the function has had this signature since it was introduced.
        unsafe {
            let library = GetModuleHandleW(w!("api-ms-win-core-file-l2-1-4.dll")).ok()?;
            let function = GetProcAddress(library, s!("GetFileInformationByName"))?;
            Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, ByName>(function))
        }
    })
}

/// Nothing when the file does not exist.
pub fn read(path: &Path) -> io::Result<Option<Stat>> {
    match quick(path) {
        // Links and odd volumes take the long way.
        Some(stat) if stat.kind != Kind::Link => return Ok(Some(stat)),
        _ => {}
    }
    match from_handle(path) {
        Ok(stat) => Ok(Some(stat)),
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Like [`read`], failing for a missing file.
pub fn existing(path: &Path) -> io::Result<Stat> {
    read(path)?.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, path.display().to_string()))
}

fn quick(path: &Path) -> Option<Stat> {
    const FILE_STAT_BASIC_BY_NAME_INFO: i32 = 3;
    const LONGEST: usize = 247;
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    if name.len() > LONGEST {
        return None;
    }
    let mut found = StatBasic::default();
    // SAFETY: the name ends with a zero and the buffer has the size given.
    let known = unsafe {
        by_name()?(
            name.as_ptr(),
            FILE_STAT_BASIC_BY_NAME_INFO,
            (&raw mut found).cast(),
            size_of::<StatBasic>() as u32,
        )
    };
    (known != 0).then(|| {
        Stat::new(found.attributes, found.size, found.volume as u32, found.file as u64, found.written, found.changed)
    })
}

fn from_handle(path: &Path) -> io::Result<Stat> {
    let file: OwnedHandle = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(path)?
        .into();
    let handle = HANDLE(file.as_raw_handle());
    let (mut information, mut basic) = (BY_HANDLE_FILE_INFORMATION::default(), FILE_BASIC_INFO::default());
    // SAFETY: the handle is open and both buffers have the size given.
    unsafe {
        GetFileInformationByHandle(handle, &mut information)?;
        GetFileInformationByHandleEx(
            handle,
            FileBasicInfo,
            (&raw mut basic).cast(),
            size_of::<FILE_BASIC_INFO>() as u32,
        )?;
    }
    let join = |high: u32, low: u32| u64::from(high) << 32 | u64::from(low);
    Ok(Stat::new(
        information.dwFileAttributes,
        join(information.nFileSizeHigh, information.nFileSizeLow) as i64,
        information.dwVolumeSerialNumber,
        join(information.nFileIndexHigh, information.nFileIndexLow),
        basic.LastWriteTime,
        basic.ChangeTime,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ways_of_asking_agree_and_a_rename_keeps_the_identity() {
        let folder = tempfile::tempdir().unwrap();
        let (first, second) = (folder.path().join("a.png"), folder.path().join("b.png"));
        std::fs::write(&first, "image").unwrap();
        let stat = read(&first).unwrap().unwrap();
        assert_eq!((stat.kind, stat.size), (Kind::File, 5));
        assert_eq!(from_handle(&first).unwrap(), stat);
        assert_eq!(read(folder.path()).unwrap().unwrap().kind, Kind::Folder);
        std::fs::rename(&first, &second).unwrap();
        assert_eq!(read(&second).unwrap().unwrap().identity(), stat.identity());
        assert_eq!(read(&first).unwrap(), None);
        assert_eq!(read(&second.join("c")).unwrap(), None);
    }

    #[test]
    fn times_are_added_as_node_adds_them() {
        assert_eq!(crate::support::js::number(milliseconds(1798138938068885700)), "1798138938068.8857");
        assert_eq!(crate::support::js::number(milliseconds(1711956244090008600)), "1711956244090.0085");
    }
}
#[cfg(test)]
mod scratch {
    #[test]
    fn scratch_stat() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/js/stat.json");
        let rows: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        for row in rows {
            let path = std::path::Path::new(row["path"].as_str().unwrap());
            for stat in [super::read(path).unwrap().unwrap(), super::from_handle(path).unwrap()] {
                println!("{} {:?} {} {} {} {} {}", path.display(), stat.kind, stat.identity() == format!("{}:{}", row["dev"].as_str().unwrap(), row["ino"].as_str().unwrap()),
                    stat.modified_ns.to_string() == row["m"], stat.changed_ns.to_string() == row["c"], serde_json::json!(stat.modified_ms()) == row["mm"], stat.size.to_string() == row["size"]);
            }
            println!("   quick {}", super::quick(path).is_some());
        }
    }
}
