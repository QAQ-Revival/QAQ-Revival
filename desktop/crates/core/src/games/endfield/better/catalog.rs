//! Better Endfield's overlay also writes runtime.ini. Keep its choices and unrelated sections.

use std::{collections::BTreeMap, fs, io::ErrorKind};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0},
        System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
    },
    core::w,
};

use super::bem::{self, Package};
use crate::{json_store, prelude::*};

const MAX_INI: usize = 1 << 20;

struct Guard(HANDLE);

impl Guard {
    fn take() -> Result<Self> {
        // SAFETY: the acquiring thread releases the mutex and closes its handle in Drop.
        unsafe {
            let handle = CreateMutexW(None, false, w!("Local\\BetterEndfieldNext.CustomModel.Settings"))?;
            if matches!(WaitForSingleObject(handle, 3000), WAIT_OBJECT_0 | WAIT_ABANDONED) {
                return Ok(Self(handle));
            }
            let _ = CloseHandle(handle);
        }
        bail!(t!("desktop.better.busy"))
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: the guard owns this handle.
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

pub(super) fn sync(file: &Path, library: &Path, packages: &[Package]) -> Result<()> {
    let _guard = Guard::take()?;
    let previous = match fs::symlink_metadata(file) {
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into()),
        Ok(info) => {
            ensure!(info.is_file() && info.len() <= MAX_INI as u64, t!("desktop.better.badCatalog"));
            fs::read_to_string(file)?
        }
    };
    let next = merge(&previous, file.parent().unwrap_or(file), library, packages)?;
    ensure!(next.len() <= MAX_INI, t!("desktop.better.badCatalog"));
    if next != previous {
        json_store::write_text(file, &next)?;
    }
    Ok(())
}

fn section(line: &str) -> Option<&str> {
    line.trim().strip_prefix('[')?.strip_suffix(']')
}

fn field(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once('=')?;
    Some((key.trim(), value.trim()))
}

fn merge(previous: &str, catalog: &Path, library: &Path, packages: &[Package]) -> Result<String> {
    let mut wanted: BTreeMap<_, _> = packages
        .iter()
        .map(|package| (package.id.as_str(), &package.path))
        .collect();
    let mut output = String::new();
    let mut lines = previous.trim_start_matches('\u{feff}').split_inclusive('\n').peekable();
    if previous.starts_with('\u{feff}') {
        output.push('\u{feff}');
    }
    while let Some(line) = lines.next() {
        output.push_str(line);
        let Some(id) = section(line).and_then(|name| name.strip_prefix("Mod.")) else {
            continue;
        };
        let mut body = Vec::new();
        while let Some(row) = lines.next_if(|row| section(row).is_none()) {
            body.push(row);
        }
        let get = |key| {
            body.iter()
                .filter_map(|row| field(row))
                .find(|(k, _)| *k == key)
                .map(|(_, value)| value)
        };
        let path = get("package")
            .filter(|value| !value.is_empty())
            .map(|value| catalog.join(value));
        let selected = wanted.remove(id);
        let enabled = matches!(get("enabled"), Some("true" | "1"));
        if !path.as_ref().is_some_and(|path| paths::is_inside(path, library)) {
            ensure!(selected.is_none(), t!("desktop.better.external", id = id));
            if enabled
                && !packages.is_empty()
                && let Some(path) = path
            {
                bem::check_external(&path, packages)?;
            }
            output.extend(body);
            continue;
        }
        // A missing or disabled package can return later with its saved outfit.
        if selected.is_none() && !enabled {
            output.extend(body);
            continue;
        }
        if !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str(if selected.is_some() {
            "enabled=true\n"
        } else {
            "enabled=false\n"
        });
        if let Some(package) = selected {
            output.push_str(&format!("package={}\n", package.display()));
        }
        for row in body {
            if !field(row).is_some_and(|(k, _)| k == "enabled" || (selected.is_some() && k == "package")) {
                output.push_str(row);
            }
        }
    }
    for (id, path) in wanted {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str(&format!("[Mod.{id}]\nenabled=true\npackage={}\n", path.display()));
    }
    Ok(output)
}
