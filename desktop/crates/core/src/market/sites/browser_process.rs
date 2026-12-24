//! Runs the browser window as `--helper site-browser` and talks to it in lines of JSON.

use std::{
    collections::HashMap,
    env,
    io::{BufRead as _, BufReader, Write as _},
    os::windows::process::CommandExt as _,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
};

use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use super::browser::{
    BrowserDownload, BrowserDownloadState, DownloadReport, Event, HELPER, OpenRequest, Order, SiteBrowser, Visit, VisitEnd,
};
use crate::{helpers, prelude::*};

pub struct BrowserProcess;

impl SiteBrowser for BrowserProcess {
    fn open(&self, request: &OpenRequest, visit: Arc<dyn Visit>, cancel: &task::CancelToken) -> Result<VisitEnd> {
        cancel.check()?;
        let mut command = Command::new(env::current_exe()?);
        command.args([helpers::ARGUMENT, HELPER]);
        run(command, request, visit, cancel)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Orders for one browser program.
#[derive(Clone)]
struct Orders(Arc<Mutex<ChildStdin>>);

impl Orders {
    fn write(&self, message: &impl Serialize) {
        let written = serde_json::to_string(message)
            .map_err(Error::from)
            .and_then(|line| writeln!(lock(&self.0), "{line}").map_err(Error::from));
        if let Err(error) = written {
            // The program is ending; its end is noticed where it is listened to.
            log::debug!("site browser: {error}");
        }
    }
}

fn run(mut command: Command, request: &OpenRequest, visit: Arc<dyn Visit>, cancel: &task::CancelToken) -> Result<VisitEnd> {
    let mut child =
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn()?;
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else { bail!("no pipes") };
    let orders = Orders(Arc::new(Mutex::new(input)));
    orders.write(request);
    let child = Arc::new(Mutex::new(child));
    cancel.on_cancel({
        let child = child.clone();
        move || {
            let _ = lock(&child).kill();
        }
    });
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new().name(HELPER.into()).spawn(move || {
        let mut downloads = HashMap::new();
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            match serde_json::from_str(&line) {
                Ok(event) => handle(event, &*visit, &orders, &mut downloads, &sender),
                Err(error) => log::warn!("site browser: {error}"),
            }
        }
        for download in downloads.into_values() {
            download.report(DownloadReport { state: BrowserDownloadState::Interrupted, done: true, ..download.latest() });
        }
        reap(&child);
        // Dropping the sender tells whoever still waits that the window ended without a word.
    })?;
    receiver.recv().unwrap_or_else(|_| Ok(VisitEnd::default()))
}

fn reap(child: &Mutex<Child>) {
    if let Err(error) = lock(child).wait() {
        log::debug!("site browser: {error}");
    }
}

fn handle(
    event: Event,
    visit: &dyn Visit,
    orders: &Orders,
    downloads: &mut HashMap<u32, Arc<ProcessDownload>>,
    ended: &mpsc::Sender<Result<VisitEnd>>,
) {
    match event {
        Event::Page { page } => orders.write(&Order::Step { step: visit.page(&page) }),
        Event::Download { id, name, mime, page_url, report } => {
            let download = Arc::new(ProcessDownload { id, name, mime, orders: orders.clone(), state: Mutex::default() });
            lock(&download.state).report = report;
            if visit.download(&page_url, download.clone()) {
                downloads.insert(id, download);
            } else {
                orders.write(&Order::Refuse { id });
            }
        }
        Event::Progress { id, report } => {
            let Some(download) = downloads.get(&id).cloned() else { return };
            if report.done {
                downloads.remove(&id);
            }
            download.report(report);
        }
        Event::Closed { finished, session } => {
            let _ = ended.send(Ok(VisitEnd { finished, session: Some(session) }));
        }
        Event::Failed { message } => {
            let _ = ended.send(Err(anyhow::anyhow!(message)));
        }
    }
}

type Listener = Arc<dyn Fn(BrowserDownloadState) + Send + Sync>;

#[derive(Default)]
struct DownloadStatus {
    report: DownloadReport,
    update: Option<Listener>,
    done: Option<Listener>,
}

struct ProcessDownload {
    id: u32,
    name: String,
    mime: String,
    orders: Orders,
    state: Mutex<DownloadStatus>,
}

impl ProcessDownload {
    fn latest(&self) -> DownloadReport {
        lock(&self.state).report
    }

    fn report(&self, report: DownloadReport) {
        let listener = {
            let mut status = lock(&self.state);
            if status.report.done {
                return;
            }
            status.report = report;
            if report.done { status.done.clone() } else { status.update.clone() }
        };
        if let Some(listener) = listener {
            listener(report.state);
        }
    }
}

impl BrowserDownload for ProcessDownload {
    fn file_name(&self) -> String {
        self.name.clone()
    }
    fn mime_type(&self) -> String {
        self.mime.clone()
    }
    fn total_bytes(&self) -> u64 {
        self.latest().total
    }
    fn received_bytes(&self) -> u64 {
        self.latest().received
    }
    fn is_paused(&self) -> bool {
        self.latest().paused
    }
    fn can_resume(&self) -> bool {
        let report = self.latest();
        !report.done && report.can_resume
    }
    fn set_save_path(&self, path: &Path) {
        // The browser takes only backslashes.
        self.orders.write(&Order::Save { id: self.id, path: paths::resolve(path) });
    }
    fn pause(&self) {
        self.orders.write(&Order::Pause { id: self.id });
    }
    fn resume(&self) {
        self.orders.write(&Order::Resume { id: self.id });
    }
    fn cancel(&self) {
        self.orders.write(&Order::Cancel { id: self.id });
    }
    fn on_update(&self, listener: Box<dyn Fn(BrowserDownloadState) + Send + Sync>) {
        lock(&self.state).update = Some(listener.into());
    }
    fn on_done(&self, listener: Box<dyn Fn(BrowserDownloadState) + Send + Sync>) {
        lock(&self.state).done = Some(listener.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market::sites::browser::{PageState, Step};

    /// Takes one download and is content with the second page.
    struct Recorder {
        folder: PathBuf,
        told: mpsc::Sender<String>,
    }

    impl Visit for Recorder {
        fn page(&self, page: &PageState) -> Step {
            let _ = self.told.send(format!("page {}", page.status));
            if page.status == 200 { Step::Finish } else { Step::Continue }
        }

        fn download(&self, page_url: &str, download: Arc<dyn BrowserDownload>) -> bool {
            let _ = self.told.send(format!("{} from {page_url}", download.file_name()));
            if download.file_name() != "mod.zip" {
                return false;
            }
            download.set_save_path(&self.folder.join("mod.zip"));
            let (told, running) = (self.told.clone(), Arc::downgrade(&download));
            download.on_update(Box::new(move |state| {
                let received = running.upgrade().map_or(0, |download| download.received_bytes());
                let _ = told.send(format!("{state:?} {received}"));
            }));
            let told = self.told.clone();
            download.on_done(Box::new(move |state| drop(told.send(format!("{state:?}")))));
            true
        }
    }

    #[test]
    fn a_download_outlives_the_window_and_ends_with_the_program() {
        let folder = tempfile::tempdir().unwrap();
        // A batch file stands in for the browser. It keeps what it is told.
        let script = folder.path().join("browser.cmd");
        let lines = [
            "@echo off",
            "set /p request=",
            "echo {\"event\":\"page\",\"page\":{\"status\":403}}",
            "set /p first=",
            "echo {\"event\":\"download\",\"id\":1,\"name\":\"mod.zip\",\"mime\":\"\",\"pageUrl\":\"https://a.test/\",\"report\":{}}",
            "set /p save=",
            "echo {\"event\":\"download\",\"id\":2,\"name\":\"b.exe\",\"mime\":\"\",\"pageUrl\":\"\",\"report\":{}}",
            "set /p refuse=",
            "echo {\"event\":\"page\",\"page\":{\"status\":200}}",
            "set /p last=",
            "echo {\"event\":\"closed\",\"finished\":true,\"session\":{\"userAgent\":\"Browser/1\"}}",
            "echo {\"event\":\"progress\",\"id\":1,\"report\":{\"received\":5}}",
            "(set request & set save & set refuse & set last) > \"%~dp0told.txt\"",
        ];
        std::fs::write(&script, lines.join("\r\n")).unwrap();
        let request = OpenRequest {
            source: crate::market::sites::definitions::Source::Gamebanana,
            title: "Title".into(),
            url: "https://gamebanana.com/".into(),
            profile: folder.path().into(),
        };
        let (told, heard) = mpsc::channel();
        let visit = Arc::new(Recorder { folder: folder.path().into(), told });
        let mut command = Command::new("cmd.exe");
        command.args(["/d", "/c"]).arg(&script);
        let end = run(command, &request, visit, &task::CancelToken::new()).unwrap();
        assert!(end.finished);
        assert_eq!(end.session.unwrap().user_agent, "Browser/1");
        let heard: Vec<String> = heard.iter().take(7).collect();
        assert_eq!(heard, ["page 403", "mod.zip from https://a.test/", "b.exe from ", "page 200", "Progressing 5", "Interrupted"][..heard.len()]);
        let told = std::fs::read_to_string(folder.path().join("told.txt")).unwrap();
        assert!(told.contains("https://gamebanana.com/") && told.contains("mod.zip"));
        assert!(told.contains(r#"refuse={"order":"refuse","id":2}"#));
        assert!(told.contains(r#"{"order":"step","step":{"step":"finish"}}"#));
    }
}
