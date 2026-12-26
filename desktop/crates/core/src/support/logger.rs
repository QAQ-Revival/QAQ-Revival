//! The manager's log. `info!`, `warn!` and `error!` go to its files too; [`event`] adds an entry
//! with an area and details, as the logs page shows them.

use std::{fmt::Display, path::PathBuf, sync::OnceLock};

use chrono::Utc;
use log::{LevelFilter, Log, Metadata, Record};
use serde::Serialize;
use serde_json::{Value, json};

pub use super::history::{Area, History, Level};
use super::js;

pub fn directory() -> PathBuf {
    super::paths::profile_dir().join("logs")
}

pub fn history() -> &'static History {
    static HISTORY: OnceLock<History> = OnceLock::new();
    HISTORY.get_or_init(|| History::new(directory()))
}

fn line(level: Level, message: impl Display) -> String {
    format!("[{}] [{}] {message}", Utc::now().format("%Y-%m-%d %H:%M:%S%.3f"), level.name())
}

struct Backend;

impl Log for Backend {
    fn enabled(&self, metadata: &Metadata) -> bool {
        // Libraries report their troubles only.
        let limit = if metadata.target().starts_with("qaqr") { LevelFilter::Debug } else { LevelFilter::Warn };
        metadata.level() <= limit
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let level = match record.level() {
            log::Level::Error => Some(Level::Error),
            log::Level::Warn => Some(Level::Warn),
            log::Level::Info => Some(Level::Info),
            _ => None,
        };
        if cfg!(debug_assertions) {
            eprintln!("[{}] {}: {}", record.level(), record.target(), record.args());
        }
        if let Some(level) = level {
            let line = line(level, record.args());
            // The kit asks for a font nobody has to learn which one Windows takes instead.
            if !line.contains("gpui-kit-font-that-is-not-installed") {
                history().append(line);
            }
        }
    }

    fn flush(&self) {
        history().flush();
    }
}

/// Installs the `log` backend and records panics. Call it once, before anything logs.
pub fn initialize() {
    if log::set_logger(&Backend).is_err() {
        return;
    }
    log::set_max_level(LevelFilter::Debug);
    if let Err(error) = history().initialize() {
        eprintln!("[Logger] Cannot open logs: {error:#}");
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        event(Area::System, Level::Error, format!("panic: {panic}"), backtrace.to_string());
        history().flush();
        previous(panic);
    }));
    let machine = json!({ "platform": std::env::consts::OS, "arch": std::env::consts::ARCH, "executable": std::env::current_exe().ok() });
    event(Area::System, Level::Info, format!("{} {}", crate::APP_NAME, env!("CARGO_PKG_VERSION")), machine);
}

/// Records an operation. Details may hold local paths and archive passwords, so they go to the
/// user's own files only. Text is written as it is, everything else as indented JSON; `()` adds
/// no details.
pub fn event(area: Area, level: Level, title: impl AsRef<str>, detail: impl Serialize) {
    let title = title.as_ref().split(['\r', '\n']).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
    let detail = match serde_json::to_value(detail) {
        Ok(Value::Null) => String::new(),
        Ok(Value::String(text)) => text,
        Ok(value) => js::stringify_pretty(&value),
        Err(error) => error.to_string(),
    };
    let mut entry = line(level, format_args!("[{}] {title}", area.name()));
    if !detail.is_empty() {
        entry.push('\n');
        entry.push_str(&detail);
    }
    history().append(entry);
}
