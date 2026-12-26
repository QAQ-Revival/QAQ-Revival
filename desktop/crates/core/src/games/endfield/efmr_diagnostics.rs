//! EFMR's local log and capture settings. Filters belong to the author of the hunting file.

use std::collections::BTreeSet;

use super::{
    efmr_control,
    efmr_shortcuts::Shortcut,
    native_settings, runtime_version,
    settings_file::{self, Contents, Document, Extent},
};
use crate::{install::mi_forks::write_atomic, prelude::*};

const LOG: &str = "efmr-diagnostics.ini";
const HUNT: &str = "efmr-hunting.ini";
const PROBE: &str = "efmr-ui-probe.flag";
const FIRST: [u32; 4] = [1, 1, 0, 296];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Diagnostic {
    Log,
    Statistics,
    Slow,
    Features,
    Samples,
    Menu,
    Controls,
    Probe,
    Hunting,
    Arguments,
    Luminance,
    Dispatches,
    Shaders,
    Streamline,
}

use Diagnostic::*;

impl Diagnostic {
    pub const REPORTS: [Self; 6] = [Statistics, Slow, Features, Samples, Menu, Controls];
    pub const CAPTURES: [Self; 5] = [Arguments, Luminance, Dispatches, Shaders, Streamline];

    pub fn name(self) -> &'static str {
        match self {
            Log => "log",
            Statistics => "statistics",
            Slow => "slow",
            Features => "features",
            Samples => "samples",
            Menu => "menu",
            Controls => "controls",
            Probe => "probe",
            Hunting => "hunting",
            Arguments => "arguments",
            Luminance => "luminance",
            Dispatches => "dispatches",
            Shaders => "shaders",
            Streamline => "streamline",
        }
    }

    fn key(self) -> &'static str {
        if matches!(self, Log | Hunting) { "enabled" } else { self.name() }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiagnosticChange {
    Switch { field: Diagnostic, on: bool },
    Frames(u8),
}

impl DiagnosticChange {
    fn file(self) -> &'static str {
        match self {
            Self::Switch { field: Probe, .. } => PROBE,
            Self::Switch { field, .. } if field == Log || Diagnostic::REPORTS.contains(&field) => LOG,
            _ => HUNT,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    pub root: PathBuf,
    pub supported: bool,
    pub switches: BTreeSet<Diagnostic>,
    pub frames: u8,
    pub capture_key: String,
    pub log_protected: bool,
    pub hunting_protected: bool,
    pub temporary: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticUpdate {
    pub settings: Diagnostics,
    pub applied: bool,
    /// The file was saved even when a running game could not confirm the change.
    pub warning: Option<String>,
}

struct File {
    document: Document,
    switches: BTreeSet<Diagnostic>,
    frames: u8,
    temporary: bool,
}

fn filter(name: &str, value: &str) -> bool {
    if value.starts_with('+') {
        return false;
    }
    match name {
        "kind" => matches!(value, "indexed" | "direct"),
        "ib" | "vs" | "ps" => {
            let hex = value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")).unwrap_or(value);
            !hex.starts_with('+') && u32::from_str_radix(hex, 16).is_ok()
        }
        "base" => value.parse::<i32>().is_ok(),
        "instances" | "width" | "height" => value.parse::<u32>().is_ok_and(|n| n != 0),
        "outputs" => value.parse::<u8>().is_ok(),
        "count" | "first" | "start" => value.parse::<u32>().is_ok(),
        "uniforms" => {
            let sizes = value.strip_suffix(',').unwrap_or(value);
            sizes.split(',').count() <= 4
                && sizes.split(',').all(|s| {
                    let s = s.trim_matches([' ', '\t', '\r']);
                    !s.starts_with('+') && s.parse::<u32>().is_ok_and(|n| (16..=65536).contains(&n) && n % 4 == 0)
                })
        }
        _ => false,
    }
}

fn read_file(root: &Path, file: &str) -> Option<File> {
    let hunting = file == HUNT;
    let (section, master, fields) = if hunting {
        ("[hunting]", Hunting, Diagnostic::CAPTURES.as_slice())
    } else {
        ("[diagnostics]", Log, Diagnostic::REPORTS.as_slice())
    };
    let lines = match settings_file::read(&root.join(file)) {
        Contents::Unusable => return None,
        Contents::Missing => {
            let mut lines = vec![format!("{section}\r")];
            if hunting {
                lines.push("enabled=0\r".into());
            }
            lines.push(String::new());
            lines
        }
        Contents::Lines(lines) => lines,
    };
    let mut switches = BTreeSet::new();
    if !hunting {
        switches.insert(Log);
        switches.extend(fields);
    }
    let mut frames = 1;
    let mut temporary = false;
    let mut direct = false;
    let mut positions = std::collections::HashMap::new();
    for entry in settings_file::entries(&lines, section)? {
        let (name, value) = (entry.name, entry.value);
        if positions.insert(name.to_owned(), entry.line).is_some() {
            return None;
        }
        if let Some(field) = std::iter::once(master).chain(fields.iter().copied()).find(|f| f.key() == name) {
            match (hunting, value) {
                (true, "1") | (false, "on") => {
                    switches.insert(field);
                }
                (true, "0") if field != Streamline => {
                    switches.remove(&field);
                }
                (false, "off") => {
                    switches.remove(&field);
                }
                _ => return None,
            }
        } else if !hunting {
            return None;
        } else if name == "temporary" && value == "1" {
            temporary = true;
        } else if name == "frames" && !value.starts_with('+') {
            frames = value.parse().ok().filter(|n| (1..=4).contains(n))?;
        } else if filter(name, value) {
            direct |= name == "kind" && value == "direct";
        } else {
            return None;
        }
    }
    if hunting
        && (!positions.contains_key("enabled")
            || direct && (positions.contains_key("ib") || positions.contains_key("base")))
    {
        return None;
    }
    if temporary
        && (frames != 1
            || !positions.contains_key("frames")
            || !switches.contains(&Hunting)
            || switches.len() != 1
            || positions.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "enabled" | "frames" | "temporary" | "arguments" | "luminance" | "dispatches" | "shaders"
                )
            }))
    {
        return None;
    }
    Some(File { document: Document { lines, positions }, switches, frames, temporary })
}

pub(super) fn hunting_on(root: &Path, version: Option<&str>) -> bool {
    let allowed =
        !runtime_version::at_least(version, FIRST) || read_file(root, LOG).is_none_or(|f| f.switches.contains(&Log));
    allowed && read_file(root, HUNT).is_some_and(|f| f.switches.contains(&Hunting))
}

pub(super) fn read(root: &Path, version: Option<&str>) -> Diagnostics {
    let logs = read_file(root, LOG);
    let hunt = read_file(root, HUNT);
    let mut switches: BTreeSet<_> = logs.iter().chain(&hunt).flat_map(|f| f.switches.iter().copied()).collect();
    if root.join(PROBE).is_file() {
        switches.insert(Probe);
    }
    let options = native_settings::saved_shortcuts(root);
    Diagnostics {
        root: root.to_owned(),
        supported: runtime_version::at_least(version, FIRST),
        switches,
        frames: hunt.as_ref().map_or(1, |f| f.frames),
        capture_key: options.shortcut(Shortcut::CaptureKey).unwrap_or(Shortcut::CaptureKey.default_key()).into(),
        log_protected: logs.is_none(),
        hunting_protected: hunt.is_none(),
        temporary: hunt.is_some_and(|f| f.temporary),
    }
}

pub(super) fn write(root: &Path, change: DiagnosticChange) -> Result<()> {
    let name = change.file();
    let path = root.join(name);
    let protected = || anyhow::anyhow!(t!("desktop.efmr.diagnostics.protected", file = name));
    let save = |bytes: Option<&[u8]>| {
        write_atomic(&path, bytes).map_err(|error| {
            warn!("{name}: {error:#}");
            anyhow::anyhow!(t!("desktop.efmr.diagnostics.writeFailed", file = name))
        })
    };
    if let DiagnosticChange::Switch { field: Probe, on } = change {
        if path.is_file() == on {
            return Ok(());
        }
        return save(on.then_some(b""));
    }
    let current = read_file(root, name).filter(|f| !f.temporary).ok_or_else(protected)?;
    let mut document = current.document;
    match change {
        DiagnosticChange::Frames(n @ 1..=4) => document.set("frames", &n.to_string(), Extent::Line),
        DiagnosticChange::Frames(_) => return Err(protected()),
        // EFMR accepts only streamline=1. Its absence switches observation off.
        DiagnosticChange::Switch { field: Streamline, on: false } => {
            if let Some(&index) = document.positions.get("streamline") {
                document.lines.remove(index);
            }
        }
        DiagnosticChange::Switch { field, on } => {
            let value = match (name, on) {
                (LOG, true) => "on",
                (LOG, false) => "off",
                (_, true) => "1",
                (_, false) => "0",
            };
            document.set(field.key(), value, Extent::Line);
        }
    }
    let text = document.text();
    ensure!(text.len() <= settings_file::MAX_BYTES, t!("desktop.efmr.diagnostics.tooLarge", file = name));
    save(Some(text.as_bytes()))
}

pub(super) fn apply(settings: Diagnostics, change: DiagnosticChange) -> DiagnosticUpdate {
    let control = efmr_control::control(&settings.root);
    let mut update = DiagnosticUpdate { settings, applied: false, warning: None };
    if !control.is_running() {
        return update;
    }
    if !update.settings.supported {
        update.warning = Some(t!("desktop.efmr.diagnostics.upgrade"));
        return update;
    }
    let args: &[&str] = match change.file() {
        HUNT => &["hunting"],
        PROBE => &["probe"],
        _ => &[],
    };
    match control.session(|pipe| pipe.request("diagnostics", args)?.accepted(&efmr_control::SPEC)) {
        Ok(_) => update.applied = true,
        // The generic "failed" message is specific to Mod scripts. This command runs none.
        Err(error) if error.remote() == Some("failed") => {
            update.warning = Some(t!("desktop.efmr.diagnostics.refused"));
        }
        Err(error) => update.warning = Some(t!("desktop.efmr.diagnostics.pending", error = error)),
    }
    update
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn toggle(field: Diagnostic, on: bool) -> DiagnosticChange {
        DiagnosticChange::Switch { field, on }
    }

    #[test]
    fn a_pause_keeps_the_capture_and_the_other_switches() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let version = Some("1.1.0.296");
        let defaults = read(root, version);
        assert!(defaults.supported && defaults.switches.contains(&Log));
        assert_eq!(defaults.switches.len(), 7);
        assert!(!root.join(LOG).exists());
        for change in [
            toggle(Slow, false),
            toggle(Probe, true),
            toggle(Hunting, true),
            DiagnosticChange::Frames(4),
            toggle(Log, false),
        ] {
            write(root, change).unwrap();
        }
        assert!(!hunting_on(root, version));
        write(root, toggle(Log, true)).unwrap();
        let saved = read(root, version);
        assert!(hunting_on(root, version) && saved.switches.contains(&Probe));
        assert!(!saved.switches.contains(&Slow));
        assert_eq!(saved.frames, 4);
        write(root, toggle(Probe, false)).unwrap();
        assert!(!root.join(PROBE).exists());
    }

    #[test]
    fn edits_keep_filters_and_remove_only_the_streamline_line() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = root.join(HUNT);
        let source =
            "\u{feff}[hunting]\r\n; keep\r\nenabled = 1 \r\nib=0xEd12A3\r\ncount=7\r\nfirst=0\r\nuniforms=16, 784\r\n";
        fs::write(&file, source).unwrap();
        for change in
            [toggle(Streamline, true), toggle(Arguments, true), toggle(Streamline, false), toggle(Hunting, false)]
        {
            write(root, change).unwrap();
        }
        assert_eq!(fs::read_to_string(file).unwrap(), source.replace("= 1 ", "= 0 ") + "arguments=1\r\n");
    }

    #[test]
    fn unknown_or_one_shot_files_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for text in [
            "frames=1\ntemporary=1",
            "frames=2\ntemporary=1",
            "frames=5",
            "kind=direct\nib=10",
            "unknown=1",
            "enabled=1",
            "uniforms=15",
        ] {
            let source = format!("[hunting]\nenabled=1\n{text}\n");
            fs::write(root.join(HUNT), &source).unwrap();
            assert_eq!(read(root, None).temporary, text == "frames=1\ntemporary=1");
            assert!(write(root, toggle(Hunting, false)).is_err());
            assert_eq!(fs::read_to_string(root.join(HUNT)).unwrap(), source);
        }
        fs::write(root.join(LOG), "[diagnostics]\nmenu=yes\n").unwrap();
        assert!(write(root, toggle(Menu, false)).is_err());
        assert!(read(root, None).log_protected);
    }
}
