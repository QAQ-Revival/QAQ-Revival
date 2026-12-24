//! Windows Auto HDR of one game, in the graphics preferences of the user.

use std::sync::LazyLock;

use regex::Regex;
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR},
        System::Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

use crate::prelude::*;

const KEY: PCWSTR = w!(r"Software\Microsoft\DirectX\UserGpuPreferences");
/// The value a preference without the field gets, before its lowest bit is set.
const DEFAULT_FLAGS: u64 = 2096;

static FIELD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|;)\s*AutoHDREnable=([0-9]+)\s*(?:;|$)").unwrap());

/// The preferences of a game and those that hold for every program.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preferences {
    pub app: Option<String>,
    pub global: Option<String>,
}

impl Preferences {
    /// Whether Windows applies Auto HDR to the game.
    pub fn auto_hdr(&self) -> bool {
        auto_hdr(self.app.as_deref()).or_else(|| auto_hdr(self.global.as_deref())).unwrap_or_default()
    }
}

/// The lowest bit is the switch, the others are flags of Windows' own.
fn auto_hdr(preference: Option<&str>) -> Option<bool> {
    let digits = &FIELD.captures(preference?)?[1];
    digits.ends_with(['1', '3', '5', '7', '9']).into()
}

/// The preference with Auto HDR set, and everything else in it as it was.
pub fn with_auto_hdr(preference: Option<&str>, enabled: bool) -> String {
    let original = preference.unwrap_or_default();
    let flags = FIELD.captures(original).and_then(|found| found[1].parse::<u64>().ok()).unwrap_or(DEFAULT_FLAGS);
    let is_ours = |field: &str| field.trim_start().to_lowercase().starts_with("autohdrenable=");
    let mut text: String =
        original.split(';').filter(|field| !field.is_empty() && !is_ours(field)).flat_map(|field| [field, ";"]).collect();
    text += &format!("AutoHDREnable={};", flags - flags % 2 + u64::from(enabled));
    text
}

fn read_value(key: PCWSTR, name: &HSTRING) -> Result<Option<String>> {
    let mut bytes = 0;
    // SAFETY: `bytes` holds the size of the buffer given, or asks for it when there is none.
    let read = |buffer: Option<*mut std::ffi::c_void>, bytes: &mut u32| unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, None, buffer, Some(bytes))
    };
    match read(None, &mut bytes) {
        ERROR_FILE_NOT_FOUND => return Ok(None),
        status => status.ok()?,
    }
    let mut text = vec![0_u16; bytes as usize / 2 + 1];
    bytes = text.len() as u32 * 2;
    read(Some(text.as_mut_ptr().cast()), &mut bytes).ok()?;
    let length = text.iter().position(|unit| *unit == 0).unwrap_or(text.len());
    Ok(Some(String::from_utf16_lossy(&text[..length])))
}

pub fn read(game: &Path) -> Result<Preferences> {
    Ok(Preferences {
        app: read_value(KEY, &HSTRING::from(game))?,
        global: read_value(KEY, &HSTRING::from("DirectXUserGlobalSettings"))?,
    })
}

/// Writes the preference of a game, or removes it.
pub fn write(game: &Path, preference: Option<&str>) -> Result<()> {
    write_value(KEY, &HSTRING::from(game), preference)
}

fn write_value(key: PCWSTR, name: &HSTRING, preference: Option<&str>) -> Result<()> {
    // SAFETY: the text ends with a zero that its size counts.
    let status: WIN32_ERROR = unsafe {
        match preference {
            Some(text) => {
                let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
                RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ.0, Some(text.as_ptr().cast()), text.len() as u32 * 2)
            }
            None => match RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) {
                ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
                status => status,
            },
        }
    };
    Ok(status.ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_hdr_changes_its_own_bit_alone() {
        let allowed = |app: Option<&str>, global: Option<&str>| {
            Preferences { app: app.map(str::to_owned), global: global.map(str::to_owned) }.auto_hdr()
        };
        assert!(allowed(None, Some("AutoHDREnable=1;")));
        assert!(!allowed(Some("AutoHDREnable=2096;"), Some("AutoHDREnable=1;")));
        assert!(allowed(Some("GpuPreference=2;AutoHDREnable=2097;"), None));
        assert!(!allowed(Some("GpuPreference=2;"), None));
        assert_eq!(
            with_auto_hdr(Some("GpuPreference=2;AutoHDREnable=2097;SwapEffectUpgradeEnable=1;"), false),
            "GpuPreference=2;SwapEffectUpgradeEnable=1;AutoHDREnable=2096;"
        );
        assert_eq!(with_auto_hdr(None, true), "AutoHDREnable=2097;");
        assert_eq!(with_auto_hdr(Some("AutoHDREnable=2147483648;"), true), "AutoHDREnable=2147483649;");
    }

    #[test]
    fn a_preference_is_written_read_and_removed() {
        use windows::Win32::System::Registry::RegDeleteTreeW;
        let folder = format!(r"Software\QAQ-Revival tests {}", std::process::id());
        let key = HSTRING::from(&folder);
        let (key, name) = (PCWSTR(key.as_ptr()), HSTRING::from(r"D:\游戏\Endfield.exe"));
        assert_eq!(read_value(key, &name).unwrap(), None);
        write_value(key, &name, Some("GpuPreference=2;AutoHDREnable=2097;")).unwrap();
        let found = read_value(key, &name);
        write_value(key, &name, None).unwrap();
        let removed = read_value(key, &name);
        write_value(key, &name, None).unwrap();
        // SAFETY: the key is this test's own.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key) }.ok().unwrap();
        assert_eq!((found.unwrap().as_deref(), removed.unwrap()), (Some("GpuPreference=2;AutoHDREnable=2097;"), None));
    }
}
