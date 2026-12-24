//! Which programs run, asked of the kernel. Unlike a process list of another program this also names the file of
//! one that runs as administrator while the manager does not.

use std::os::windows::ffi::OsStringExt;

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
            },
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
    },
    core::PWSTR,
};

use crate::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunningProgram {
    pub name: String,
    pub pid: u32,
    /// Nothing when Windows does not tell, as for some protected processes.
    pub file: Option<PathBuf>,
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is this value's own.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn image_of(pid: u32) -> Option<PathBuf> {
    let mut text = vec![0_u16; 32768];
    let mut length = text.len() as u32;
    // SAFETY: `length` is the size of `text`, both outlive the call.
    unsafe {
        let process = Handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(text.as_mut_ptr()), &mut length).ok()?;
    }
    Some(std::ffi::OsString::from_wide(&text[..length as usize]).into())
}

/// The running programs with one of `names`, whatever their case.
pub fn running_programs(names: &[&str]) -> Result<Vec<RunningProgram>> {
    // Outside ASCII too: `eq_ignore_ascii_case` would miss programs with other letters.
    let wanted: Vec<String> = names.iter().map(|name| name.to_lowercase()).collect();
    let mut found = Vec::new();
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: `entry` states its size and outlives every call.
    unsafe {
        let snapshot = Handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
        let mut more = Process32FirstW(snapshot.0, &mut entry).is_ok();
        while more {
            let end = entry.szExeFile.iter().position(|unit| *unit == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
            if wanted.contains(&name.to_lowercase()) {
                found.push(RunningProgram { name, pid: entry.th32ProcessID, file: image_of(entry.th32ProcessID) });
            }
            more = Process32NextW(snapshot.0, &mut entry).is_ok();
        }
    }
    Ok(found)
}

/// Whether a program with one of these names runs. A listing that fails counts as not running.
pub fn any_running(names: &[&str]) -> bool {
    running_programs(names).is_ok_and(|programs| !programs.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_program_is_listed_with_its_file() {
        let file = std::env::current_exe().unwrap();
        let name = file.file_name().unwrap().to_string_lossy().to_uppercase();
        let found = running_programs(&[&name, "no-such-program.exe"]).unwrap();
        let this = found.iter().find(|program| program.pid == std::process::id()).unwrap();
        assert!(paths::same(this.file.as_ref().unwrap(), &file));
    }
}
