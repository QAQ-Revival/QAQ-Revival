//! Which ReShade a `dxgi.dll` is.

use std::{ffi::c_void, fs};

use memchr::memmem;
use windows::{
    Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW},
    core::HSTRING,
};

use crate::{games::genshin::diagnostics::is_x64_program, prelude::*};

macro_rules! text {
    ($name:literal $(, $key:ident = $value:expr)*) => {
        t!(concat!("backend.wuwaDx12.", $name) $(, $key = $value)*)
    };
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reshade {
    /// New enough and with support for add-ons.
    pub ok: bool,
    pub version: Option<String>,
    pub message: String,
}

/// The product name and file version of a program.
struct VersionInfo {
    product: String,
    numbers: [u32; 3],
}

fn version_info(file: &Path) -> Option<VersionInfo> {
    let file = HSTRING::from(file);
    // SAFETY: the block is as long as Windows asked for, and what is found points into it.
    unsafe {
        let size = GetFileVersionInfoSizeW(&file, None);
        let mut block = vec![0_u8; size as usize];
        GetFileVersionInfoW(&file, None, size, block.as_mut_ptr().cast()).ok()?;
        let query = |path: &str| {
            let (mut found, mut length) = (std::ptr::null_mut::<c_void>(), 0);
            let known = VerQueryValueW(block.as_ptr().cast(), &HSTRING::from(path), &mut found, &mut length).as_bool();
            (known && !found.is_null() && length > 0).then_some((found, length as usize))
        };
        let (fixed, length) = query("\\")?;
        if length < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let fixed = fixed.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        let numbers = [fixed.dwFileVersionMS >> 16, fixed.dwFileVersionMS & 0xffff, fixed.dwFileVersionLS >> 16];
        // The language the program names, then the usual English ones.
        let named = query(r"\VarFileInfo\Translation").filter(|(_, length)| *length >= 4).map(|(found, _)| {
            let [language, page] = found.cast::<[u16; 2]>().read_unaligned();
            format!("{language:04X}{page:04X}")
        });
        let languages = named.into_iter().chain(["040904B0", "040904E4", "04090000"].map(str::to_owned));
        let product = languages.filter_map(|language| {
            let (found, length) = query(&format!(r"\StringFileInfo\{language}\ProductName"))?;
            let text = std::slice::from_raw_parts(found.cast::<u16>(), length);
            Some(String::from_utf16_lossy(text).trim_end_matches('\0').to_owned())
        });
        Some(VersionInfo { product: product.into_iter().find(|name| !name.is_empty()).unwrap_or_default(), numbers })
    }
}

pub fn inspect(file: &Path) -> Result<Reshade> {
    let refused = |message: String| Ok(Reshade { message, ..Default::default() });
    if !is_x64_program(file) {
        return refused(text!("reShadeX64Required"));
    }
    let info = version_info(file).filter(|info| info.product.to_lowercase().contains("reshade"));
    let Some(VersionInfo { numbers: [major, minor, build], .. }) = info else { return refused(text!("conflictingDxgiLibrary")) };
    let version = format!("{major}.{minor}.{build}");
    if (major, minor) < (6, 8) {
        return refused(text!("reShadeOutdated", version = version));
    }
    if fs::metadata(file)?.len() > 128 << 20 {
        return refused(text!("reShadeFileInvalid"));
    }
    let bytes = fs::read(file)?;
    let has = |text: &str| memmem::find(&bytes, text.as_bytes()).is_some();
    // Official standard builds contain this message and refuse add-ons of others.
    let ok = has("ReShadeRegisterAddon\0") && !has("only limited add-on functionality");
    let message = if ok { text!("reShadeFullSupport", version = version) } else { text!("reShadeFullSupportRequired") };
    Ok(Reshade { ok, version: Some(version), message })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_of_windows_is_not_reshade() {
        let system = Path::new(r"C:\Windows\System32\dxgi.dll");
        let info = version_info(system).unwrap();
        assert!(info.product.contains("Windows") && info.numbers[0] >= 6);
        assert_eq!(inspect(system).unwrap().message, text!("conflictingDxgiLibrary"));
        assert_eq!(inspect(Path::new("missing.dll")).unwrap().message, text!("reShadeX64Required"));
    }
}
