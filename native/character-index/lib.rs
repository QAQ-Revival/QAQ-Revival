//! Listings of the character roots already selected by QAQR: one shallow scan of many
//! folders, or whole trees down to a given level. No per-entry metadata calls on Windows.
use std::ffi::OsString;
use std::fs;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::slice;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

fn tag(kind: fs::FileType) -> u16 {
    if kind.is_dir() {
        b'D'.into()
    } else if kind.is_file() {
        b'F'.into()
    } else {
        b'X'.into()
    }
}

/// One folder's entry: kind, level, name.
fn record(kind: fs::FileType, level: u16, name: &std::ffi::OsStr, out: &mut Vec<u16>) {
    out.push(tag(kind));
    out.push(u16::from(b'0') + level);
    out.extend(name.encode_wide());
    out.push(0);
}

/// Hidden folders are named but not entered.
fn entered(kind: fs::FileType, name: &std::ffi::OsStr) -> bool {
    kind.is_dir() && name.encode_wide().next() != Some(b'.'.into())
}

/// The entries below a folder, each folder's own right after it.
fn tree(path: &Path, level: u16, depth: u16, out: &mut Vec<u16>) {
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name();
        record(kind, level, &name, out);
        if level < depth && entered(kind, &name) {
            tree(&entry.path(), level + 1, depth, out);
        }
    }
}

/// Runs `work` for each number below `count` on a few threads, each taking the next one that is
/// left, and returns the results in order.
fn spread<T: Send>(count: usize, work: impl Fn(usize) -> T + Sync) -> Option<Vec<T>> {
    let next = AtomicUsize::new(0);
    let jobs = thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(12)
        .min(count);
    let mut found: Vec<Option<T>> = (0..count).map(|_| None).collect();
    thread::scope(|scope| {
        let workers: Vec<_> = (0..jobs)
            .map(|_| {
                scope.spawn(|| {
                    let mut own = Vec::new();
                    loop {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        if at >= count {
                            return own;
                        }
                        own.push((at, work(at)));
                    }
                })
            })
            .collect();
        for worker in workers {
            for (at, value) in worker.join().ok()? {
                found[at] = Some(value);
            }
        }
        Some(())
    })?;
    found.into_iter().collect()
}

/// Input: for each root its depth as a digit, then its path. Output: the records of each root in
/// the order given, each root ended by an empty record.
///
/// # Safety
/// As for `qaqr_inventory`.
#[no_mangle]
pub unsafe extern "C" fn qaqr_tree(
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
        let roots: Vec<_> = source.split(|c| *c == 0).collect();
        if roots
            .iter()
            .any(|r| r.len() < 2 || !(b'1'.into()..=b'9'.into()).contains(&r[0]))
        {
            return -1;
        }
        // The roots differ a lot in size: one holds a thousand folders, another two. So the
        // folders right below them are what the threads share out.
        let Some(tops) = spread(roots.len(), |at| {
            let path = OsString::from_wide(&roots[at][1..]);
            let mut own = Vec::new();
            for entry in fs::read_dir(&path).into_iter().flatten().flatten() {
                if let Ok(kind) = entry.file_type() {
                    own.push((kind, entry.file_name(), entry.path()));
                }
            }
            own
        }) else {
            return -1;
        };
        let folders: Vec<_> = tops
            .iter()
            .enumerate()
            .flat_map(|(at, own)| own.iter().map(move |entry| (at, entry)))
            .collect();
        let Some(below) = spread(folders.len(), |at| {
            let (root, (kind, name, path)) = folders[at];
            let depth = roots[root][0] - u16::from(b'0');
            let mut out = Vec::new();
            record(*kind, 1, name, &mut out);
            if depth > 1 && entered(*kind, name) {
                tree(path, 2, depth, &mut out);
            }
            out
        }) else {
            return -1;
        };
        let mut used = 0;
        let mut put = |part: &[u16]| {
            if part.len() > capacity as usize - used {
                return false;
            }
            unsafe { std::ptr::copy_nonoverlapping(part.as_ptr(), output.add(used), part.len()) };
            used += part.len();
            true
        };
        let mut below = below.iter();
        for own in &tops {
            if !below.by_ref().take(own.len()).all(|part| put(part)) || !put(&[0]) {
                return -1;
            }
        }
        used as i32
    })
    .unwrap_or(-1)
}

fn list(paths: &[&[u16]], limit: usize) -> Option<Vec<u16>> {
    let mut out = Vec::with_capacity(paths.len() * 128);
    for path in paths {
        if let Ok(entries) = fs::read_dir(OsString::from_wide(path)) {
            for entry in entries {
                let entry = entry.ok()?;
                let kind = entry.file_type().ok()?;
                out.push(tag(kind));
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
    fn a_tree_lists_each_folder_before_its_own_entries_and_stops_at_the_depth_asked_for() {
        let root = std::env::temp_dir().join(format!("qaqr-tree-{}", std::process::id()));
        let version = root.join("立绘").join("DISABLED_甲");
        fs::create_dir_all(version.join("resources")).unwrap();
        fs::create_dir_all(root.join(".hidden").join("inside")).unwrap();
        let missing = root.join("missing");
        let input: Vec<u16> = [&root, &missing]
            .iter()
            .map(|path| {
                let mut wide = vec![u16::from(b'2')];
                wide.extend(path.as_os_str().encode_wide());
                wide
            })
            .collect::<Vec<_>>()
            .join(&0);
        let mut output = [0u16; 128];
        let scan = |buffer: &mut [u16]| unsafe {
            qaqr_tree(
                input.as_ptr(),
                input.len() as u32,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
            )
        };
        let short = scan(&mut output[..2]);
        let n = scan(&mut output);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(short, -1);
        assert_eq!(
            String::from_utf16(&output[..n as usize]).unwrap(),
            "D1.hidden\0D1立绘\0D2DISABLED_甲\0\0\0"
        );
    }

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
