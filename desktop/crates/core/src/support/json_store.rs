//! JSON files that are replaced in one step, `core/json-store.cjs`.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

const NOT_SAME_DEVICE: i32 = 17;

#[derive(Serialize, Deserialize)]
struct Snapshot {
    previous: Option<String>,
}

fn beside(file: &Path, suffix: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn remove_if_present(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn previous_contents(file: &Path) -> Result<Option<String>> {
    let text = fs::read_to_string(beside(file, ".backup"))
        .with_context(|| crate::t!("backend.jsonStore.jSONRecoverySnapshotIsUnreadable"))?;
    let snapshot: Snapshot =
        serde_json::from_str(&text).with_context(|| crate::t!("backend.jsonStore.invalidJSONRecoverySnapshot"))?;
    Ok(snapshot.previous)
}

fn restore(file: &Path) -> Result<()> {
    let marker = beside(file, ".copying");
    if !marker.exists() {
        return Ok(());
    }
    match previous_contents(file)? {
        None => remove_if_present(file)?,
        Some(previous) => fs::write(file, previous)?,
    }
    // Until this marker is removed, readers use the snapshot, never a partial copy.
    fs::remove_file(marker)?;
    let _ = remove_if_present(&beside(file, ".backup"));
    Ok(())
}

/// The file's text, or what it held before a copy that was cut short.
pub fn read_text(file: &Path) -> Result<String> {
    if beside(file, ".copying").exists() {
        return match previous_contents(file)? {
            Some(previous) => Ok(previous),
            None => bail!(crate::t!("backend.jsonStore.jSONFileHasNotBeenSavedYet")),
        };
    }
    let text = fs::read_to_string(file).with_context(|| file.display().to_string())?;
    Ok(text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text))
}

pub fn read<T: DeserializeOwned>(file: &Path) -> Result<T> {
    serde_json::from_str(&read_text(file)?).with_context(|| file.display().to_string())
}

pub fn write(file: &Path, value: &impl Serialize) -> Result<()> {
    write_text(file, &serde_json::to_string(value)?)
}

/// Like [`write`], indented by two spaces for files people open.
pub fn write_pretty(file: &Path, value: &impl Serialize) -> Result<()> {
    write_text(file, &serde_json::to_string_pretty(value)?)
}

pub fn write_text(file: &Path, contents: &str) -> Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    restore(file)?;
    let temporary = beside(file, ".tmp");
    let result = replace(file, &temporary, contents);
    let _ = remove_if_present(&temporary);
    if !beside(file, ".copying").exists() {
        let _ = remove_if_present(&beside(file, ".backup"));
    }
    result.with_context(|| file.display().to_string())
}

fn replace(file: &Path, temporary: &Path, contents: &str) -> Result<()> {
    fs::write(temporary, contents)?;
    match fs::rename(temporary, file) {
        Ok(()) => return Ok(()),
        Err(error) if error.raw_os_error() != Some(NOT_SAME_DEVICE) => return Err(error.into()),
        Err(_) => {}
    }
    // Some Windows filesystems reject rename even within one directory. Copying is not atomic:
    // save a rollback snapshot before touching the destination.
    let previous = match fs::read_to_string(file) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    fs::write(beside(file, ".backup"), serde_json::to_string(&Snapshot { previous })?)?;
    let marker = beside(file, ".copying");
    fs::OpenOptions::new().write(true).create_new(true).open(&marker)?;
    let copied = fs::copy(temporary, file).and_then(|_| fs::remove_file(&marker));
    if let Err(error) = copied {
        // Keep the snapshot available to readers and the next save.
        let _ = restore(file);
        return Err(error.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn writes_replace_and_an_interrupted_copy_reads_the_old_text() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a/state.json");
        write(&file, &json!({ "a": 1 })).unwrap();
        write(&file, &json!({ "a": 2 })).unwrap();
        assert_eq!(read::<Value>(&file).unwrap(), json!({ "a": 2 }));
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);

        fs::write(beside(&file, ".backup"), r#"{"previous":"{\"a\":2}"}"#).unwrap();
        fs::write(beside(&file, ".copying"), "").unwrap();
        fs::write(&file, "{\"a\":").unwrap();
        assert_eq!(read::<Value>(&file).unwrap(), json!({ "a": 2 }));
        write(&file, &json!({ "a": 3 })).unwrap();
        assert_eq!(read::<Value>(&file).unwrap(), json!({ "a": 3 }));
    }
}
