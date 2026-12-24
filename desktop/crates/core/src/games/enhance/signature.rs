//! Who signed a file.

use std::ffi::c_void;

use windows::{
    Win32::{
        Foundation::{HANDLE, HWND},
        Security::{
            Cryptography::{CERT_NAME_ATTR_TYPE, CertGetNameStringW, szOID_ORGANIZATION_NAME},
            WinTrust::{
                WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
                WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
                WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData,
                WinVerifyTrust,
            },
        },
    },
    core::{HSTRING, PCWSTR},
};

use crate::prelude::*;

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
        unsafe { WinVerifyTrust(HWND::default(), &mut action, (data as *mut WINTRUST_DATA).cast::<c_void>()) }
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
        let kind = Some(szOID_ORGANIZATION_NAME.0.cast::<c_void>());
        let length = CertGetNameStringW(certificate, CERT_NAME_ATTR_TYPE, 0, kind, None);
        let mut name = vec![0; length as usize];
        CertGetNameStringW(certificate, CERT_NAME_ATTR_TYPE, 0, kind, Some(&mut name));
        name.pop();
        Some(String::from_utf16_lossy(&name)).filter(|name| !name.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_file_loses_its_signature() {
        // This one carries its signature itself; most of Windows is signed through catalogs.
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let signed = [r"WindowsPowerShell\v1.0\powershell.exe", "ntdll.dll", "kernel32.dll", "ntoskrnl.exe"]
            .map(|name| system.join(name))
            .into_iter()
            .find_map(|file| Some((trusted_organization(&file)?, file)));
        let (organization, file) = signed.expect("no embedded signature in System32");
        assert_eq!(organization, "Microsoft Corporation");
        let folder = tempfile::tempdir().unwrap();
        let copy = folder.path().join("copy.dll");
        let mut bytes = std::fs::read(file).unwrap();
        std::fs::write(&copy, &bytes).unwrap();
        assert_eq!(trusted_organization(&copy).as_deref(), Some("Microsoft Corporation"));
        let middle = bytes.len() / 2;
        bytes[middle] ^= 1;
        std::fs::write(&copy, &bytes).unwrap();
        assert_eq!(trusted_organization(&copy), None);
        assert_eq!(trusted_organization(&folder.path().join("missing.dll")), None);
    }
}
