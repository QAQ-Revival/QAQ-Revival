//! Bodies that are written as they arrive.

use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

use anyhow::Result;
use reqwest::blocking::Response;
use sha2::{Digest, Sha256};

use super::{Fetch, errors};
use crate::support::{
    error::Context,
    hash,
    task::CancelToken,
};

const CHUNK: usize = 1 << 18;

#[derive(Clone, Debug)]
pub struct DownloadOptions {
    headers: Vec<(String, String)>,
    sha256: Option<String>,
    size: Option<u64>,
    limit: Option<u64>,
    stall: Duration,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self { headers: Vec::new(), sha256: None, size: None, limit: None, stall: Duration::from_secs(45) }
    }
}

impl DownloadOptions {
    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_owned(), value.into()));
        self
    }
    /// The digest the file must have.
    pub fn sha256(mut self, digest: impl Into<String>) -> Self {
        self.sha256 = Some(digest.into());
        self
    }
    /// The exact size the file must have. More than that stops the transfer.
    pub fn size(mut self, bytes: u64) -> Self {
        self.size = Some(bytes);
        self
    }
    /// The transfer fails when it grows beyond this.
    pub fn limit(mut self, bytes: u64) -> Self {
        self.limit = Some(bytes);
        self
    }
    /// How long a transfer may stand still. However long it takes as a whole is fine.
    pub fn stall(mut self, time: Duration) -> Self {
        self.stall = time;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Downloaded {
    pub bytes: u64,
    pub sha256: String,
}

/// Passes a body on in pieces. `piece` may take its time, to write or because the user paused:
/// the transfer waits and only silence from the server counts as standing still.
pub fn copy_body(mut response: Response, stall: Duration, cancel: &CancelToken, mut piece: impl FnMut(&[u8]) -> Result<()>) -> Result<u64> {
    let (sender, receiver) = mpsc::sync_channel::<std::io::Result<Vec<u8>>>(4);
    std::thread::Builder::new().name("transfer".into()).spawn(move || {
        loop {
            let mut chunk = vec![0; CHUNK];
            let read = match response.read(&mut chunk) {
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                read => read,
            };
            let ended = !matches!(read, Ok(length) if length > 0);
            let message = read.map(|length| {
                chunk.truncate(length);
                chunk
            });
            if sender.send(message).is_err() || ended {
                break;
            }
        }
    })?;
    let mut received = 0;
    let mut heard = Instant::now();
    loop {
        cancel.check()?;
        match receiver.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(chunk)) if chunk.is_empty() => return Ok(received),
            Ok(Ok(chunk)) => {
                received += chunk.len() as u64;
                piece(&chunk)?;
                heard = Instant::now();
            }
            Ok(Err(error)) => return Err(errors::interrupted(error)),
            Err(mpsc::RecvTimeoutError::Timeout) if heard.elapsed() >= stall => return Err(errors::stalled()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(errors::stalled()),
        }
    }
}

/// Writes a body to `target` and checks it against the options. `progress` gets the bytes so
/// far and, when the server tells, how many there will be.
pub fn save_body(
    response: Response,
    target: &mut impl Write,
    options: &DownloadOptions,
    mut progress: impl FnMut(u64, Option<u64>),
    cancel: &CancelToken,
) -> Result<Downloaded> {
    let total = options.size.or(response.content_length()).filter(|total| *total > 0);
    let limit = options.size.into_iter().chain(options.limit).min();
    let mut digest = Sha256::new();
    let mut received = 0;
    copy_body(response, options.stall, cancel, |chunk| {
        received += chunk.len() as u64;
        if limit.is_some_and(|limit| received > limit) {
            return Err(errors::mismatch());
        }
        digest.update(chunk);
        target.write_all(chunk)?;
        progress(received, total);
        Ok(())
    })?;
    let sha256 = hash::hex(digest.finalize());
    if options.size.is_some_and(|size| size != received)
        || options.sha256.as_ref().is_some_and(|expected| !expected.eq_ignore_ascii_case(&sha256))
    {
        return Err(errors::mismatch());
    }
    Ok(Downloaded { bytes: received, sha256 })
}

/// Downloads to a temporary file beside `path` and moves it there once it is complete and
/// correct. Nothing is left behind otherwise.
pub fn download_to_file(
    url: &str,
    path: &Path,
    options: DownloadOptions,
    progress: impl FnMut(u64, Option<u64>),
    cancel: &CancelToken,
) -> Result<Downloaded> {
    let request: Fetch = super::get(url).headers(options.headers.clone()).timeout(options.stall).cancel(cancel);
    let response = request.send_ok()?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".{}.part", uuid::Uuid::new_v4().simple()));
    let temporary = std::path::PathBuf::from(temporary);
    let result = (|| {
        let mut file = fs::File::create(&temporary).with_context(|| temporary.display().to_string())?;
        let downloaded = save_body(response, &mut file, &options, progress, cancel)?;
        file.flush()?;
        drop(file);
        fs::rename(&temporary, path).with_context(|| path.display().to_string())?;
        Ok(downloaded)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}
