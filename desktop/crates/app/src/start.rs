//! What happens before the first window: whether this process is to be the manager at all, and its settings.

use std::{env, fs, process::exit};

use qaqr_core::{
    desktop::lifecycle,
    error::{Error, Result},
    paths,
    runtime::{
        random_executable::{self, ManagerStart},
        single_instance::{self, Claim, Lock},
    },
    t,
};
use windows::{
    Win32::UI::{
        Shell::SetCurrentProcessExplicitAppUserModelID,
        WindowsAndMessaging::{MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW},
    },
    core::HSTRING,
};

/// What the running program has from its start.
pub struct Started {
    /// Keeps other managers off this profile.
    pub lock: Lock,
    /// The name of the window: the random one this process runs under, or the program's.
    pub title: String,
}

/// `--data <folder>` works on the Mods and loader data of another installation, so that a copy of the program can be
/// tried on them. Programs this one starts get the choice along.
pub fn choose_data_folder() {
    let mut arguments = env::args_os().skip(1);
    if arguments.any(|argument| argument == "--data")
        && let Some(folder) = arguments.next()
    {
        // SAFETY: nothing else runs yet that could read the environment.
        unsafe { env::set_var("QAQR_DATA_DIR", folder) };
    }
}

/// Returns when this process is the manager. Otherwise the process ends here.
pub fn begin() -> Started {
    let lock = match claim() {
        Ok(Claim::First(lock)) => lock,
        Ok(Claim::Running) => exit(0),
        Err(error) => fail(&profile_unreadable(&error)),
    };
    let wanted = random_executable::read_settings(paths::profile_dir()).manager;
    let name = match random_executable::start_manager(env::args_os().skip(1).collect(), wanted) {
        Ok(ManagerStart::Stay { name }) => name,
        Ok(ManagerStart::Handover(next)) => {
            // The next process takes the profile over, which it cannot while this one has it.
            drop(lock);
            match next.start() {
                Ok(()) => exit(0),
                Err(error) => fail(&t!("backend.index.installationWritableAdvice", reason = format!("{error:#}"))),
            }
        }
        Err(error) => fail(&t!("backend.index.installationWritableAdvice", reason = format!("{error:#}"))),
    };
    if let Err(error) = lifecycle::initialize() {
        fail(&profile_unreadable(&error));
    }
    let title = name.unwrap_or_else(|| qaqr_core::APP_NAME.into());
    // SAFETY: the text lives during the call.
    if let Err(error) = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(title.as_str())) } {
        log::warn!("the taskbar groups this program by its file: {error}");
    }
    Started { lock, title }
}

fn claim() -> Result<Claim> {
    fs::create_dir_all(paths::profile_dir())?;
    single_instance::claim()
}

fn profile_unreadable(error: &Error) -> String {
    t!("desktop.start.profileUnreadable", folder = paths::profile_dir().display(), reason = format!("{error:#}"))
}

/// Says why the program cannot start, and ends it with an error.
fn fail(reason: &str) -> ! {
    log::error!("start: {reason}");
    lifecycle::finish();
    let (title, reason) = (HSTRING::from(t!("backend.index.startupFailed")), HSTRING::from(reason));
    // SAFETY: the texts live during the call.
    unsafe { MessageBoxW(None, &reason, &title, MB_OK | MB_SETFOREGROUND | MB_ICONERROR) };
    exit(1)
}
