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
    // A TLS read is often only 16 KiB. Reuse the full buffers without allocating and zeroing
    // 256 KiB for every record. The return path must never block on a canceled transfer.
    let (sender, receiver) = mpsc::sync_channel::<std::io::Result<(Vec<u8>, usize)>>(4);
    let (recycle, recycled) = mpsc::sync_channel::<Vec<u8>>(5);
    std::thread::Builder::new().name("transfer".into()).spawn(move || {
        loop {
            let mut chunk = recycled.try_recv().unwrap_or_else(|_| vec![0; CHUNK]);
            let read = match response.read(&mut chunk) {
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                read => read,
            };
            let ended = !matches!(read, Ok(length) if length > 0);
            let message = read.map(|length| (chunk, length));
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
            Ok(Ok((_, 0))) => return Ok(received),
            Ok(Ok((chunk, length))) => {
                received += length as u64;
                piece(&chunk[..length])?;
                let _ = recycle.try_send(chunk);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{error::{error_code, is_canceled}, net::{errors::is_network_failure, testing::TestServer}};

    fn answer(size: usize, body: &str) -> String {
        format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\n\r\n{body}")
    }

    #[test]
    fn a_download_appears_complete_and_correct_or_not_at_all() {
        let server = TestServer::start(|request| match request.split(' ').nth(1).unwrap() {
            "/good" => answer(5, "hello"),
            "/short" => answer(50, "hello"),
            "/large" => answer(8 * CHUNK + 3, &("A".repeat(8 * CHUNK) + "end")),
            "/moved" => "HTTP/1.1 302 Found\r\nLocation: /good\r\nContent-Length: 0\r\n\r\n".into(),
            _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".into(),
        });
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a/b.bin");
        let digest = hash::sha256("hello");
        let get = |path: &str, options: DownloadOptions| {
            let mut last = (0, None);
            let url = format!("{}{path}", server.address);
            let result = download_to_file(&url, &file, options, |done, total| last = (done, total), &CancelToken::new());
            (result, last)
        };
        let (result, last) = get("/moved", DownloadOptions::default().sha256(digest.to_uppercase()).size(5));
        assert_eq!(result.unwrap(), Downloaded { bytes: 5, sha256: digest.clone() });
        assert_eq!(last, (5, Some(5)));
        assert_eq!(fs::read_to_string(&file).unwrap(), "hello");
        let digest = hash::sha256("A".repeat(8 * CHUNK) + "end");
        let (download, _) = get("/large", DownloadOptions::default().sha256(digest));
        assert_eq!(download.unwrap().bytes, (8 * CHUNK + 3) as u64);
        fs::remove_file(&file).unwrap();

        for options in [DownloadOptions::default().sha256("00"), DownloadOptions::default().size(4), DownloadOptions::default().limit(4)] {
            assert_eq!(error_code(&get("/good", options).0.unwrap_err()), Some(errors::MISMATCH));
        }
        let cut = get("/short", DownloadOptions::default()).0.unwrap_err();
        assert!(is_network_failure(&cut), "{cut:#}");
        let missing = get("/missing", DownloadOptions::default()).0.unwrap_err();
        assert_eq!((errors::status_of(&missing), is_network_failure(&missing)), (Some(404), false));
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 0);
    }

    #[test]
    fn a_transfer_that_stands_still_ends_and_a_request_stops_at_once() {
        let server = TestServer::start(|request| {
            if request.starts_with("GET /silent") {
                std::thread::sleep(Duration::from_secs(20));
            }
            // More is promised than sent, and the connection stays open for a while.
            answer(10, "hello")
        });
        let started = Instant::now();
        let token = CancelToken::new();
        let stop = token.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            stop.cancel();
        });
        let stopped = crate::net::get(format!("{}/silent", server.address)).cancel(&token).send().unwrap_err();
        assert!(is_canceled(&stopped));
        let late = crate::net::get(format!("{}/silent", server.address)).timeout(Duration::from_millis(200)).send().unwrap_err();
        assert_eq!(error_code(&late), Some(errors::TIMED_OUT));
        assert!(is_network_failure(&late));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
