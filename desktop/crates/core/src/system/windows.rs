//! This process, the words of command lines, and what file errors mean.

use std::{env, fs, io, sync::LazyLock};

use regex::Regex;
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE},
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

use crate::prelude::*;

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

/// The words of arguments the user typed. Quotes hold a word together and are taken off.
pub fn parse_launch_args(text: &str) -> Vec<String> {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""[^"]*"|'[^']*'|\S+"#).unwrap());
    let quote = ['"', '\''];
    let words = WORD.find_iter(text).map(|word| word.as_str());
    words.map(|word| word.strip_prefix(quote).unwrap_or(word)).map(|word| word.strip_suffix(quote).unwrap_or(word).to_owned()).collect()
}

/// Whether only an administrator may write there.
fn is_protected_path(path: &Path) -> bool {
    ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "SystemRoot"]
        .iter()
        .filter_map(env::var_os)
        .any(|root| !root.is_empty() && paths::is_inside(path, root))
}

/// What a failed file operation means and what the user can do about it. `operation` names it.
pub fn describe_file_error(error: &io::Error, path: &Path, operation: &str) -> String {
    let target = if path.as_os_str().is_empty() {
        String::new()
    } else {
        t!("backend.system.windows.targetPathDetail", targetPath = path.display())
    };
    match error.raw_os_error() {
        // Access denied.
        Some(5) => {
            let advice = if is_protected_path(path) { "protectedPathAdvice" } else { "permissionAdvice" };
            t!(
                "backend.system.windows.writeDenied",
                code = "EPERM",
                syscall = operation,
                advice = t!(format!("backend.system.windows.{advice}")),
                targetSuffix = target
            )
        }
        // Another program has the file open or locked a part of it.
        Some(32 | 33) => t!("backend.system.windows.fileBusy", targetSuffix = target),
        // Another drive.
        Some(17) => t!("backend.system.windows.crossDeviceMove", targetSuffix = target),
        _ => error.to_string(),
    }
}

/// Creates a folder when it is missing. Fails with an explanation when that is not possible.
/// `label` is what the error calls the folder.
pub fn probe_writable_directory(folder: &Path, label: &str) -> Result<()> {
    ensure!(!folder.as_os_str().is_empty(), t!("backend.system.windows.emptyWritePath", label = label));
    fs::create_dir_all(folder).map_err(|error| {
        let reason = describe_file_error(&error, folder, "write-test");
        Error::msg(t!("backend.system.windows.pathNotWritable", label = label, windowsFileOperationError = reason))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_words_stay_together() {
        assert_eq!(parse_launch_args(r#" -a "b c"  'd e' -x="y z" "" "#), ["-a", "b c", "d e", "-x=\"y", "z", ""]);
        assert!(parse_launch_args("  ").is_empty());
    }
}
