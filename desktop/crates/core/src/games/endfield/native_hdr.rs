//! EFMR's HDR10 output, `efmr-hdr.ini`.

use super::{
    runtime_version::{Version, at_least},
    settings_file::{self, Contents, Document, Extent},
};
use crate::{install::mi_forks::write_atomic, prelude::*, support::js};

pub const HDR_FILE: &str = "efmr-hdr.ini";
const SECTION: &str = "[hdr]";
/// The first runtime that measures the white levels itself and knows one for the interface.
const CALIBRATED: Version = [1, 1, 0, 267];
/// The names in the file, in the order of a new one.
const FIELDS: [&str; 6] = ["enabled", "paper_white", "peak", "highlights", "curve", "ui_white"];

/// A brightness the runtime chooses, or one in nits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "LevelText", into = "LevelText")]
pub enum Level {
    #[default]
    Auto,
    Nits(f64),
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum LevelText {
    Nits(f64),
    Word(String),
}

impl From<LevelText> for Level {
    fn from(text: LevelText) -> Self {
        match text {
            LevelText::Nits(nits) => Self::Nits(nits),
            LevelText::Word(_) => Self::Auto,
        }
    }
}

impl From<Level> for LevelText {
    fn from(level: Level) -> Self {
        match level {
            Level::Nits(nits) => Self::Nits(nits),
            Level::Auto => Self::Word("auto".into()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HdrCurve {
    #[default]
    Gamma22,
    Srgb,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VulkanHdr {
    /// The file holds something the manager does not know. The other values mean nothing then.
    pub read_only: bool,
    pub enabled: bool,
    /// 80 to 500 nits. Older runtimes have no `Auto` here.
    pub paper_white: Level,
    /// 80 to 500 nits. Nothing on a runtime that has no level for the interface.
    pub ui_white: Option<Level>,
    /// 400 to 10000 nits.
    pub peak: Level,
    /// 0 to 2.
    pub highlights: f64,
    pub curve: HdrCurve,
}

/// Fields left out stay as they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VulkanHdrChange {
    pub enabled: Option<bool>,
    pub paper_white: Option<Level>,
    pub ui_white: Option<Level>,
    pub peak: Option<Level>,
    pub highlights: Option<f64>,
    pub curve: Option<HdrCurve>,
}

/// What the file held before a change, for [`restore_vulkan_hdr`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviousHdr(Option<Vec<u8>>);

fn failure(key: &str) -> Error {
    anyhow::anyhow!(t!(format!("backend.endfieldHdr.{key}")))
}

fn switch(on: bool) -> String {
    if on { "on" } else { "off" }.into()
}

fn rounded(value: f64) -> String {
    js::number((value * 100.).round() / 100.)
}

fn level_text(level: Level) -> String {
    match level {
        Level::Auto => "auto".into(),
        Level::Nits(nits) => rounded(nits),
    }
}

fn curve_text(curve: HdrCurve) -> String {
    match curve {
        HdrCurve::Gamma22 => "gamma22",
        HdrCurve::Srgb => "srgb",
    }
    .into()
}

fn number(text: &str, low: f64, high: f64) -> Option<f64> {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let (whole, fraction) = text.split_once('.').unwrap_or((text, "0"));
    let value: f64 = text.parse().ok().filter(|_| digits(whole) && digits(fraction))?;
    (value >= low && value <= high).then_some(value)
}

fn level(text: &str, low: f64, high: f64) -> Option<Level> {
    if text == "auto" { Some(Level::Auto) } else { number(text, low, high).map(Level::Nits) }
}

impl VulkanHdr {
    fn defaults(calibrated: bool) -> Self {
        Self {
            read_only: false,
            enabled: false,
            paper_white: if calibrated { Level::Auto } else { Level::Nits(203.) },
            ui_white: calibrated.then_some(Level::Auto),
            peak: Level::Auto,
            highlights: 1.,
            curve: HdrCurve::Gamma22,
        }
    }

    fn text(&self, field: &str) -> Option<String> {
        Some(match field {
            "enabled" => switch(self.enabled),
            "paper_white" => level_text(self.paper_white),
            "ui_white" => level_text(self.ui_white?),
            "peak" => level_text(self.peak),
            "highlights" => rounded(self.highlights),
            _ => curve_text(self.curve),
        })
    }

    /// Takes a value as the file writes it. Nothing when the runtime would refuse it.
    fn set(&mut self, field: &str, value: &str) -> Option<()> {
        match field {
            "enabled" => self.enabled = matches!(value, "on" | "off").then_some(value == "on")?,
            "paper_white" => self.paper_white = level(value, 80., 500.)?,
            "ui_white" => self.ui_white = Some(level(value, 80., 500.)?),
            "peak" => self.peak = level(value, 400., 10000.)?,
            "highlights" => self.highlights = number(value, 0., 2.)?,
            "curve" => {
                self.curve = [HdrCurve::Gamma22, HdrCurve::Srgb].into_iter().find(|curve| curve_text(*curve) == value)?;
            }
            _ => return None,
        }
        Some(())
    }

    /// Whether only a runtime that calibrates itself reads these values.
    fn needs_calibration(&self) -> bool {
        self.paper_white == Level::Auto || self.ui_white.is_some()
    }
}

impl VulkanHdrChange {
    fn texts(&self) -> Vec<(&'static str, String)> {
        let values = [
            self.enabled.map(switch),
            self.paper_white.map(level_text),
            self.peak.map(level_text),
            self.highlights.map(rounded),
            self.curve.map(curve_text),
            self.ui_white.map(level_text),
        ];
        FIELDS.into_iter().zip(values).filter_map(|(field, value)| Some((field, value?))).collect()
    }
}

/// The values and the file they came from. Nothing for a file the runtime of this age or the manager
/// does not understand.
fn read(root: &Path, calibrated: bool) -> Option<(VulkanHdr, Option<Document>)> {
    let mut values = VulkanHdr::defaults(calibrated);
    let lines = match settings_file::read(&root.join(HDR_FILE)) {
        Contents::Missing => return Some((values, None)),
        Contents::Unusable => return None,
        Contents::Lines(lines) => lines,
    };
    let mut document = Document::default();
    for entry in settings_file::entries(&lines, SECTION)? {
        values.set(entry.name, entry.value)?;
        if document.positions.insert(entry.name.to_owned(), entry.line).is_some() {
            return None;
        }
    }
    document.lines = lines;
    (calibrated || !values.needs_calibration()).then_some((values, Some(document)))
}

pub fn vulkan_hdr_settings(root: &Path, version: Option<&str>) -> VulkanHdr {
    let calibrated = at_least(version, CALIBRATED);
    match read(root, calibrated) {
        Some((values, _)) => values,
        None => VulkanHdr { read_only: true, ..VulkanHdr::defaults(calibrated) },
    }
}

/// Returns what [`restore_vulkan_hdr`] takes to undo it, or nothing when nothing changed.
pub fn set_vulkan_hdr(root: &Path, change: &VulkanHdrChange, version: Option<&str>) -> Result<Option<PreviousHdr>> {
    let calibrated = at_least(version, CALIBRATED);
    let texts = change.texts();
    let mut checked = VulkanHdr::defaults(calibrated);
    let valid = texts.iter().all(|(field, value)| checked.set(field, value).is_some());
    if texts.is_empty() || !valid || !calibrated && checked.needs_calibration() {
        return Err(failure("invalidValue"));
    }
    let (mut values, document) = read(root, calibrated).ok_or_else(|| failure("vulkanProtected"))?;
    let changed: Vec<_> = texts.into_iter().filter(|(field, value)| values.text(field).as_ref() != Some(value)).collect();
    // A missing file already means off.
    if changed.is_empty() {
        return Ok(None);
    }
    let file = root.join(HDR_FILE);
    let previous = match &document {
        Some(_) => Some(std::fs::read(&file).map_err(|_| failure("vulkanProtected"))?),
        None => None,
    };
    let text = if let Some(mut document) = document {
        for (field, value) in &changed {
            document.set(field, value, Extent::Word);
        }
        document.text()
    } else {
        for (field, value) in &changed {
            values.set(field, value);
        }
        let defaults = VulkanHdr::defaults(calibrated);
        // A newer runtime calibrates what the file does not name.
        let named = |field: &&str| *field == "enabled" || !calibrated || values.text(field) != defaults.text(field);
        let entries = FIELDS.into_iter().filter(named).filter_map(|field| Some((field, values.text(field)?)));
        settings_file::new_text(SECTION, entries)
    };
    if text.len() > settings_file::MAX_BYTES {
        return Err(failure("vulkanProtected"));
    }
    write_atomic(&file, Some(text.as_bytes())).map_err(|error| {
        warn!("{HDR_FILE}: {error:#}");
        failure("vulkanWriteFailed")
    })?;
    Ok(Some(PreviousHdr(previous)))
}

pub fn restore_vulkan_hdr(root: &Path, previous: &PreviousHdr) -> Result<()> {
    write_atomic(&root.join(HDR_FILE), previous.0.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const OLD: Option<&str> = Some("1.1.0.266");
    const NEW: Option<&str> = Some("1.1.0.267");

    fn on() -> VulkanHdrChange {
        VulkanHdrChange { enabled: Some(true), ..Default::default() }
    }

    #[test]
    fn a_new_file_names_what_its_runtime_needs() {
        let folder = tempfile::tempdir().unwrap();
        let (root, file) = (folder.path(), folder.path().join(HDR_FILE));
        assert_eq!(set_vulkan_hdr(root, &VulkanHdrChange { enabled: Some(false), ..Default::default() }, OLD).unwrap(), None);
        let previous = set_vulkan_hdr(root, &on(), OLD).unwrap().unwrap();
        let text = "[hdr]\r\nenabled=on\r\npaper_white=203\r\npeak=auto\r\nhighlights=1\r\ncurve=gamma22\r\n";
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        restore_vulkan_hdr(root, &previous).unwrap();
        assert!(!file.exists());
        set_vulkan_hdr(root, &VulkanHdrChange { peak: Some(Level::Nits(1000.006)), ..on() }, NEW).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[hdr]\r\nenabled=on\r\npeak=1000.01\r\n");
        assert_eq!(vulkan_hdr_settings(root, NEW).ui_white, Some(Level::Auto));
    }

    #[test]
    fn a_file_or_value_the_runtime_would_refuse_stays_as_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let (root, file) = (folder.path(), folder.path().join(HDR_FILE));
        for text in ["[hdr]\nenabled=on\nfuture=1\n", "[hdr]\nenabled=on\nenabled=on\n", "[hdr]\npaper_white=79\n", "", "[hdr]\nui_white=auto\n"] {
            fs::write(&file, text).unwrap();
            assert!(vulkan_hdr_settings(root, OLD).read_only, "{text}");
            assert!(set_vulkan_hdr(root, &on(), OLD).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }
        assert!(!vulkan_hdr_settings(root, NEW).read_only);
        fs::write(&file, "[hdr]\n; mine\n enabled = off \npaper_white=250\n").unwrap();
        let change = VulkanHdrChange { paper_white: Some(Level::Auto), ..Default::default() };
        assert!(set_vulkan_hdr(root, &change, OLD).is_err());
        assert!(set_vulkan_hdr(root, &VulkanHdrChange { highlights: Some(2.5), ..Default::default() }, NEW).is_err());
        assert!(set_vulkan_hdr(root, &VulkanHdrChange::default(), NEW).is_err());
        let previous = set_vulkan_hdr(root, &VulkanHdrChange { highlights: Some(0.5), ..on() }, OLD).unwrap().unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[hdr]\n; mine\n enabled = on \npaper_white=250\nhighlights=0.5\n");
        restore_vulkan_hdr(root, &previous).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[hdr]\n; mine\n enabled = off \npaper_white=250\n");
    }
}
