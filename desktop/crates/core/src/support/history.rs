//! The manager's log files, `manager-<day>.log`, and the pages that show them.
//!
//! An entry is `[2026-01-31 08:00:00.000] [INFO] [area] title` with the time in UTC, followed by
//! the lines of its detail.

use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    time::Duration,
};

use anyhow::{Result, bail};
use chrono::{DateTime, Days, Local, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Area {
    Import,
    Mod,
    Settings,
    Game,
    #[default]
    System,
}

impl Area {
    pub const ALL: [Self; 5] = [Self::Import, Self::Mod, Self::Settings, Self::Game, Self::System];

    pub fn name(self) -> &'static str {
        match self {
            Self::Import => "import",
            Self::Mod => "mod",
            Self::Settings => "settings",
            Self::Game => "game",
            Self::System => "system",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Level {
    #[default]
    Info,
    Warn,
    Error,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LogFilter {
    pub area: Option<Area>,
    pub level: Option<Level>,
    pub query: String,
    pub offset: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    /// Milliseconds since 1970.
    pub time: i64,
    pub level: Level,
    pub area: Area,
    pub title: String,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogPage {
    /// At most a hundred entries, newest first.
    pub rows: Vec<LogEntry>,
    pub more: bool,
    /// How many days are kept; 0 keeps everything.
    pub days: u32,
}

/// The days a log may be kept for. 0 keeps everything.
pub const RETENTION_CHOICES: [u32; 4] = [0, 3, 7, 30];
const PAGE: usize = 100;

#[derive(Serialize, Deserialize)]
struct Preference {
    days: u32,
}

enum Message {
    Append(String),
    Prune,
    Flush(mpsc::Sender<()>),
}

pub struct History {
    files: Arc<Files>,
    writer: mpsc::Sender<Message>,
}

struct Files {
    directory: PathBuf,
    days: AtomicU32,
    /// Held while files are written or deleted.
    changes: Mutex<()>,
}

fn file_of(day: NaiveDate) -> String {
    format!("manager-{}.log", day.format("%Y-%m-%d"))
}

fn is_log(name: &str) -> bool {
    let Some(day) = name.strip_prefix("manager-").and_then(|name| name.strip_suffix(".log")) else { return false };
    day.len() == 10 && NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok()
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

impl Files {
    /// The names of the log files, newest first.
    fn names(&self) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_log(&name) && entry.file_type()?.is_file() {
                names.push(name);
            }
        }
        names.sort_by(|a, b| b.cmp(a));
        Ok(names)
    }

    fn changing(&self) -> std::sync::MutexGuard<'_, ()> {
        self.changes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn prune(&self, today: NaiveDate) -> io::Result<()> {
        let days = self.days.load(Ordering::Relaxed);
        if days == 0 {
            return Ok(());
        }
        let oldest = file_of(today - Days::new(u64::from(days) - 1));
        let _guard = self.changing();
        for name in self.names()?.into_iter().filter(|name| *name < oldest) {
            fs::remove_file(self.directory.join(name))?;
        }
        Ok(())
    }

    fn write(&self, day: NaiveDate, text: &str) -> io::Result<()> {
        let _guard = self.changing();
        let file = self.directory.join(file_of(day));
        let mut options = fs::OpenOptions::new();
        options.append(true).create(true);
        let mut output = match options.open(&file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::create_dir_all(&self.directory)?;
                options.open(&file)?
            }
            output => output?,
        };
        output.write_all(text.as_bytes())
    }

    /// Writes whatever has piled up in one go.
    fn work(&self, messages: &mpsc::Receiver<Message>) {
        let report = |result: io::Result<()>| {
            if let Err(error) = result {
                eprintln!("Manager log: {error}");
            }
        };
        let mut day = today();
        while let Ok(first) = messages.recv() {
            let mut text = String::new();
            let mut waiting = Vec::new();
            let mut prune = false;
            for message in std::iter::once(first).chain(std::iter::from_fn(|| messages.try_recv().ok())) {
                match message {
                    Message::Append(entry) => {
                        text.push_str(&entry);
                        text.push('\n');
                    }
                    Message::Prune => prune = true,
                    Message::Flush(done) => waiting.push(done),
                }
            }
            let now = today();
            if !text.is_empty() {
                report(self.write(now, &text));
            }
            if prune || now != day {
                day = now;
                report(self.prune(day));
            }
            for done in waiting {
                let _ = done.send(());
            }
        }
    }

    /// Passes the matching entries on, newest first, until `entry` returns false.
    fn matching(&self, filter: &LogFilter, mut entry: impl FnMut(LogEntry) -> Result<bool>) -> Result<()> {
        let needle = filter.query.trim().to_lowercase();
        let names = match self.names() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            names => names?,
        };
        for name in names {
            let mut detail = Vec::new();
            for line in ReverseLines::open(&self.directory.join(name))? {
                let line = line?;
                let Some(mut found) = parse_header(&line) else {
                    detail.push(line);
                    continue;
                };
                detail.reverse();
                found.detail = std::mem::take(&mut detail).join("\n");
                if filter.area.is_some_and(|area| area != found.area) || filter.level.is_some_and(|level| level != found.level) {
                    continue;
                }
                let holds = |text: &str| text.to_lowercase().contains(&needle);
                if !needle.is_empty() && !holds(&found.title) && !holds(&found.detail) && !holds(found.area.name()) {
                    continue;
                }
                if !entry(found)? {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

/// `[time] [LEVEL] [area] title`. Entries without an area belong to the system.
fn parse_header(line: &str) -> Option<LogEntry> {
    let (time, rest) = line.strip_prefix('[')?.split_once("] [")?;
    let (level, text) = rest.split_once("] ")?;
    let level = [Level::Info, Level::Warn, Level::Error].into_iter().find(|known| known.name() == level)?;
    let time = NaiveDateTime::parse_from_str(time, "%Y-%m-%d %H:%M:%S%.f").ok()?.and_utc().timestamp_millis();
    let area = |area: &Area| text.strip_prefix('[')?.strip_prefix(area.name())?.strip_prefix("] ").map(|title| (*area, title));
    let (area, title) = Area::ALL.iter().find_map(area).unwrap_or((Area::System, text));
    Some(LogEntry { time, level, area, title: title.to_owned(), detail: String::new() })
}

/// The lines of a file from its end, without the empty ones.
struct ReverseLines {
    file: fs::File,
    /// Where `buffer` begins in the file.
    start: u64,
    buffer: Vec<u8>,
}

impl ReverseLines {
    fn open(path: &Path) -> io::Result<Self> {
        let file = fs::File::open(path)?;
        let start = file.metadata()?.len();
        Ok(Self { file, start, buffer: Vec::new() })
    }

    fn line(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes.strip_suffix(b"\r").unwrap_or(bytes)).into_owned()
    }

    fn extend(&mut self) -> io::Result<()> {
        // Long lines need ever larger steps, or joining the parts would cost more than reading.
        let size = self.start.min((self.buffer.len() as u64).max(1 << 16));
        self.start -= size;
        let mut part = vec![0; size as usize];
        self.file.seek(SeekFrom::Start(self.start))?;
        self.file.read_exact(&mut part)?;
        part.append(&mut self.buffer);
        self.buffer = part;
        Ok(())
    }
}

impl Iterator for ReverseLines {
    type Item = io::Result<String>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(end) = memchr::memrchr(b'\n', &self.buffer) {
                let line = self.buffer.split_off(end + 1);
                self.buffer.pop();
                if !line.is_empty() {
                    return Some(Ok(Self::line(&line)));
                }
            } else if self.start == 0 {
                let line = std::mem::take(&mut self.buffer);
                return (!line.is_empty()).then(|| Ok(Self::line(&line)));
            } else if let Err(error) = self.extend() {
                (self.start, self.buffer) = (0, Vec::new());
                return Some(Err(error));
            }
        }
    }
}

impl History {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        let files = Arc::new(Files { directory: directory.into(), days: AtomicU32::new(7), changes: Mutex::new(()) });
        let (writer, messages) = mpsc::channel();
        let worker = files.clone();
        if let Err(error) = std::thread::Builder::new().name(WRITER.into()).spawn(move || worker.work(&messages)) {
            eprintln!("Manager log: {error}");
        }
        Self { files, writer }
    }

    pub fn directory(&self) -> &Path {
        &self.files.directory
    }

    /// Reads how long to keep logs and drops older files.
    pub fn initialize(&self) -> Result<()> {
        fs::create_dir_all(self.directory())?;
        let days = match fs::read_to_string(self.preference()) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Some(7),
            // What cannot be read must not make files disappear.
            Err(_) => Some(0),
            Ok(text) => match serde_json::from_str::<Preference>(&text) {
                Ok(saved) => RETENTION_CHOICES.contains(&saved.days).then_some(saved.days),
                Err(_) => Some(0),
            },
        };
        if let Some(days) = days {
            self.files.days.store(days, Ordering::Relaxed);
        }
        let _ = self.writer.send(Message::Prune);
        Ok(())
    }

    fn preference(&self) -> PathBuf {
        self.directory().join("retention.json")
    }

    /// Adds one entry. Writing happens on a thread of its own.
    pub fn append(&self, entry: String) {
        let _ = self.writer.send(Message::Append(entry));
    }

    /// Waits until everything appended so far is on disk.
    pub fn flush(&self) {
        // The writer itself gets here when it fails.
        if std::thread::current().name() == Some(WRITER) {
            return;
        }
        let (done, written) = mpsc::channel();
        if self.writer.send(Message::Flush(done)).is_ok() {
            let _ = written.recv_timeout(Duration::from_secs(5));
        }
    }

    pub fn list(&self, filter: &LogFilter) -> Result<LogPage> {
        self.flush();
        let mut page = LogPage { days: self.files.days.load(Ordering::Relaxed), ..LogPage::default() };
        let mut skipped = 0;
        self.files.matching(filter, |entry| {
            if skipped < filter.offset {
                skipped += 1;
                return Ok(true);
            }
            page.more = page.rows.len() >= PAGE;
            if !page.more {
                page.rows.push(entry);
            }
            Ok(!page.more)
        })?;
        Ok(page)
    }

    pub fn set_retention(&self, days: u32) -> Result<u32> {
        if !RETENTION_CHOICES.contains(&days) {
            bail!("Invalid log retention");
        }
        self.flush();
        fs::create_dir_all(self.directory())?;
        fs::write(self.preference(), serde_json::to_string(&Preference { days })?)?;
        self.files.days.store(days, Ordering::Relaxed);
        self.files.prune(today())?;
        Ok(days)
    }

    pub fn clear(&self) -> Result<()> {
        self.flush();
        let _guard = self.files.changing();
        for name in self.files.names()? {
            fs::remove_file(self.directory().join(name))?;
        }
        Ok(())
    }

    /// Writes every matching entry to a text file and returns how many there were.
    pub fn export(&self, filter: &LogFilter, destination: &Path) -> Result<usize> {
        let folder = super::paths::resolve(destination).parent().map(Path::to_path_buf).unwrap_or_default();
        if super::paths::same(folder, self.directory()) {
            bail!(crate::t!("desktop.logs.outsideLogFolder"));
        }
        self.flush();
        let mut output = io::BufWriter::new(fs::File::create(destination)?);
        output.write_all("\u{feff}".as_bytes())?;
        let mut count = 0;
        self.files.matching(filter, |entry| {
            let time = DateTime::from_timestamp_millis(entry.time).unwrap_or_default().format("%Y-%m-%dT%H:%M:%S%.3fZ");
            writeln!(output, "{time} [{}] [{}] {}\n{}\n", entry.level.name(), entry.area.name(), entry.title, entry.detail)?;
            count += 1;
            Ok(true)
        })?;
        output.flush()?;
        Ok(count)
    }
}

const WRITER: &str = "manager-log";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_keep_their_lines_and_export_covers_more_than_one_page() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("logs");
        let log = History::new(&folder);
        log.initialize().unwrap();
        log.set_retention(0).unwrap();
        let old = folder.join("manager-2026-01-01.log");
        fs::write(&old, "[2026-01-01 01:02:03] [INFO] legacy\n").unwrap();
        fs::write(folder.join("other.log"), "keep").unwrap();
        for index in 0..120 {
            log.append(format!("[2026-04-08 01:00:01.100] [INFO] [import] Mod {index}\n目录/海沫/skinpack.ab"));
        }
        let long = "路径".repeat(22000);
        log.append(format!("[2026-04-08 01:00:01.101] [ERROR] [mod] Error\n{long}\r\n\nend"));
        let page = log.list(&LogFilter::default()).unwrap();
        assert_eq!((page.rows.len(), page.more, page.days), (100, true, 0));
        assert_eq!(page.rows[0].detail, format!("{long}\nend"));
        assert_eq!((page.rows[0].area, page.rows[0].level, page.rows[0].time), (Area::Mod, Level::Error, 1775610001101));
        assert_eq!(page.rows[1].title, "Mod 119");

        let filter = LogFilter { query: "海沫".into(), area: Some(Area::Import), ..Default::default() };
        assert_eq!(log.list(&LogFilter { offset: 100, ..filter.clone() }).unwrap().rows.len(), 20);
        assert!(log.export(&filter, &folder.join("report.txt")).is_err());
        let report = root.path().join("report.txt");
        assert_eq!(log.export(&filter, &report).unwrap(), 120);
        let text = fs::read_to_string(report).unwrap();
        assert!(text.starts_with("\u{feff}2026-04-08T01:00:01.100Z [INFO] [import] Mod 119\n目录/海沫/skinpack.ab\n\n"));

        let second = History::new(&folder);
        second.initialize().unwrap();
        assert_eq!(second.list(&LogFilter { query: "LEGACY".into(), ..Default::default() }).unwrap().rows.len(), 1);
        second.set_retention(3).unwrap();
        assert!(!old.exists());
        second.clear().unwrap();
        assert!(second.list(&LogFilter::default()).unwrap().rows.is_empty());
        assert_eq!(fs::read_to_string(folder.join("other.log")).unwrap(), "keep");
    }
}
