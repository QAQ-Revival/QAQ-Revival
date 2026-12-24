//! The part of NVIDIA's driver interface used here: the settings its control panel and the NVIDIA App
//! store. `nvapi64.dll` comes with the driver and is loaded when first needed.

use std::{
    ffi::c_void,
    ptr,
    sync::{Mutex, OnceLock, PoisonError},
};

use windows::{
    Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    core::{s, w},
};

use crate::prelude::*;

/// Where the value of a setting comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stored {
    /// 0 for the profile asked for, anything else for a more general one.
    pub location: u32,
    pub value: u32,
}

impl Stored {
    /// Set in the profile itself.
    pub fn is_own(self) -> bool {
        self.location == 0
    }
}

type Handle = *mut c_void;
type Status = i32;
type Plain = unsafe extern "C" fn() -> Status;
type CreateSession = unsafe extern "C" fn(*mut Handle) -> Status;
type SessionCall = unsafe extern "C" fn(Handle) -> Status;
type FindApplication = unsafe extern "C" fn(Handle, *const u16, *mut Handle, *mut u32) -> Status;
type GlobalProfile = unsafe extern "C" fn(Handle, *mut Handle) -> Status;
type GetSetting = unsafe extern "C" fn(Handle, Handle, u32, *mut u32) -> Status;
type SetSetting = unsafe extern "C" fn(Handle, Handle, *mut u32) -> Status;
type SettingCall = unsafe extern "C" fn(Handle, Handle, u32) -> Status;

/// The numbers `nvapi_QueryInterface` knows the functions by.
mod ids {
    pub const INITIALIZE: u32 = 0x0150e828;
    pub const CREATE_SESSION: u32 = 0x0694d52e;
    pub const LOAD_SETTINGS: u32 = 0x375dbd6b;
    pub const SAVE_SETTINGS: u32 = 0xfcbc7e14;
    pub const DESTROY_SESSION: u32 = 0xdad9cff8;
    pub const FIND_APPLICATION: u32 = 0xeee566b2;
    pub const GLOBAL_PROFILE: u32 = 0x617bff9f;
    pub const GET_SETTING: u32 = 0x73bf8338;
    pub const SET_SETTING: u32 = 0x577dd202;
    pub const DELETE_SETTING: u32 = 0xe4a26362;
    pub const RESTORE_SETTING: u32 = 0x53f0381e;
}

/// Bytes of `NVDRS_SETTING_V1`, and where its fields are.
const SETTING_BYTES: usize = 12320;
const SETTING_ID: usize = 4100;
const SETTING_LOCATION: usize = 4108;
const SETTING_VALUE: usize = 8220;
/// Bytes of `NVDRS_APPLICATION_V4`.
const APPLICATION_BYTES: usize = 20492;

/// A zeroed structure whose first field holds its size and version.
fn block(bytes: usize, version: u32) -> Vec<u32> {
    let mut block = vec![0; bytes / 4];
    block[0] = bytes as u32 | version << 16;
    block
}

struct Functions {
    create_session: CreateSession,
    load_settings: SessionCall,
    save_settings: SessionCall,
    destroy_session: SessionCall,
    find_application: FindApplication,
    global_profile: GlobalProfile,
    get_setting: GetSetting,
    set_setting: SetSetting,
    delete_setting: SettingCall,
    restore_setting: SettingCall,
}

fn check(status: Status, step: impl std::fmt::Display) -> Result<()> {
    ensure!(status == 0, "{step} {status}");
    Ok(())
}

impl Functions {
    fn load() -> Result<Self> {
        // SAFETY: the library is the driver's own from System32, and each number stands for a function
        // of the type it is given here.
        unsafe {
            let library = LoadLibraryExW(w!("nvapi64.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).context("nvapi64.dll")?;
            let query = GetProcAddress(library, s!("nvapi_QueryInterface")).context("nvapi_QueryInterface")?;
            let query: unsafe extern "C" fn(u32) -> *const c_void = std::mem::transmute(query);
            macro_rules! function {
                ($id:expr, $kind:ty) => {{
                    let address = query($id);
                    ensure!(!address.is_null(), "nvapi {:08x}", $id);
                    std::mem::transmute::<*const c_void, $kind>(address)
                }};
            }
            let initialize = function!(ids::INITIALIZE, Plain);
            check(initialize(), "nvapi")?;
            Ok(Self {
                create_session: function!(ids::CREATE_SESSION, CreateSession),
                load_settings: function!(ids::LOAD_SETTINGS, SessionCall),
                save_settings: function!(ids::SAVE_SETTINGS, SessionCall),
                destroy_session: function!(ids::DESTROY_SESSION, SessionCall),
                find_application: function!(ids::FIND_APPLICATION, FindApplication),
                global_profile: function!(ids::GLOBAL_PROFILE, GlobalProfile),
                get_setting: function!(ids::GET_SETTING, GetSetting),
                set_setting: function!(ids::SET_SETTING, SetSetting),
                delete_setting: function!(ids::DELETE_SETTING, SettingCall),
                restore_setting: function!(ids::RESTORE_SETTING, SettingCall),
            })
        }
    }

    /// Stays loaded once it worked. A driver installed meanwhile is found by the next call.
    fn get() -> Result<&'static Self> {
        static FUNCTIONS: OnceLock<Functions> = OnceLock::new();
        if let Some(functions) = FUNCTIONS.get() {
            return Ok(functions);
        }
        let functions = Self::load()?;
        Ok(FUNCTIONS.get_or_init(|| functions))
    }
}

/// The driver's settings as of when the session began.
pub struct Session {
    functions: &'static Functions,
    handle: Handle,
}

/// A profile of a session.
#[derive(Clone, Copy)]
pub struct Profile(Handle);

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the handle came from `create_session` and is not used after this.
        unsafe { (self.functions.destroy_session)(self.handle) };
    }
}

// SAFETY of the calls below: every handle belongs to this session, and every block has the size its
// first field states.
impl Session {
    /// Runs `work` in a session of its own. Sessions run one after another: saving stores all settings
    /// of a session, so one that overlapped with it would undo the other's change.
    pub fn with<R>(work: impl FnOnce(&Session) -> Result<R>) -> Result<R> {
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let functions = Functions::get()?;
        let mut handle = ptr::null_mut();
        check(unsafe { (functions.create_session)(&mut handle) }, "session")?;
        let session = Session { functions, handle };
        check(unsafe { (functions.load_settings)(session.handle) }, "load")?;
        work(&session)
    }

    /// The profile that names this executable.
    pub fn application(&self, executable: &str) -> Option<Profile> {
        let name: Vec<u16> = executable.encode_utf16().chain([0]).collect();
        let (mut profile, mut application) = (ptr::null_mut(), block(APPLICATION_BYTES, 4));
        let status = unsafe {
            (self.functions.find_application)(self.handle, name.as_ptr(), &mut profile, application.as_mut_ptr())
        };
        (status == 0).then_some(Profile(profile))
    }

    /// The profile games without a value of their own follow.
    pub fn global(&self) -> Option<Profile> {
        let mut profile = ptr::null_mut();
        let status = unsafe { (self.functions.global_profile)(self.handle, &mut profile) };
        (status == 0).then_some(Profile(profile))
    }

    /// Nothing when neither the profile nor a more general one has the setting.
    pub fn value(&self, profile: Profile, setting: u32) -> Option<Stored> {
        let mut found = block(SETTING_BYTES, 1);
        let status = unsafe { (self.functions.get_setting)(self.handle, profile.0, setting, found.as_mut_ptr()) };
        (status == 0).then(|| Stored { location: found[SETTING_LOCATION / 4], value: found[SETTING_VALUE / 4] })
    }

    pub fn set(&self, profile: Profile, setting: u32, value: u32) -> Result<()> {
        let mut block = block(SETTING_BYTES, 1);
        block[SETTING_ID / 4] = setting;
        block[SETTING_VALUE / 4] = value;
        let status = unsafe { (self.functions.set_setting)(self.handle, profile.0, block.as_mut_ptr()) };
        check(status, format_args!("write {setting:08x}"))
    }

    /// Takes the profile's own value away, which hands the setting back to the global profile.
    pub fn clear(&self, profile: Profile, setting: u32) -> Result<()> {
        if !self.value(profile, setting).is_some_and(Stored::is_own) {
            return Ok(());
        }
        // A setting NVIDIA predefines for the game cannot be deleted, only put back.
        if unsafe { (self.functions.delete_setting)(self.handle, profile.0, setting) } == 0 {
            return Ok(());
        }
        let restored = unsafe { (self.functions.restore_setting)(self.handle, profile.0, setting) };
        check(restored, format_args!("restore {setting:08x}"))
    }

    /// Stores all settings of the session.
    pub fn save(&self) -> Result<()> {
        check(unsafe { (self.functions.save_settings)(self.handle) }, "save")
    }
}
