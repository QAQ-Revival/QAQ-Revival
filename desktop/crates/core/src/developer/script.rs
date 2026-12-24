//! Runs the Python scripts of the developer kit and reads the JSON lines they print.

use std::{
    ffi::OsString,
    io::{BufRead, BufReader, Read},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::Arc,
    thread,
};

use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    #[default]
    Info,
    Warn,
    Error,
    Success,
    Progress,
}

/// One line of a script, or its end.
#[derive(Clone, Debug, PartialEq)]
pub enum ScriptOutput {
    /// A JSON object the script printed.
    Message(Map<String, Value>),
    Log { message: String, level: LogLevel },
    Finished { exit_code: i32 },
}

#[derive(Clone, Debug, Default)]
pub struct ScriptRun {
    pub python: String,
    pub script: PathBuf,
    pub arguments: Vec<OsString>,
    pub environment: Vec<(&'static str, OsString)>,
}

impl ScriptRun {
    /// Adds an option and its value, unless the value is empty.
    pub fn option(&mut self, name: &str, value: impl Into<OsString>) {
        let value = value.into();
        if !value.is_empty() {
            self.arguments.extend([name.into(), value]);
        }
    }
}

/// A script that is running.
#[derive(Clone, Copy, Debug)]
pub struct ScriptProcess {
    pid: u32,
}

impl ScriptProcess {
    /// Ends the script and everything it started.
    pub fn stop(&self) -> Result<()> {
        hidden("taskkill").args(["/pid", &self.pid.to_string(), "/T", "/F"]).output()?;
        Ok(())
    }
}

fn hidden(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW.0).stdin(Stdio::null());
    command
}

/// The non-empty lines of a stream. Text that is not UTF-8 is kept as far as it can be read.
fn lines(stream: impl Read) -> impl Iterator<Item = String> {
    let lines = BufReader::new(stream).split(b'\n').map_while(Result::ok);
    lines.map(|line| String::from_utf8_lossy(&line).trim().to_owned()).filter(|line| !line.is_empty())
}

fn parse(line: String) -> ScriptOutput {
    match serde_json::from_str(&line) {
        Ok(message) => ScriptOutput::Message(message),
        Err(_) => ScriptOutput::Log { message: line, level: LogLevel::Info },
    }
}

/// Starts a script. `output` is called from other threads for each line and once at the end.
pub fn run(run: ScriptRun, output: impl Fn(ScriptOutput) + Send + Sync + 'static) -> std::io::Result<ScriptProcess> {
    let python = if run.python.is_empty() { "python" } else { &run.python };
    let mut command = hidden(python);
    command.arg(&run.script).args(&run.arguments).envs(run.environment);
    command.env("PYTHONIOENCODING", "utf-8").env("PYTHONUNBUFFERED", "1");
    if let Some(folder) = run.script.parent() {
        command.current_dir(folder);
    }
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let process = ScriptProcess { pid: child.id() };
    info!("developer script {} started as {}", run.script.display(), process.pid);
    let output = Arc::new(output);
    let errors = child.stderr.take().map(|stream| {
        let output = output.clone();
        thread::spawn(move || {
            for line in lines(stream) {
                output(ScriptOutput::Log { message: format!("[stderr] {line}"), level: LogLevel::Warn });
            }
        })
    });
    task::detach("developer-script", move || {
        for line in child.stdout.take().into_iter().flat_map(lines) {
            output(parse(line));
        }
        if let Some(errors) = errors {
            let _ = errors.join();
        }
        let exit_code = child.wait().ok().and_then(|status| status.code()).unwrap_or(-1);
        info!("developer script {} exited with {exit_code}", process.pid);
        output(ScriptOutput::Finished { exit_code });
    });
    Ok(process)
}

/// The text of a field, or a number written out.
pub fn text(message: &Map<String, Value>, name: &str) -> String {
    match message.get(name) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

pub fn count(message: &Map<String, Value>, name: &str) -> u32 {
    message.get(name).and_then(Value::as_u64).unwrap_or(0) as u32
}

/// An id, which the scripts write as a number or as text.
pub fn id(message: &Map<String, Value>, name: &str) -> Option<u64> {
    text(message, name).parse().ok().filter(|id| *id > 0)
}

pub fn level(message: &Map<String, Value>) -> LogLevel {
    message.get("level").and_then(|level| LogLevel::deserialize(level).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_script_reports_its_lines_its_errors_and_its_end() {
        let folder = tempfile::tempdir().unwrap();
        let script = folder.path().join("script.cmd");
        std::fs::write(&script, "@echo {\"type\":\"log\",\"message\":\"a\"}\r\n@echo plain\r\n@echo oops 1>&2\r\n@exit 3\r\n").unwrap();
        let (sender, receiver) = mpsc::channel();
        // `cmd` stands for Python: it runs the script named by its last argument.
        let run_script = ScriptRun { python: "cmd".into(), script: "/d".into(), arguments: vec!["/c".into(), script.into()], ..Default::default() };
        run(run_script, move |output| sender.send(output).unwrap()).unwrap();
        let mut outputs: Vec<_> = receiver.iter().collect();
        assert_eq!(outputs.pop(), Some(ScriptOutput::Finished { exit_code: 3 }));
        assert!(outputs.contains(&ScriptOutput::Log { message: "[stderr] oops".into(), level: LogLevel::Warn }));
        outputs.retain(|output| !matches!(output, ScriptOutput::Log { level: LogLevel::Warn, .. }));
        let ScriptOutput::Message(message) = &outputs[0] else { panic!("{outputs:?}") };
        assert_eq!((text(message, "message"), level(message)), ("a".into(), LogLevel::Info));
        assert_eq!(outputs[1], ScriptOutput::Log { message: "plain".into(), level: LogLevel::Info });
        assert!(run(ScriptRun { python: "no-such-python".into(), ..Default::default() }, |_| {}).is_err());
    }
}
