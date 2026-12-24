//! Starting other programs.

use std::{
    ffi::OsStr,
    io::Read,
    os::windows::process::CommandExt as _,
    path::Path,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, bail};
use windows::{
    Win32::{
        Foundation::ERROR_ELEVATION_REQUIRED,
        System::{
            Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
            Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW},
        },
        UI::{
            Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

/// One argument in the form a program reads back as it was, for a call that takes them as one text.
pub fn quote_argument(value: &str) -> String {
    let mut quoted = String::from('"');
    let mut backslashes = 0;
    for letter in value.chars() {
        if letter == '"' {
            // Backslashes count as such only in front of a quote.
            quoted.extend(std::iter::repeat_n('\\', backslashes + 1));
        }
        backslashes = if letter == '\\' { backslashes + 1 } else { 0 };
        quoted.push(letter);
    }
    quoted.extend(std::iter::repeat_n('\\', backslashes));
    quoted.push('"');
    quoted
}

/// Runs a console program without its window and waits for it. It is ended after `timeout`.
pub fn run_hidden(program: impl AsRef<OsStr>, args: &[&str], timeout: Duration) -> Result<Output> {
    let program = program.as_ref();
    let mut child = Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| program.display().to_string())?;
    fn collect(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            bytes
        })
    }
    let output = child.stdout.take().map(collect);
    let errors = child.stderr.take().map(collect);
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            bail!("{} did not finish in time", program.display());
        }
        thread::sleep(Duration::from_millis(10));
    };
    let read = |pipe: Option<thread::JoinHandle<Vec<u8>>>| pipe.and_then(|pipe| pipe.join().ok()).unwrap_or_default();
    Ok(Output { status, stdout: read(output), stderr: read(errors) })
}

fn shell_execute(verb: PCWSTR, program: &Path, folder: &Path, arguments: &str) -> Result<()> {
    let (file, folder, arguments) = (HSTRING::from(program), HSTRING::from(folder), HSTRING::from(arguments));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb,
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        lpDirectory: PCWSTR(folder.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the texts outlive the call, and COM is left again exactly when it was entered here.
    unsafe {
        let entered = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let result = ShellExecuteExW(&mut info);
        if entered {
            CoUninitialize();
        }
        result.with_context(|| program.display().to_string())
    }
}

/// Opens a program the way Explorer does: Windows asks for permission when it needs an administrator.
/// `arguments` are passed on as they are; see [`quote_argument`].
pub fn open_with_shell(program: &Path, folder: &Path, arguments: &str) -> Result<()> {
    shell_execute(PCWSTR::null(), program, folder, arguments)
}

fn quoted(args: &[impl AsRef<str>]) -> String {
    args.iter().map(|word| quote_argument(word.as_ref())).collect::<Vec<_>>().join(" ")
}

/// Starts a program that goes on by itself, with the rights of this process. One that insists on an administrator
/// is started with Windows asking for permission.
pub fn start(program: &Path, folder: &Path, args: &[impl AsRef<str>]) -> Result<()> {
    let started = Command::new(program)
        .args(args.iter().map(AsRef::as_ref))
        .current_dir(folder)
        // Without a console window; a program with windows shows them all the same.
        .creation_flags(CREATE_NO_WINDOW.0 | CREATE_NEW_PROCESS_GROUP.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match started {
        Err(error) if error.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED.0 as i32) => {
            open_with_shell(program, folder, &quoted(args))
        }
        result => result.map(|_| ()).with_context(|| program.display().to_string()),
    }
}

/// [`start`] with administrator rights, for which Windows asks unless this process has them.
pub fn start_elevated(program: &Path, folder: &Path, args: &[impl AsRef<str>]) -> Result<()> {
    if super::windows::is_process_elevated() {
        return start(program, folder, args);
    }
    shell_execute(w!("runas"), program, folder, &quoted(args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_quoted_so_that_programs_read_them_back() {
        assert_eq!(quote_argument("a b"), r#""a b""#);
        assert_eq!(quote_argument(r#"C:\x\"#), r#""C:\x\\""#);
        assert_eq!(quote_argument(r#"a\"b\c"#), r#""a\\\"b\c""#);
    }

    #[test]
    fn output_is_read_and_a_hanging_program_is_ended() {
        let output = run_hidden("cmd.exe", &["/d", "/c", "echo hello & exit 3"], Duration::from_secs(20)).unwrap();
        assert_eq!((String::from_utf8_lossy(&output.stdout).trim(), output.status.code()), ("hello", Some(3)));
        assert!(run_hidden("ping.exe", &["-n", "20", "127.0.0.1"], Duration::from_millis(300)).is_err());
        assert!(run_hidden("no-such-program.exe", &[], Duration::from_secs(1)).is_err());
    }

    #[test]
    fn a_started_program_goes_on_by_itself_with_its_words() {
        let folder = tempfile::tempdir().unwrap();
        let command = "echo %~1>said & move said done";
        start(Path::new(r"C:\Windows\System32\cmd.exe"), folder.path(), &["/d", "/c", command]).unwrap();
        let done = folder.path().join("done");
        let started = Instant::now();
        while !done.exists() && started.elapsed() < Duration::from_secs(20) {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(done.exists());
        assert!(start(Path::new("no-such-program.exe"), folder.path(), &["x"]).is_err());
    }
}
