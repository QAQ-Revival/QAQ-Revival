//! What Windows knows about this process, other programs and files.

use std::{
    ffi::OsString,
    fs, io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::{Duration, Instant},
};

use anyhow::{Context, Error, Result, bail};
use regex::Regex;
use windows::{
    Win32::{
        Foundation::{CloseHandle, FILETIME, HANDLE, HLOCAL, HWND, LocalFree},
        Security::{
            Cryptography::{
                CERT_NAME_ATTR_TYPE, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CertGetNameStringW, CryptProtectData,
                CryptUnprotectData, szOID_ORGANIZATION_NAME,
            },
            GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
            WinTrust::{
                WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CHOICE_FILE,
                WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvCertFromChain,
                WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
            },
        },
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW},
        System::{
            Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree, CoUninitialize},
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
            },
            Threading::{
                GetCurrentProcess, GetProcessTimes, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
            },
        },
        UI::Shell::{FOLDERID_Desktop, FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    },
    core::{GUID, HSTRING, PCWSTR, PWSTR},
};

use crate::support::paths;

/// Whether this process runs with an administrator's rights.
pub fn is_process_elevated() -> bool {
    static ELEVATED: LazyLock<bool> = LazyLock::new(|| {
        let mut token = HANDLE::default();
        let mut elevation = TOKEN_ELEVATION::default();
        let size = size_of::<TOKEN_ELEVATION>() as u32;
        let mut returned = 0;
        // SAFETY: the token is closed once, and `elevation` is `size` bytes long and outlives the call.
        unsafe {
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
                return false;
            }
            let read = GetTokenInformation(token, TokenElevation, Some((&raw mut elevation).cast()), size, &mut returned);
            let _ = CloseHandle(token);
            read.is_ok() && elevation.TokenIsElevated != 0
        }
    });
    *ELEVATED
}

/// COM on this thread for as long as the value lives.
pub struct Apartment(bool);

impl Apartment {
    /// The thread may be in another apartment already; then that one stays.
    pub fn enter() -> Self {
        // SAFETY: left again exactly when it was entered here.
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok())
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// The words of arguments the user typed. Quotes hold a word together and are taken off.
pub fn parse_launch_args(text: &str) -> Vec<String> {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""[^"]*"|'[^']*'|\S+"#).unwrap());
    let quote = ['"', '\''];
    let words = WORD.find_iter(text).map(|word| word.as_str());
    words.map(|word| word.strip_prefix(quote).unwrap_or(word)).map(|word| word.strip_suffix(quote).unwrap_or(word).to_owned()).collect()
}

/// A program that is running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub name: String,
    pub pid: u32,
    pub parent: u32,
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is this value's own.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Every running program.
pub fn processes() -> Result<Vec<Process>> {
    let mut found = Vec::new();
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: the snapshot is closed when the function ends and `entry` carries its size.
    unsafe {
        let snapshot = Handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
        let mut more = Process32FirstW(snapshot.0, &mut entry);
        while more.is_ok() {
            let end = entry.szExeFile.iter().position(|unit| *unit == 0).unwrap_or(entry.szExeFile.len());
            found.push(Process {
                name: String::from_utf16_lossy(&entry.szExeFile[..end]),
                pid: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
            });
            more = Process32NextW(snapshot.0, &mut entry);
        }
    }
    Ok(found)
}

/// The file a program runs from. Also known for one that runs as administrator while the
/// manager does not; nothing for some protected ones.
pub fn process_file(pid: u32) -> Option<PathBuf> {
    let mut buffer = vec![0_u16; 32768];
    let mut length = buffer.len() as u32;
    // SAFETY: `length` is the size of `buffer`, both outlive the call.
    unsafe {
        let process = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length).ok()?;
    }
    Some(OsString::from_wide(&buffer[..length as usize]).into())
}

/// Whether a program of this file name is running.
pub fn is_process_running(name: &str) -> bool {
    match processes() {
        Ok(running) => running.iter().any(|process| process.name.eq_ignore_ascii_case(name)),
        Err(error) => {
            log::warn!("running programs are unknown: {error:#}");
            false
        }
    }
}

/// Waits until a program of this name runs. False when it did not appear in time.
pub fn wait_for_process(name: &str, timeout: Duration) -> bool {
    let started = Instant::now();
    loop {
        if is_process_running(name) {
            return true;
        }
        if started.elapsed() >= timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// The running programs whose file is directly in `folder`.
pub fn processes_from(folder: &Path) -> Result<Vec<Process>> {
    let is_there = |process: &Process| process_file(process.pid).is_some_and(|file| file.parent().is_some_and(|parent| paths::same(parent, folder)));
    Ok(processes()?.into_iter().filter(is_there).collect())
}

fn started_at(process: HANDLE) -> u64 {
    let mut times = [FILETIME::default(); 4];
    let [created, ended, kernel, user] = &mut times;
    // SAFETY: the four times outlive the call.
    let _ = unsafe { GetProcessTimes(process, created, ended, kernel, user) };
    u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime)
}

/// Ends a program and everything it started.
pub fn end_process_tree(pid: u32) {
    // SAFETY: only handles opened here are used, and each is closed once.
    let open = |pid| unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok().map(Handle);
    let Some(root) = open(pid) else { return };
    let running = processes().unwrap_or_default();
    let mut tree = vec![(pid, started_at(root.0), root)];
    let mut next = 0;
    while next < tree.len() {
        let (parent, parent_started) = (tree[next].0, tree[next].1);
        next += 1;
        for child in running.iter().filter(|process| process.parent == parent && process.pid != parent) {
            // A program keeps the number of a parent that is gone, and numbers are used again.
            if let Some(handle) = open(child.pid)
                && started_at(handle.0) >= parent_started
                && !tree.iter().any(|known| known.0 == child.pid)
            {
                tree.push((child.pid, started_at(handle.0), handle));
            }
        }
    }
    for (_, _, handle) in &tree {
        let _ = unsafe { TerminateProcess(handle.0, 1) };
    }
}

fn is_protected_path(path: &Path) -> bool {
    ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "SystemRoot"]
        .iter()
        .filter_map(std::env::var_os)
        .any(|root| paths::is_inside(path, root))
}

/// The name Node has for a Windows error, as users know it from messages and guides.
fn error_name(error: &io::Error) -> Option<&'static str> {
    Some(match error.raw_os_error()? {
        5 | 1314 => "EPERM",
        740 | 1920 => "EACCES",
        32 | 33 | 170 | 1224 => "EBUSY",
        17 => "EXDEV",
        _ => return None,
    })
}

/// Explains a failed file operation: what is in the way and what helps. Other errors stay as
/// they are.
pub fn describe_file_error(error: Error, path: Option<&Path>, operation: &str) -> Error {
    let name = error.chain().find_map(|cause| cause.downcast_ref::<io::Error>()).and_then(error_name);
    let Some(name) = name else { return error };
    let target = path.map(|path| crate::t!("backend.system.windows.targetPathDetail", targetPath = path.display())).unwrap_or_default();
    let text = match name {
        "EBUSY" => crate::t!("backend.system.windows.fileBusy", targetSuffix = target),
        "EXDEV" => crate::t!("backend.system.windows.crossDeviceMove", targetSuffix = target),
        _ => {
            let is_protected = path.is_some_and(is_protected_path);
            let advice = if is_protected { "protectedPathAdvice" } else { "permissionAdvice" };
            let advice = crate::t!(format!("backend.system.windows.{advice}"));
            crate::t!("backend.system.windows.writeDenied", code = name, syscall = operation, advice = advice, targetSuffix = target)
        }
    };
    error.context(text)
}

/// Makes a folder and checks that files can be written there. `label` names it for the user.
pub fn probe_writable_directory(folder: &Path, label: &str) -> Result<()> {
    if folder.as_os_str().is_empty() {
        bail!(crate::t!("backend.system.windows.emptyWritePath", label = label));
    }
    let probe = || {
        fs::create_dir_all(folder)?;
        let file = folder.join(format!(".qaqr-write-test-{}", uuid::Uuid::new_v4().simple()));
        fs::File::create_new(&file)?;
        fs::remove_file(file)
    };
    probe().map_err(|error| {
        let reason = describe_file_error(error.into(), Some(folder), "write-test");
        Error::msg(crate::t!("backend.system.windows.pathNotWritable", label = label, windowsFileOperationError = reason))
    })
}

/// The user's folder for downloads, wherever they moved it.
pub fn downloads_folder() -> PathBuf {
    known_folder(&FOLDERID_Downloads, "Downloads")
}

/// The user's desktop, wherever they moved it.
pub fn desktop_folder() -> PathBuf {
    known_folder(&FOLDERID_Desktop, "Desktop")
}

/// `usual` is its name in the profile, for when Windows does not know the folder.
fn known_folder(id: &GUID, usual: &str) -> PathBuf {
    // SAFETY: Windows allocates the text, which is freed once after it was copied.
    let known = unsafe {
        SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map(|text| {
            let folder = PathBuf::from(OsString::from_wide(text.as_wide()));
            CoTaskMemFree(Some(text.0.cast()));
            folder
        })
    };
    known.unwrap_or_else(|_| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(usual))
}

/// What a program or library says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileVersion {
    pub product_name: String,
    /// The text, which may hold anything; [`numbers`](Self::numbers) are the real version.
    pub product_version: String,
    pub file_version: String,
    pub description: String,
    /// The version of the file, four numbers.
    pub numbers: [u16; 4],
    pub product_numbers: [u16; 4],
}

impl FileVersion {
    /// `1.2.3.4`.
    pub fn text(&self) -> String {
        self.numbers.map(|number| number.to_string()).join(".")
    }
}

/// Nothing when the file has no version information or cannot be read.
pub fn file_version(file: &Path) -> Option<FileVersion> {
    let name = HSTRING::from(file);
    // SAFETY: `data` holds the block for as long as the pointers into it are used, and Windows
    // returns lengths within it.
    unsafe {
        let size = GetFileVersionInfoSizeW(&name, None);
        let mut data = vec![0_u8; size as usize];
        if size == 0 {
            return None;
        }
        GetFileVersionInfoW(&name, None, size, data.as_mut_ptr().cast()).ok()?;
        let query = |path: &str| {
            let (mut value, mut length) = (std::ptr::null_mut(), 0);
            let found = VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(path), &mut value, &mut length).as_bool();
            (found && !value.is_null() && length > 0).then_some((value, length as usize))
        };
        let mut version = FileVersion::default();
        if let Some((value, length)) = query("\\")
            && length >= size_of::<VS_FIXEDFILEINFO>()
        {
            let fixed = value.cast::<VS_FIXEDFILEINFO>().read_unaligned();
            let split = |high: u32, low: u32| [(high >> 16) as u16, high as u16, (low >> 16) as u16, low as u16];
            version.numbers = split(fixed.dwFileVersionMS, fixed.dwFileVersionLS);
            version.product_numbers = split(fixed.dwProductVersionMS, fixed.dwProductVersionLS);
        }
        let languages = query("\\VarFileInfo\\Translation").map(|(value, length)| {
            std::slice::from_raw_parts(value.cast::<[u16; 2]>(), length / 4).to_vec()
        });
        // Some files declare a language they have no texts in.
        let tables: Vec<[u16; 2]> = languages.unwrap_or_default().into_iter().chain([[0x409, 1200], [0x409, 1252], [0, 1200]]).collect();
        let text = |name: &str| {
            tables.iter().find_map(|[language, page]| {
                let (value, length) = query(&format!("\\StringFileInfo\\{language:04x}{page:04x}\\{name}"))?;
                let text = std::slice::from_raw_parts(value.cast::<u16>(), length);
                let end = text.iter().position(|unit| *unit == 0).unwrap_or(length);
                Some(String::from_utf16_lossy(&text[..end]).trim().to_owned())
            })
        };
        version.product_name = text("ProductName").unwrap_or_default();
        version.product_version = text("ProductVersion").unwrap_or_default();
        version.file_version = text("FileVersion").unwrap_or_default();
        version.description = text("FileDescription").unwrap_or_default();
        Some(version)
    }
}

/// The organization a file's signature names. Nothing when the file is unsigned, was changed after it
/// was signed, or the signature leads to no authority Windows trusts.
pub fn trusted_organization(file: &Path) -> Option<String> {
    let path = HSTRING::from(file);
    let mut target = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        hFile: HANDLE::default(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut target },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let mut run = |data: &mut WINTRUST_DATA| {
        // SAFETY: `data` and everything it points to outlive the call.
        unsafe { WinVerifyTrust(HWND::default(), &mut action, std::ptr::from_mut(data).cast()) }
    };
    let organization = if run(&mut data) == 0 { signer_organization(&data) } else { None };
    // Frees what the check kept, whatever its answer was.
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    run(&mut data);
    organization
}

fn signer_organization(data: &WINTRUST_DATA) -> Option<String> {
    // SAFETY: the pointers belong to the state of a finished check, which is closed after this.
    unsafe {
        let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
        if provider.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0);
        if signer.is_null() {
            return None;
        }
        let certificate = WTHelperGetProvCertFromChain(signer, 0);
        let certificate = certificate.as_ref()?.pCert;
        let kind = Some(szOID_ORGANIZATION_NAME.0.cast());
        let length = CertGetNameStringW(certificate, CERT_NAME_ATTR_TYPE, 0, kind, None);
        let mut name = vec![0; length as usize];
        CertGetNameStringW(certificate, CERT_NAME_ATTR_TYPE, 0, kind, Some(&mut name));
        name.pop();
        Some(String::from_utf16_lossy(&name)).filter(|name| !name.is_empty())
    }
}

fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr().cast_mut() }
}

/// SAFETY: `output` is a block Windows allocated with `LocalAlloc`.
unsafe fn take(output: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    unsafe {
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        bytes
    }
}

/// Encrypts bytes so that only this Windows account can read them. `purpose` is part of the key.
pub fn protect(bytes: &[u8], purpose: &str) -> Result<Vec<u8>> {
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the inputs are only read and outlive the call; `take` frees what Windows allocated.
    unsafe {
        CryptProtectData(&blob(bytes), PCWSTR::null(), Some(&blob(purpose.as_bytes())), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            .context("DPAPI")?;
        Ok(take(output))
    }
}

/// The counterpart of [`protect`]. Fails for bytes of another account or purpose.
pub fn unprotect(bytes: &[u8], purpose: &str) -> Result<Vec<u8>> {
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: as in `protect`.
    unsafe {
        CryptUnprotectData(&blob(bytes), None, Some(&blob(purpose.as_bytes())), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            .context("DPAPI")?;
        Ok(take(output))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system(name: &str) -> PathBuf {
        PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join(name)
    }

    #[test]
    fn quoted_words_stay_together() {
        assert_eq!(parse_launch_args(r#" -a "b c"  'd e' -x="y z" "" "#), ["-a", "b c", "d e", "-x=\"y", "z", ""]);
        assert!(parse_launch_args("  ").is_empty());
    }

    #[test]
    fn this_program_is_found_by_name_and_folder() {
        let file = std::env::current_exe().unwrap();
        assert!(is_process_running(&file.file_name().unwrap().to_string_lossy().to_uppercase()));
        assert!(paths::same(process_file(std::process::id()).unwrap(), &file));
        let here = processes_from(file.parent().unwrap()).unwrap();
        assert!(here.iter().any(|process| process.pid == std::process::id()));
    }

    #[test]
    fn a_refused_write_is_explained_and_other_errors_stay() {
        let folder = system("drivers");
        let refused = io::Error::from_raw_os_error(5);
        let error = describe_file_error(refused.into(), Some(&folder), "rename").to_string();
        assert!(error.contains("EPERM，rename") && error.contains("Program Files/Windows") && error.contains("drivers"), "{error}");
        let error = describe_file_error(Error::new(io::Error::from_raw_os_error(32)).context("a.ini"), None, "");
        assert_eq!(error.to_string(), crate::t!("backend.system.windows.fileBusy", targetSuffix = ""));
        assert!(crate::error::is_canceled(&describe_file_error(crate::error::canceled(), None, "")));
        assert!(probe_writable_directory(Path::new(""), "目录").is_err());
        let writable = tempfile::tempdir().unwrap();
        probe_writable_directory(&writable.path().join("a/b"), "目录").unwrap();
        assert_eq!(fs::read_dir(writable.path().join("a/b")).unwrap().count(), 0);
    }

    #[test]
    fn versions_are_read() {
        let version = file_version(&system("kernel32.dll")).unwrap();
        // Windows tells programs without a manifest 6.2 as the file version of its own libraries.
        assert!(version.product_name.contains("Windows") && version.product_numbers[0] >= 10, "{version:?}");
        assert_eq!(file_version(&system("drivers\\etc\\hosts")), None);
    }

    #[test]
    fn a_changed_file_loses_its_signature() {
        // This one carries its signature itself; most of Windows is signed through catalogs.
        let signed = [r"WindowsPowerShell\v1.0\powershell.exe", "ntdll.dll", "kernel32.dll", "ntoskrnl.exe"]
            .map(system)
            .into_iter()
            .find_map(|file| Some((trusted_organization(&file)?, file)));
        let (organization, file) = signed.expect("no embedded signature in System32");
        assert_eq!(organization, "Microsoft Corporation");
        let folder = tempfile::tempdir().unwrap();
        let copy = folder.path().join("copy.dll");
        let mut bytes = fs::read(file).unwrap();
        fs::write(&copy, &bytes).unwrap();
        assert_eq!(trusted_organization(&copy).as_deref(), Some("Microsoft Corporation"));
        let middle = bytes.len() / 2;
        bytes[middle] ^= 1;
        fs::write(&copy, &bytes).unwrap();
        assert_eq!(trusted_organization(&copy), None);
        assert_eq!(trusted_organization(&folder.path().join("missing.dll")), None);
    }

    #[test]
    fn the_downloads_folder_is_known() {
        assert!(downloads_folder().is_absolute());
    }

    #[test]
    fn protected_bytes_open_only_for_their_purpose() {
        let secret = protect("密钥".as_bytes(), "a").unwrap();
        assert_eq!(unprotect(&secret, "a").unwrap(), "密钥".as_bytes());
        assert!(unprotect(&secret, "b").is_err());
    }
}
