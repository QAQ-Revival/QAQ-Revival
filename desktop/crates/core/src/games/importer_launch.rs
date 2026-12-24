//! 3DMigoto importers the manager runs itself: `EFMRLoader.exe` starts the game and loads the `d3d11.dll` of the
//! importer's folder into it.
//!
//! The folder is the importer's root: `d3d11.dll`, `d3dx.ini` and `Core/` from the packages, next to the user's Mods,
//! `d3dx_user.ini` and the bridges in `qaqm/`. Only files of the packages are written. `d3dx.ini` comes from the
//! package once; from then on it is the user's, and a launch changes nothing in it but the name of the game's program.
//!
//! [`ImporterFolder`] puts together a folder whose files all ship with the manager. The importers with official
//! releases of their own are in `importers`.

use std::{
    fs,
    sync::LazyLock,
    thread,
    time::{Duration, Instant},
};

use regex::Regex;

use crate::{
    install::{
        component_packages::{Component, component_package},
        mi_forks::{self, Bundle, Replacement},
    },
    json_store,
    prelude::*,
    support::task::Solo,
    system,
};

pub const RUNTIME: &str = "d3d11.dll";
pub const CONFIG: &str = "d3dx.ini";
pub const LOADER: &str = "EFMRLoader.exe";
const STATUS: &str = "loader-status.json";
const ELEVATION_REQUIRED: i64 = 740;
const ALREADY_EXISTS: i64 = 183;

/// The lines of a file with their ends. A file ends lines as it likes.
fn lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let end = rest.iter().position(|byte| matches!(byte, b'\r' | b'\n')).map_or(rest.len(), |at| {
            if rest[at..].starts_with(b"\r\n") { at + 2 } else { at + 1 }
        });
        let (line, after) = rest.split_at(end);
        rest = after;
        Some(line)
    })
}

/// The line without its end, and the end.
fn split_end(line: &[u8]) -> (&[u8], &[u8]) {
    let length = line.iter().rposition(|byte| !matches!(byte, b'\r' | b'\n')).map_or(0, |at| at + 1);
    line.split_at(length)
}

fn trim(text: &[u8]) -> &[u8] {
    text.trim_ascii()
}

/// The name of the section a line opens.
fn section_of(line: &[u8]) -> Option<&[u8]> {
    let line = split_end(line).0;
    let line = line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(line);
    let line = trim(line).strip_prefix(b"[")?;
    let end = line.iter().position(|byte| *byte == b']')?;
    let rest = trim(&line[end + 1..]);
    (rest.is_empty() || rest.starts_with(b";") || rest.starts_with(b"#")).then(|| trim(&line[..end]))
}

/// Sets one value in an ini file as 3DMigoto finds it: in the first section of that name, on the first line with that
/// key. Everything else, line ends, comments and the encoding included, stays as it is.
pub fn set_ini_value(text: &[u8], section: &str, key: &str, value: &str) -> Vec<u8> {
    let newline: &[u8] = match lines(text).map(|line| split_end(line).1).find(|end| !end.is_empty()) {
        Some(end) => end,
        None => b"\r\n",
    };
    let added = [key.as_bytes(), b" = ", value.as_bytes(), newline].concat();
    let ended = |line: &[u8]| if split_end(line).1.is_empty() { [line, newline].concat() } else { line.to_vec() };
    let mut output: Vec<Vec<u8>> = lines(text).map(<[u8]>::to_vec).collect();
    let is_ours = |line: &Vec<u8>| section_of(line).is_some_and(|name| name.eq_ignore_ascii_case(section.as_bytes()));
    let Some(start) = output.iter().position(is_ours) else {
        if let Some(last) = output.last_mut() {
            *last = ended(last);
        }
        output.push([b"[", section.as_bytes(), b"]", newline].concat());
        output.push(added);
        return output.concat();
    };
    for line in output[start + 1..].iter_mut().take_while(|line| section_of(line).is_none()) {
        let (own, end) = split_end(line);
        let Some(equals) = own.iter().position(|byte| *byte == b'=') else { continue };
        if !trim(&own[..equals]).eq_ignore_ascii_case(key.as_bytes()) {
            continue;
        }
        let spaces = own[equals + 1..].iter().take_while(|byte| matches!(byte, b' ' | b'\t')).count();
        let (head, current) = own.split_at(equals + 1 + spaces);
        if !trim(current).eq_ignore_ascii_case(value.as_bytes()) {
            *line = [head, value.as_bytes(), end].concat();
        }
        return output.concat();
    }
    output[start] = ended(&output[start]);
    output.insert(start + 1, added);
    output.concat()
}

/// Section, key and value.
pub type IniValue = (&'static str, &'static str, String);

pub fn set_ini_values<'a>(text: Vec<u8>, values: impl IntoIterator<Item = &'a IniValue>) -> Vec<u8> {
    values.into_iter().fold(text, |text, (section, key, value)| set_ini_value(&text, section, key, value))
}

/// The version a Core's script states: `global $version = 0.50` is 0.5.0, in every importer.
pub fn core_version(script: &Path) -> Option<String> {
    static VERSION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?m)^global\s+\$(?:\w+_)?version\s*=\s*(\d+)\.(\d)(\d*)").expect("a valid expression")
    });
    let text = String::from_utf8_lossy(&fs::read(script).ok()?).into_owned();
    let found = VERSION.captures(&text)?;
    let last = if found[3].is_empty() { "0" } else { &found[3] };
    Some(format!("{}.{}.{last}", &found[1], &found[2]))
}

/// A part of an importer on disk. `build` names the package it came from and is missing for other files.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentVersion {
    pub version: Option<String>,
    pub build: Option<String>,
}

/// Another way for the loader to bring the game up than creating its process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartWay {
    /// Through the shell.
    Shell,
    /// The user starts it.
    Manual,
}

/// What `EFMRLoader.exe` starts and loads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartRequest {
    /// The importer's folder.
    pub root: PathBuf,
    pub program: PathBuf,
    pub args: Vec<String>,
    /// The launcher program a game insists on as its parent.
    pub parent: Option<PathBuf>,
    /// The program that gets the runtime when the one started only opens it.
    pub process: Option<String>,
    /// Bring the runtime in with 3DMigoto's own hook.
    pub hook: bool,
    pub start: Option<StartWay>,
    /// Another working folder.
    pub folder: Option<PathBuf>,
    /// DLLs of other tools to load before the runtime.
    pub earlier: Vec<PathBuf>,
    /// DLLs of other tools to load after the runtime.
    pub libraries: Vec<PathBuf>,
}

/// How a start went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Launched {
    pub pid: Option<u32>,
    /// The error of a library that did not load.
    pub skipped: Option<i64>,
    /// The loader waits for the user to start the game.
    pub waiting: bool,
}

/// What the loader writes beside the runtime.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct LoaderStatus {
    request: String,
    state: String,
    pid: u32,
    error: i64,
}

/// Starts games through `EFMRLoader.exe`.
pub struct Loader {
    /// Where the program lies; it runs from its package.
    pub program: Box<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    /// Starts it in a folder, with administrator rights.
    pub start: Box<dyn Fn(&Path, &Path, &[String]) -> Result<()> + Send + Sync>,
    pub timeout: Duration,
    pub interval: Duration,
}

impl Loader {
    pub fn new(timeout: Duration) -> Self {
        Self {
            program: Box::new(|| component_package(Component::Efmr).active().ok()?.files.get(LOADER).cloned()),
            start: Box::new(|program, folder, args| system::launch::start_elevated(program, folder, args)),
            timeout,
            interval: Duration::from_millis(100),
        }
    }

    /// `texts` is the group of translations with `packageMissing`, `gameRequired`, `loaderFailed`, `loaderElevation`
    /// and `loaderBusy`.
    pub fn launch(&self, texts: &str, request: &StartRequest) -> Result<Launched> {
        let failure = |key: &str| Error::msg(t!(format!("{texts}.{key}")));
        let failed = |code: &str| Error::msg(t!(format!("{texts}.loaderFailed"), code = code));
        ensure!(request.program.is_file(), failure("gameRequired"));
        let loader = (self.program)().ok_or_else(|| failure("packageMissing"))?;
        let status = request.root.join(STATUS);
        let _ = fs::remove_file(&status);
        let id = uuid::Uuid::new_v4().to_string();
        (self.start)(&loader, &request.root, &arguments(request, &id)).map_err(|error| failed(&format!("{error:#}")))?;
        let started = Instant::now();
        while started.elapsed() < self.timeout {
            // Nothing while it is not written yet, or caught in the middle of being written.
            let state = json_store::read::<LoaderStatus>(&status).ok().filter(|state| state.request == id);
            match state {
                Some(state) if state.state == "waiting" => return Ok(Launched { waiting: true, ..Default::default() }),
                Some(state) if state.state == "loaded" => {
                    let skipped = Some(state.error).filter(|error| *error != 0);
                    return Ok(Launched { pid: Some(state.pid), skipped, waiting: false });
                }
                Some(state) if state.state == "error" => {
                    return Err(match state.error {
                        ELEVATION_REQUIRED => failure("loaderElevation"),
                        ALREADY_EXISTS if request.hook => failure("loaderBusy"),
                        code => failed(&code.to_string()),
                    });
                }
                _ => thread::sleep(self.interval),
            }
        }
        Err(failed("timeout"))
    }
}

fn arguments(request: &StartRequest, id: &str) -> Vec<String> {
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let mut args = vec!["--game".into(), text(&request.program), "--dll".into(), text(&request.root.join(RUNTIME))];
    args.extend(["--request".into(), id.into()]);
    let mut option = |name: &str, value: Option<String>| {
        args.extend(value.into_iter().flat_map(|value| [name.to_owned(), value]));
    };
    option("--launch", request.parent.as_deref().map(text));
    option("--process", request.process.clone());
    option("--method", request.hook.then(|| "hook".into()));
    option("--start", request.start.map(|way| if way == StartWay::Shell { "shell" } else { "manual" }.into()));
    option("--folder", request.folder.as_deref().map(text));
    for (name, files) in [("--before", &request.earlier), ("--with", &request.libraries)] {
        for file in files {
            option(name, Some(text(file)));
        }
    }
    for word in &request.args {
        option("--arg", Some(word.clone()));
    }
    args
}

type Package = Box<dyn Fn() -> Result<Bundle> + Send + Sync>;

/// The folder of an importer whose files all ship with the manager.
pub struct ImporterFolder {
    pub root: PathBuf,
    /// The package with `d3d11.dll`.
    pub runtime: Package,
    /// The package with `Core/` and the first `d3dx.ini`.
    pub core: Package,
    /// The Core script that states its version, relative to the root.
    pub core_script: &'static str,
    /// Set in the package's `d3dx.ini` when it is put in place.
    pub defaults: Vec<IniValue>,
    /// The group of translations with `packageMissing` and `operationInProgress`.
    pub texts: &'static str,
    pub operation: Solo,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inspection {
    pub installed: bool,
    /// The files differ from the packages.
    pub outdated: bool,
    pub runtime: ComponentVersion,
    pub core: ComponentVersion,
}

impl ImporterFolder {
    fn failure(&self, key: &str) -> Error {
        Error::msg(t!(format!("{}.{key}", self.texts)))
    }

    /// The files of the packages that belong into the folder, by the package. `d3dx.ini` is left out: it differs as
    /// soon as anyone edits it.
    fn differing(&self, bundle: &Bundle, runtime: bool) -> Vec<String> {
        let files = bundle.manifest.files.iter();
        files
            .filter(|(relative, _)| if runtime { *relative == RUNTIME } else { *relative != CONFIG })
            .filter(|(relative, digest)| mi_forks::file_sha256(&self.root.join(relative)).as_ref() != Some(digest))
            .map(|(relative, _)| relative.clone())
            .collect()
    }

    fn is_installed(&self) -> bool {
        [RUNTIME, CONFIG, self.core_script].iter().all(|name| self.root.join(name).is_file())
    }

    pub fn inspect(&self) -> Inspection {
        if !self.is_installed() {
            return Inspection::default();
        }
        let build = |package: &Package, runtime: bool| {
            let bundle = package().ok()?;
            self.differing(&bundle, runtime).is_empty().then(|| bundle.manifest.build())
        };
        let version = fs::read(self.root.join(RUNTIME)).ok().and_then(|bytes| mi_forks::pe_version(&bytes));
        let runtime = ComponentVersion { version, build: build(&self.runtime, true) };
        let core = ComponentVersion {
            version: core_version(&self.root.join(self.core_script)),
            build: build(&self.core, false),
        };
        Inspection { installed: true, outdated: runtime.build.is_none() || core.build.is_none(), runtime, core }
    }

    /// Writes what differs from the packages, so an intact folder is left alone. `stopped` fails while the game has
    /// the files open; it is only asked when there is something to write.
    fn update(&self, stopped: impl FnOnce() -> Result<()>) -> Result<()> {
        let missing = |_| self.failure("packageMissing");
        let runtime = (self.runtime)().map_err(missing)?;
        let core = (self.core)().map_err(missing)?;
        let config = core.files.get(CONFIG).ok_or_else(|| self.failure("packageMissing"))?;
        ensure!(runtime.files.contains_key(RUNTIME), self.failure("packageMissing"));
        let mut plans = Vec::new();
        for (bundle, is_runtime) in [(&runtime, true), (&core, false)] {
            for relative in self.differing(bundle, is_runtime) {
                let contents = bundle.read(&relative).ok_or_else(|| self.failure("packageMissing"))?;
                plans.push(Replacement::write(relative, contents));
            }
        }
        if !self.root.join(CONFIG).is_file() {
            plans.push(Replacement::write(CONFIG, set_ini_values(fs::read(config)?, &self.defaults)));
        }
        if !plans.is_empty() {
            stopped()?;
            mi_forks::replace_files(&self.root, &plans)?;
        }
        fs::create_dir_all(self.root.join("Mods"))?;
        Ok(())
    }

    pub fn install(&self, stopped: impl FnOnce() -> Result<()>) -> Result<()> {
        let _operation = self.operation.begin().ok_or_else(|| self.failure("operationInProgress"))?;
        self.update(stopped)
    }

    /// Brings the folder up to the packages and names the game in `d3dx.ini`: the runtime unloads itself from any
    /// other program. Runs before the bridges, which write into the folder.
    pub fn prepare_launch(&self, target: &str, stopped: impl FnOnce() -> Result<()>) -> Result<()> {
        let _operation = self.operation.begin().ok_or_else(|| self.failure("operationInProgress"))?;
        self.update(stopped)?;
        let text = fs::read(self.root.join(CONFIG))?;
        let named = set_ini_value(&text, "Loader", "target", target);
        if named != text {
            mi_forks::replace_files(&self.root, &[Replacement::write(CONFIG, named)])?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn naming_the_game_changes_the_first_loader_section_and_not_another_byte() {
        let set = |text: &[u8], value: &str| set_ini_value(text, "Loader", "target", value);
        let text = b"\xEF\xBB\xBF; \xC0\xB6\xC9\xAB\r\n[Include]\r\ntarget = no\r\n[ loader ] ; note\r\n;target = old.exe\r\n  Target=\tAzurPromilia.exe  \r\n\r\nlaunch =\r\n[Loader]\ntarget = second.exe";
        let expected = b"\xEF\xBB\xBF; \xC0\xB6\xC9\xAB\r\n[Include]\r\ntarget = no\r\n[ loader ] ; note\r\n;target = old.exe\r\n  Target=\tAzurPromiliaJP.exe\r\n\r\nlaunch =\r\n[Loader]\ntarget = second.exe";
        assert_eq!(set(text, "AzurPromiliaJP.exe"), expected);
        assert_eq!(set(text, "azurpromilia.EXE"), text, "the runtime compares names without case");
        let ini = |text: &str| String::from_utf8(set(text.as_bytes(), "a.exe")).unwrap();
        assert_eq!(
            ini("[Loader]\nmodule = d3d11.dll\n[Hunting]\ntarget = x\n"),
            "[Loader]\ntarget = a.exe\nmodule = d3d11.dll\n[Hunting]\ntarget = x\n"
        );
        assert_eq!(ini("[Loader]"), "[Loader]\r\ntarget = a.exe\r\n");
        assert_eq!(ini("[Hunting]\nhunting = 1"), "[Hunting]\nhunting = 1\n[Loader]\ntarget = a.exe\n");
    }

    #[test]
    fn a_core_states_its_version_with_the_last_two_numbers_together() {
        let folder = tempfile::tempdir().unwrap();
        let script = folder.path().join("main.ini");
        for (text, version) in [("0.50", "0.5.0"), ("1.51", "1.5.1"), ("1.4", "1.4.0"), ("2.012", "2.0.12")] {
            fs::write(&script, format!("; x\nglobal $wwmi_version = {text}\n")).unwrap();
            assert_eq!(core_version(&script).as_deref(), Some(version));
        }
    }

    pub type Started = Arc<Mutex<Vec<Vec<String>>>>;

    /// A loader that writes `answer` instead of starting anything. `REQUEST` in it stands for the request's id.
    pub fn answering(program: &Path, answer: &'static str) -> (Loader, Started) {
        let started = Started::default();
        let (record, program) = (started.clone(), program.to_path_buf());
        let start = move |_: &Path, folder: &Path, args: &[String]| {
            let id = &args[args.iter().position(|word| word == "--request").unwrap() + 1];
            fs::write(folder.join(STATUS), answer.replace("REQUEST", id)).unwrap();
            record.lock().unwrap().push(args.to_vec());
            ensure!(!answer.is_empty(), "cancelled");
            Ok(())
        };
        let loader = Loader {
            program: Box::new(move || Some(program.clone())),
            start: Box::new(start),
            timeout: Duration::from_millis(60),
            interval: Duration::from_millis(5),
        };
        (loader, started)
    }

    #[test]
    fn the_loader_gets_every_word_and_its_answer_decides() {
        let folder = tempfile::tempdir().unwrap();
        let program = crate::games::test_files::write(folder.path(), "game.exe", "");
        let request = StartRequest {
            root: folder.path().into(),
            program: program.clone(),
            args: vec!["-x y".into()],
            parent: Some("Games.exe".into()),
            hook: true,
            start: Some(StartWay::Shell),
            earlier: vec!["a.dll".into()],
            libraries: vec!["b.dll".into()],
            ..Default::default()
        };
        let launch = |answer| answering(&program, answer).0.launch("backend.importers", &request);
        let (loader, started) = answering(&program, r#"{"request":"REQUEST","state":"loaded","pid":7,"error":126}"#);
        let launched = loader.launch("backend.importers", &request).unwrap();
        assert_eq!(launched, Launched { pid: Some(7), skipped: Some(126), waiting: false });
        let words = started.lock().unwrap()[0].join("|");
        assert!(words.ends_with(
            "|--launch|Games.exe|--method|hook|--start|shell|--before|a.dll|--with|b.dll|--arg|-x y"
        ));
        assert!(launch(r#"{"request":"REQUEST","state":"waiting"}"#).unwrap().waiting);
        for (answer, message) in [
            (r#"{"request":"REQUEST","state":"error","error":740}"#, "loaderElevation"),
            (r#"{"request":"REQUEST","state":"error","error":183}"#, "loaderBusy"),
        ] {
            assert_eq!(launch(answer).unwrap_err().to_string(), t!(format!("backend.importers.{message}")));
        }
        assert!(launch(r#"{"request":"other","state":"loaded","pid":1}"#).is_err());
        assert!(launch("").is_err());
    }
}
