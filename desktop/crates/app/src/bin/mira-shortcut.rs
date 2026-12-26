//! Compatibility entry point for shortcuts and Steam links created before Mira.
#![windows_subsystem = "windows"]

use std::{env, io, process::Command};

use windows::{
    Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
    core::{HSTRING, w},
};

fn start() -> io::Result<()> {
    let current = env::current_exe()?;
    if current.ends_with("Mira.exe") {
        return Err(io::Error::other("The shortcut launcher cannot replace Mira.exe."));
    }
    let executable = current.with_file_name("Mira.exe");
    Command::new(executable)
        .args(env::args_os().skip(1))
        .spawn()?;
    Ok(())
}

fn main() {
    if let Err(error) = start() {
        let message = HSTRING::from(format!("Mira.exe\n{error}"));
        // SAFETY: both strings live through the call.
        unsafe { MessageBoxW(None, &message, w!("Mira"), MB_OK | MB_ICONERROR) };
        std::process::exit(1);
    }
}
