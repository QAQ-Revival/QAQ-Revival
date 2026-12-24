//! Fetching one file into the download folder, with ranges and pauses.

use std::{
    fs::{self, OpenOptions},
    io::Write,
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use reqwest::{
    StatusCode,
    blocking::{Client, Response},
    header::{CONTENT_RANGE, CONTENT_TYPE, HeaderName},
};

use crate::{
    net::{self, Fetch, errors},
    prelude::*,
    support::{error, hash},
};

/// How often a transfer tells how far it is.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(350);
/// How long a server may stay silent.
const STALL: Duration = Duration::from_secs(60);

/// What to fetch.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DownloadSpec {
    pub url: String,
    /// Tells apart downloads of the same address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object_key: Option<String>,
    pub file_name: String,
    /// 0 when unknown.
    #[serde(deserialize_with = "crate::market::lenient::number")]
    pub file_size: u64,
    /// A web page in place of the file means that the server refused.
    pub reject_html: bool,
}

/// The name a download gets on the disk.
pub fn safe_file_name(name: &str) -> String {
    const FALLBACK: &str = "market-mod.7z";
    let name = name.trim();
    let mut length = 0;
    let safe: String = (if name.is_empty() { FALLBACK } else { name })
        .chars()
        .map(|letter| if letter < ' ' || r#"<>:"/\|?*"#.contains(letter) { '_' } else { letter })
        .take_while(|letter| {
            length += letter.len_utf16();
            length <= 180
        })
        .collect();
    if safe.is_empty() { FALLBACK.to_owned() } else { safe }
}

/// Where a download is kept. The same identity gets the same file, so that a later attempt goes on
/// where the last one stopped.
pub fn resume_path(folder: &Path, file_name: &str, identity: &str) -> PathBuf {
    folder.join(format!("{}-{file_name}", &hash::sha256(identity)[..16]))
}

impl DownloadSpec {
    pub fn path_in(&self, folder: &Path) -> PathBuf {
        let name = safe_file_name(&self.file_name);
        let identity = self.object_key.as_deref().filter(|key| !key.is_empty()).unwrap_or(&self.url);
        resume_path(folder, &name, identity)
    }
}

/// Pauses and stops a transfer from another thread.
#[derive(Clone, Default)]
pub struct Control(Arc<ControlState>);

#[derive(Default)]
struct ControlState {
    cancel: task::CancelToken,
    paused: Mutex<bool>,
    resumed: Condvar,
    keep_file: AtomicBool,
}

impl Control {
    fn set_paused(&self, paused: bool) {
        *self.0.paused.lock().unwrap_or_else(PoisonError::into_inner) = paused;
        self.0.resumed.notify_all();
    }
    pub fn pause(&self) {
        self.set_paused(true);
    }
    pub fn resume(&self) {
        self.set_paused(false);
    }
    /// Stops the transfer. What was fetched so far is deleted unless `keep_file` is set.
    pub fn cancel(&self, keep_file: bool) {
        self.0.keep_file.fetch_or(keep_file, Ordering::SeqCst);
        self.0.cancel.cancel();
        self.resume();
    }
    pub fn token(&self) -> &task::CancelToken {
        &self.0.cancel
    }
    pub fn is_canceled(&self) -> bool {
        self.0.cancel.is_canceled()
    }
    /// Waits as long as the user paused. True if there was a wait.
    pub fn wait_while_paused(&self) -> Result<bool> {
        let paused = self.0.paused.lock().unwrap_or_else(PoisonError::into_inner);
        let waited = *paused;
        let wait = self.0.resumed.wait_while(paused, |paused| *paused && !self.is_canceled());
        drop(wait.unwrap_or_else(PoisonError::into_inner));
        self.0.cancel.check()?;
        Ok(waited)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TransferProgress {
    pub downloaded: u64,
    /// 0 when unknown.
    pub total: u64,
    pub percent: f64,
    /// Bytes per second since this transfer began.
    pub speed: f64,
    /// What was there before.
    pub resumed_bytes: u64,
    pub path: PathBuf,
}

fn range_total(response: &Response) -> u64 {
    let value = response.headers().get(CONTENT_RANGE).and_then(|value| value.to_str().ok()).unwrap_or_default();
    value.rsplit_once('/').and_then(|(_, total)| total.trim().parse().ok()).unwrap_or(0)
}

struct Transfer<'a> {
    spec: &'a DownloadSpec,
    path: PathBuf,
    client: Option<&'a Client>,
    control: &'a Control,
}

impl Transfer<'_> {
    fn request(&self, from: u64) -> Result<Response> {
        let mut request: Fetch = net::get(&self.spec.url).timeout(STALL).cancel(self.control.token());
        if from > 0 {
            request = request.header("Range", format!("bytes={from}-"));
        }
        if let Some(client) = self.client {
            request = request.client(client);
        }
        request.send()
    }

    fn existing(&self) -> u64 {
        fs::metadata(&self.path).ok().filter(fs::Metadata::is_file).map_or(0, |info| info.len())
    }

    /// One connection. The outer error ends the download; `Ok(false)` asks for another attempt
    /// because the connection did not survive a pause.
    fn attempt(&self, progress: &mut dyn FnMut(TransferProgress)) -> Result<bool> {
        self.control.wait_while_paused()?;
        let expected = self.spec.file_size;
        let mut existing = self.existing();
        if expected > 0 && existing > expected {
            fs::remove_file(&self.path)?;
            existing = 0;
        }
        let mut response = self.request(existing)?;
        if existing > 0 && response.status() == StatusCode::RANGE_NOT_SATISFIABLE {
            let total = if expected > 0 { expected } else { range_total(&response) };
            if total > 0 && existing >= total {
                progress(TransferProgress {
                    downloaded: existing,
                    total,
                    percent: 100.,
                    speed: 0.,
                    resumed_bytes: existing,
                    path: self.path.clone(),
                });
                return Ok(true);
            }
        }
        if existing > 0 && response.status() != StatusCode::PARTIAL_CONTENT {
            // The server does not continue, or what is there is not a part of the file.
            fs::remove_file(&self.path)?;
            existing = 0;
            response = self.request(0)?;
        }
        ensure!(
            response.status().is_success(),
            t!("backend.market.downloads.downloadHttpError", status = response.status().as_u16())
        );
        let header = |name: HeaderName| response.headers().get(name).and_then(|value| value.to_str().ok());
        let content_type = header(CONTENT_TYPE).unwrap_or_default().to_ascii_lowercase();
        ensure!(
            !(self.spec.reject_html && (content_type.contains("text/html") || content_type.contains("application/xhtml"))),
            t!("backend.market.downloads.downloadReturnedPage")
        );
        let total = [expected, range_total(&response), existing + response.content_length().unwrap_or(0)]
            .into_iter()
            .find(|total| *total > 0)
            .unwrap_or(0);

        let mut file = OpenOptions::new().create(true).append(true).open(&self.path)?;
        let started = Instant::now();
        let (mut downloaded, mut reported, mut waited) = (existing, Instant::now(), false);
        let state = |downloaded: u64| TransferProgress {
            downloaded,
            total,
            percent: if total > 0 { (downloaded as f64 / total as f64 * 100.).round().min(100.) } else { 0. },
            speed: (downloaded - existing) as f64 / started.elapsed().as_secs_f64().max(1.),
            resumed_bytes: existing,
            path: self.path.clone(),
        };
        progress(state(downloaded));
        let copied = net::copy_body(response, STALL, self.control.token(), |chunk| {
            waited |= self.control.wait_while_paused()?;
            file.write_all(chunk)?;
            downloaded += chunk.len() as u64;
            if reported.elapsed() > PROGRESS_INTERVAL {
                reported = Instant::now();
                progress(state(downloaded));
            }
            Ok(())
        });
        drop(file);
        match copied {
            Err(error) if waited && downloaded > existing && errors::is_network_failure(&error) => return Ok(false),
            copied => copied?,
        };
        progress(TransferProgress {
            total: if total > 0 { total } else { downloaded },
            percent: 100.,
            ..state(downloaded)
        });
        Ok(true)
    }
}

/// Fetches the file and returns where it is. An unfinished file is kept after an error and
/// continued by the next call; it is deleted when the user canceled.
///
/// `client` is the session of a site, for files only that gets.
pub fn transfer(
    spec: &DownloadSpec,
    folder: &Path,
    client: Option<&Client>,
    control: &Control,
    progress: &mut dyn FnMut(TransferProgress),
) -> Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let transfer = Transfer { spec, path: spec.path_in(folder), client, control };
    let result = (|| {
        while !transfer.attempt(progress)? {}
        Ok(())
    })();
    match result {
        Ok(()) => Ok(transfer.path),
        Err(_) if control.is_canceled() => {
            if !control.0.keep_file.load(Ordering::SeqCst) {
                let _ = fs::remove_file(&transfer.path);
            }
            Err(error::canceled())
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };

    /// Answers each connection with `answer(path, range start, stream)`.
    pub fn serve(answer: impl Fn(&str, Option<u64>, &mut dyn Write) + Send + Sync + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let answer = Arc::new(answer);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let answer = answer.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let (mut path, mut range, mut line) = (String::new(), None, String::new());
                    while reader.read_line(&mut line).is_ok_and(|length| length > 2) {
                        if path.is_empty() {
                            path = line.split(' ').nth(1).unwrap_or_default().to_owned();
                        }
                        if let Some(start) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                            range = start.trim().trim_end_matches('-').parse().ok();
                        }
                        line.clear();
                    }
                    answer(&path, range, &mut &stream);
                    let _ = stream.shutdown(std::net::Shutdown::Write);
                });
            }
        });
        address
    }

    pub fn respond(stream: &mut dyn Write, status: &str, headers: &str, body: &[u8]) {
        let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n", body.len());
        let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body));
    }

    fn spec(url: String) -> DownloadSpec {
        DownloadSpec { url, file_name: "mod.zip".into(), reject_html: true, ..Default::default() }
    }

    const BODY: &[u8] = b"0123456789";

    fn ranged(_: &str, range: Option<u64>, stream: &mut dyn Write) {
        match range {
            Some(start) if start >= 10 => respond(stream, "416 Range Not Satisfiable", "Content-Range: bytes */10\r\n", b""),
            Some(start) => {
                let headers = format!("Content-Range: bytes {start}-9/10\r\n");
                respond(stream, "206 Partial Content", &headers, &BODY[start as usize..]);
            }
            None => respond(stream, "200 OK", "", BODY),
        }
    }

    #[test]
    fn an_unfinished_file_is_continued_and_a_finished_one_is_not_fetched_again() {
        let folder = tempfile::tempdir().unwrap();
        let spec = spec(serve(ranged));
        let path = spec.path_in(folder.path());
        fs::write(&path, &BODY[..4]).unwrap();
        for resumed in [4, 10] {
            let mut last = TransferProgress::default();
            let result = transfer(&spec, folder.path(), None, &Control::default(), &mut |progress| last = progress);
            assert_eq!(result.unwrap(), path);
            assert_eq!(fs::read(&path).unwrap(), BODY);
            assert_eq!((last.downloaded, last.total, last.percent, last.resumed_bytes), (10, 10, 100., resumed));
        }
    }

    #[test]
    fn a_server_without_ranges_starts_over_and_a_web_page_is_no_file() {
        let folder = tempfile::tempdir().unwrap();
        let whole = spec(serve(|path, _, stream| match path {
            "/page" => respond(stream, "200 OK", "Content-Type: text/html; charset=utf-8\r\n", b"<p>"),
            "/gone" => respond(stream, "404 Not Found", "", b""),
            _ => respond(stream, "200 OK", "", BODY),
        }));
        fs::write(whole.path_in(folder.path()), "xx").unwrap();
        let path = transfer(&whole, folder.path(), None, &Control::default(), &mut |_| {}).unwrap();
        assert_eq!(fs::read(path).unwrap(), BODY);
        for (page, message) in [("/page", "网页"), ("/gone", "404")] {
            let spec = spec(format!("{}{page}", whole.url));
            let error = transfer(&spec, folder.path(), None, &Control::default(), &mut |_| {}).unwrap_err();
            assert!(error.to_string().contains(message), "{error:#}");
        }
    }

    #[test]
    fn canceling_removes_the_part_unless_it_is_kept() {
        let folder = tempfile::tempdir().unwrap();
        let slow = spec(serve(|_, _, stream| {
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n01234");
            std::thread::sleep(Duration::from_secs(5));
        }));
        for keep in [true, false] {
            let control = Control::default();
            let result = transfer(&slow, folder.path(), None, &control, &mut |_| control.cancel(keep));
            assert!(is_canceled(&result.unwrap_err()));
            assert_eq!(slow.path_in(folder.path()).exists(), keep);
        }
    }

    #[test]
    fn a_connection_lost_during_a_pause_is_opened_again() {
        let folder = tempfile::tempdir().unwrap();
        let spec = spec(serve(|path, range, stream| match range {
            // Ends the connection in the middle of the first answer.
            None => {
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n01234");
            }
            Some(_) => ranged(path, range, stream),
        }));
        let control = Control::default();
        let mut calls = 0;
        let result = transfer(&spec, folder.path(), None, &control, &mut |_| {
            calls += 1;
            if calls == 1 {
                control.pause();
                let control = control.clone();
                task::detach("resume", move || {
                    std::thread::sleep(Duration::from_millis(150));
                    control.resume();
                });
            }
        });
        assert_eq!(fs::read(result.unwrap()).unwrap(), BODY);
    }

    #[test]
    fn file_names_are_made_safe() {
        assert_eq!(safe_file_name(" a<b>:\"c\"/\\|?*\u{1}.zip "), "a_b___c_______.zip");
        assert_eq!(safe_file_name("  "), "market-mod.7z");
        assert_eq!(safe_file_name(&"中".repeat(300)).chars().count(), 180);
    }
}
