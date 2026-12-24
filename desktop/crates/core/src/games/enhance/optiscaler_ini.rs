//! `OptiScaler.ini`: OptiScaler saves its own changes to it, so only the keys written here change.

use std::{collections::HashMap, sync::LazyLock};

use regex::Regex;

use super::{
    dlss5::{Dlss5Values, PARAMETERS, ParameterKind},
    optiscaler::{OptiScalerSettings, Upscaler},
};
use crate::{prelude::*, support::js};

/// A section, a key and its value.
pub(super) type Entry = (&'static str, &'static str, String);

/// Values by section and key in lower case.
struct Values(HashMap<(String, String), String>);

impl Values {
    fn read(text: &str) -> Self {
        static SECTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\[([^\]]+)\]").unwrap());
        let mut values = HashMap::new();
        let mut section = String::new();
        for line in text.lines() {
            if let Some(found) = SECTION.captures(line) {
                section = found[1].to_lowercase();
            } else if let Some((key, value)) = line.split_once('=') {
                let key = key.trim();
                if !key.is_empty() && !key.starts_with([';', '#']) {
                    values.insert((section.clone(), key.to_lowercase()), value.trim().to_owned());
                }
            }
        }
        Self(values)
    }

    fn get(&self, section: &str, key: &str) -> &str {
        self.0.get(&(section.to_lowercase(), key.to_lowercase())).map_or("", String::as_str)
    }
}

/// Sets keys and leaves every other line as it is.
pub(super) fn write(text: &str, entries: &[Entry]) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    for (section, key, value) in entries {
        let line = format!("{key}={value}");
        let head = format!("[{section}]");
        let start = lines.iter().position(|line| line.trim().eq_ignore_ascii_case(&head)).unwrap_or_else(|| {
            if lines.last().is_some_and(|line| !line.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(head);
            lines.len() - 1
        });
        let length = lines[start + 1..].iter().take_while(|line| !line.trim_start().starts_with('[')).count();
        let mut end = start + 1 + length;
        let found = lines[start + 1..end].iter().position(|line| {
            line.split_once('=').is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case(key))
        });
        if let Some(found) = found {
            lines[start + 1 + found] = line;
        } else {
            while end > start + 1 && lines[end - 1].trim().is_empty() {
                end -= 1;
            }
            lines.insert(end, line);
        }
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\r\n") + "\r\n"
}

pub(super) fn settings(text: &str) -> OptiScalerSettings {
    let ini = Values::read(text);
    let mut values = Dlss5Values::default();
    for info in &PARAMETERS {
        let text = ini.get("DlssNr", info.ini);
        let value = match info.kind {
            ParameterKind::Toggle => text.to_lowercase().parse::<bool>().ok().map(|on| f64::from(u8::from(on))),
            _ => text.parse::<f64>().ok().filter(|value| value.is_finite()),
        };
        if let Some(value) = value {
            values.set(info.parameter, value);
        }
    }
    let xess = ini.get("Upscalers", "Dx12Upscaler").to_lowercase().starts_with("xess");
    OptiScalerSettings {
        upscaler: if xess { Upscaler::Xess } else { Upscaler::Dlss },
        neural: ini.get("DlssNr", "Enabled").eq_ignore_ascii_case("true"),
        values,
    }
}

/// Every key the manager owns. The menu and its swap chain hooks stay off: they would sit between the
/// game, its frame generation and the HDR output of the Mod loader.
pub(super) fn configuration(settings: &OptiScalerSettings, libraries: &Path, log: &Path, live: &Path) -> Vec<Entry> {
    let path = |path: &Path| path.to_string_lossy().into_owned();
    let (upscaler, dx11) = match settings.upscaler {
        Upscaler::Xess => ("xess", "xess_12"),
        Upscaler::Dlss => ("dlss", if settings.neural { "dlss_12" } else { "dlss" }),
    };
    let mut entries = vec![
        ("Upscalers", "Dx11Upscaler", dx11.to_owned()),
        ("Upscalers", "Dx12Upscaler", upscaler.to_owned()),
        ("Upscalers", "VulkanUpscaler", upscaler.to_owned()),
        ("Libraries", "OptiDllPath", path(libraries)),
        ("Menu", "OverlayMenu", "false".to_owned()),
        ("Hotfix", "CheckForUpdate", "false".to_owned()),
        ("Log", "LogToFile", "true".to_owned()),
        ("Log", "LogLevel", "2".to_owned()),
        ("Log", "LogFileName", path(log)),
        ("DlssNr", "Enabled", settings.neural.to_string()),
        ("DlssNr", "AutoCapture", "false".to_owned()),
        ("DlssNr", "LiveFile", path(live)),
    ];
    entries.extend(PARAMETERS.iter().map(|info| {
        let value = settings.values.get(info.parameter);
        let text = if info.kind == ParameterKind::Toggle { (value != 0.).to_string() } else { js::number(value) };
        ("DlssNr", info.ini, text)
    }));
    entries
}

#[cfg(test)]
pub(super) fn value(text: &str, section: &str, key: &str) -> String {
    Values::read(text).get(section, key).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_named_lines_change() {
        let before = "; mine\r\n[Upscalers]\r\nDx12Upscaler=auto\r\n; note\r\n\r\n[Menu]\r\nScale=1.5\r\n";
        let entries = [
            ("Upscalers", "Dx12Upscaler", "xess".to_owned()),
            ("Upscalers", "VulkanUpscaler", "xess".to_owned()),
            ("DlssNr", "Enabled", "true".to_owned()),
        ];
        let after = write(before, &entries);
        assert_eq!(after, "; mine\r\n[Upscalers]\r\nDx12Upscaler=xess\r\n; note\r\nVulkanUpscaler=xess\r\n\r\n[Menu]\r\nScale=1.5\r\n\r\n[DlssNr]\r\nEnabled=true\r\n");
        assert_eq!(write(&after, &entries), after);
        assert_eq!(write("", &entries[2..]), "[DlssNr]\r\nEnabled=true\r\n");
    }
}
