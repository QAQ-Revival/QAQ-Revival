//! Reading the registry, and the binary values games keep their settings in.

use std::path::PathBuf;

use anyhow::{Result, bail};
use windows::{
    Win32::{
        Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS},
        System::Registry::*,
    },
    core::{HSTRING, PWSTR},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hive {
    LocalMachine,
    CurrentUser,
}

impl Hive {
    fn handle(self) -> HKEY {
        match self {
            Self::LocalMachine => HKEY_LOCAL_MACHINE,
            Self::CurrentUser => HKEY_CURRENT_USER,
        }
    }
}

/// A key open for reading.
pub struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle is this key's own.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

fn open(parent: HKEY, path: &str) -> Option<Key> {
    let mut key = HKEY::default();
    // SAFETY: the path is a terminated string and `key` outlives the call.
    let code = unsafe { RegOpenKeyExW(parent, &HSTRING::from(path), None, KEY_READ, &mut key) };
    (code == ERROR_SUCCESS).then_some(Key(key))
}

fn text(bytes: &[u8]) -> String {
    let wide: Vec<u16> = bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
    let end = wide.iter().position(|unit| *unit == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

impl Key {
    /// Nothing when there is no such key or it may not be read.
    pub fn open(hive: Hive, path: &str) -> Option<Self> {
        open(hive.handle(), path)
    }

    pub fn child(&self, name: &str) -> Option<Self> {
        open(self.0, name)
    }

    fn value(&self, name: &str) -> Option<(REG_VALUE_TYPE, Vec<u8>)> {
        let name = HSTRING::from(name);
        let (mut kind, mut size) = (REG_VALUE_TYPE::default(), 0);
        // SAFETY: every pointer is to a local that outlives the call, and `size` is the length of `bytes`.
        let mut code = unsafe { RegQueryValueExW(self.0, &name, None, Some(&mut kind), None, Some(&mut size)) };
        // The value may grow between the two calls.
        while code == ERROR_SUCCESS || code == ERROR_MORE_DATA {
            let mut bytes = vec![0; size.max(1) as usize];
            size = bytes.len() as u32;
            code = unsafe {
                RegQueryValueExW(self.0, &name, None, Some(&mut kind), Some(bytes.as_mut_ptr()), Some(&mut size))
            };
            if code == ERROR_SUCCESS {
                bytes.truncate(size as usize);
                return Some((kind, bytes));
            }
        }
        None
    }

    /// A text value. One with variables is returned as it is written.
    pub fn string(&self, name: &str) -> Option<String> {
        let (kind, bytes) = self.value(name)?;
        (kind == REG_SZ || kind == REG_EXPAND_SZ).then(|| text(&bytes))
    }

    /// A text value that holds something, as a path.
    pub fn path(&self, name: &str) -> Option<PathBuf> {
        self.string(name).map(|text| text.trim().to_owned()).filter(|text| !text.is_empty()).map(PathBuf::from)
    }

    /// A whole number of 32 or 64 bits.
    pub fn number(&self, name: &str) -> Option<u64> {
        let (kind, bytes) = self.value(name)?;
        match kind {
            REG_DWORD => Some(u32::from_le_bytes(bytes.try_into().ok()?).into()),
            REG_QWORD => Some(u64::from_le_bytes(bytes.try_into().ok()?)),
            _ => None,
        }
    }

    pub fn binary(&self, name: &str) -> Option<Vec<u8>> {
        let (kind, bytes) = self.value(name)?;
        (kind == REG_BINARY).then_some(bytes)
    }

    /// The names of the keys below this one.
    pub fn children(&self) -> Vec<String> {
        let mut names = Vec::new();
        // A key's name has at most 255 characters.
        let mut buffer = [0_u16; 256];
        for index in 0.. {
            let mut length = buffer.len() as u32;
            // SAFETY: `length` is the size of `buffer`, both outlive the call.
            let code = unsafe {
                RegEnumKeyExW(self.0, index, Some(PWSTR(buffer.as_mut_ptr())), &mut length, None, None, None, None)
            };
            if code != ERROR_SUCCESS {
                break;
            }
            names.push(String::from_utf16_lossy(&buffer[..length as usize]));
        }
        names
    }
}

/// A text value of a key.
pub fn string(hive: Hive, path: &str, name: &str) -> Option<String> {
    Key::open(hive, path)?.string(name)
}

/// Replaces a binary value. The key has to exist.
pub fn write_binary(hive: Hive, path: &str, name: &str, bytes: &[u8]) -> Result<()> {
    let mut key = HKEY::default();
    // SAFETY: the strings are terminated and `key` outlives the call.
    let code = unsafe { RegOpenKeyExW(hive.handle(), &HSTRING::from(path), None, KEY_SET_VALUE, &mut key) };
    if code != ERROR_SUCCESS {
        bail!(std::io::Error::from_raw_os_error(code.0 as i32));
    }
    let key = Key(key);
    // SAFETY: `bytes` outlives the call.
    let code = unsafe { RegSetValueExW(key.0, &HSTRING::from(name), None, REG_BINARY, Some(bytes)) };
    if code != ERROR_SUCCESS {
        bail!(std::io::Error::from_raw_os_error(code.0 as i32));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_and_children_are_read() {
        let key = Key::open(Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").unwrap();
        assert!(key.string("ProductName").unwrap().starts_with("Windows"));
        assert_eq!(key.string("NoSuchValue"), None);
        assert!(key.binary("DigitalProductId").is_some_and(|bytes| bytes.len() > 100));
        assert!(key.children().iter().any(|name| name == "Winlogon"));
        assert!(Key::open(Hive::CurrentUser, r"SOFTWARE\QAQR\NoSuchKey").is_none());
    }
}
