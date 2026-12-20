//! One shallow scan of the character roots already selected by QAQR.
//! No recursion and no per-entry metadata calls on Windows.
use std::ffi::OsString;
use std::fs;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::slice;
use std::thread;

fn list(paths: &[&[u16]], limit: usize) -> Option<Vec<u16>> {
    let mut out = Vec::with_capacity(paths.len() * 128);
    for path in paths {
        if let Ok(entries) = fs::read_dir(OsString::from_wide(path)) {
            for entry in entries {
                let entry = entry.ok()?;
                let kind = entry.file_type().ok()?;
                let tag = if kind.is_dir() {
                    b'D'
                } else if kind.is_file() {
                    b'F'
                } else {
                    b'X'
                };
                out.push(tag.into());
                out.extend(entry.file_name().encode_wide());
                out.push(0);
                if out.len() >= limit {
                    return None;
                }
            }
        }
        // An empty record ends each folder, including missing/empty roots.
        out.push(0);
    }
    Some(out)
}

/// # Safety
/// The caller owns both disjoint UTF-16 buffers until the call returns.
/// Lengths are code units. No partial results on overflow or worker failure.
#[no_mangle]
pub unsafe extern "C" fn qaqr_inventory(
    input: *const u16,
    length: u32,
    output: *mut u16,
    capacity: u32,
) -> i32 {
    if input.is_null() || output.is_null() || length == 0 || capacity > i32::MAX as u32 {
        return -1;
    }
    std::panic::catch_unwind(|| {
        let source = unsafe { slice::from_raw_parts(input, length as usize) };
        let paths: Vec<_> = source.split(|c| *c == 0).collect();
        if paths.iter().any(|p| p.is_empty()) {
            return -1;
        }
        let jobs = paths.len().div_ceil(128).min(4);
        thread::scope(|scope| {
            let results: Vec<_> = paths
                .chunks(paths.len().div_ceil(jobs))
                .map(|part| scope.spawn(move || list(part, capacity as usize)))
                .collect();
            let mut used = 0;
            for result in results {
                let Ok(Some(chunk)) = result.join() else {
                    return -1;
                };
                if chunk.len() > capacity as usize - used {
                    return -1;
                }
                unsafe {
                    std::ptr::copy_nonoverlapping(chunk.as_ptr(), output.add(used), chunk.len());
                }
                used += chunk.len();
            }
            used as i32
        })
    })
    .unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shallow_utf16_records_preserve_missing_folders_and_signal_overflow() {
        let root = std::env::temp_dir().join(format!("qaqr-characters-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let child = root.join("DISABLED_角色🌿");
        fs::create_dir(&child).unwrap();
        let file = child.join("info.json");
        fs::write(&file, "{}").unwrap();
        let missing = root.join("missing");
        let paths: Vec<u16> = [root.as_os_str(), missing.as_os_str(), child.as_os_str()]
            .iter()
            .map(|path| path.encode_wide().collect::<Vec<_>>())
            .collect::<Vec<_>>()
            .join(&0);
        let mut output = [0u16; 128];
        let scan = |buffer: &mut [u16]| unsafe {
            qaqr_inventory(
                paths.as_ptr(),
                paths.len() as u32,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
            )
        };
        let short = scan(&mut output[..2]);
        let n = scan(&mut output);
        fs::remove_file(file).unwrap();
        fs::remove_dir(child).unwrap();
        fs::remove_dir(root).unwrap();
        assert_eq!(short, -1);
        assert_eq!(
            String::from_utf16(&output[..n as usize]).unwrap(),
            "DDISABLED_角色🌿\0\0\0Finfo.json\0\0"
        );
    }
}
