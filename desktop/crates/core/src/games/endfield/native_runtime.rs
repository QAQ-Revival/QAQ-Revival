//! What `efmr.log` says about the last start of the game: which build it loaded, its scripts and
//! whether hiding the UID, the HUD and HDR worked.
//!
//! Only counts, version numbers and states known here leave this module, never text of the log.

use std::sync::LazyLock;

use regex::{Captures, Regex};

use super::efmr_shortcuts::Shortcut;
use crate::{install::mi_forks::Manifest, prelude::*};

/// Longer lines are never one of ours.
const MAX_LINE: usize = 512;
const PREFIXES: [&str; 10] = [
    "EFMR ready ",
    "F10 reloaded ",
    "F10 preparing ",
    "Control reload preparing ",
    "Reload shortcut key=",
    "UID controls ",
    "UID scripts verified=",
    "HUD ",
    "scripts=",
    "HDR output ",
];
/// Watermark, menu, card, name in the menu, name on the card.
const TARGET_BITS: u32 = 5;
const TARGET_MASK: u32 = (1 << TARGET_BITS) - 1;

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).expect("a valid pattern"));
    };
}
pattern!(HEADER, r"(?i)^EFMR ready ((?:[0-9]{1,5}\.){3}[0-9]{1,5}) (local|[a-f0-9]{12})$");
pattern!(
    SCRIPTS,
    concat!(
        r"^(?:scripts=\d+(?: (?:instructions|selectors|callbacks|compute_family)=\d+){0,4}(?: privatePasses=\d+ privateGraphics=[01])?",
        r"|F10 reloaded \d+ scripts) nativeEntries=(\d{1,9}) fallbackPacks=(\d{1,9})(?: shaderPredicates=\d+ unsupportedRegex=\d+)?",
        r"(?: shaderOverrides=\d+ shaderConflicts=\d+)?(?: unprovided=\d+)?$"
    )
);
pattern!(REQUEST, r"^UID controls requested=(\d{1,2}) hidden=(\d{1,2})$");
pattern!(VERIFIED, r"^UID scripts verified=(\d{1,9}) unrecognised=(\d{1,9})$");
pattern!(
    SAMPLE,
    concat!(
        r"^UID controls (?:off|waiting for Unity|starting|unavailable|external controller|waiting for canvas|active) ",
        r"confirmed=(\d{1,2})(?: seen=(\d{1,2}) hiddenReadback=(\d{1,2}) restored=(\d{1,2}))?$"
    )
);
pattern!(HUD_SHORTCUT, r"^HUD shortcut (hold|toggle|conflict) key=(\w+)$");
pattern!(HUD_OPACITY, r"^HUD opacity (idle|hidden|unavailable|restored|pending)$");
pattern!(PREPARING, r"^(?:F10|Control reload) preparing scripts in background$");
pattern!(RELOAD_KEY, r"^Reload shortcut key=(\w+)$");
pattern!(
    HDR_ON,
    r"^HDR output on layer=[^\s:]+ displayPeak=(\d{1,5}(?:\.\d+)?)(?: \(default 1000\))? windowsHdr=(on|off)(?: |$)"
);
pattern!(HDR_OFF, r"^HDR output off layer=[^\s:]+: (.+)$");

/// A build of the runtime.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeBuild {
    pub version: String,
    /// The short source commit. Nothing for a build made on this computer.
    pub build: Option<String>,
}

impl RuntimeBuild {
    fn new(version: &str, commit: Option<&str>) -> Option<Self> {
        let known = super::runtime_version::parse(version)?.iter().all(|part| *part <= u16::MAX.into());
        let commit = commit.filter(|commit| matches!(commit.len(), 12 | 40) && commit.bytes().all(|byte| byte.is_ascii_hexdigit()));
        known.then(|| Self { version: version.to_owned(), build: commit.map(|commit| commit[..12].to_lowercase()) })
    }
}

/// The runtime on disk against the one the log is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Comparison {
    #[default]
    Unknown,
    Match,
    /// The versions agree and one of them does not tell its commit.
    VersionOnly,
    VersionMismatch,
    BuildMismatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptCounts {
    pub native_entries: u32,
    pub fallback_packs: u32,
}

/// Which of the five things hiding the profile did, as bits: watermark, menu, card, name in the menu,
/// name on the card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UidReport {
    pub requested: Option<u32>,
    /// The scripts of Mods that hide the UID themselves.
    pub verified: Option<u32>,
    pub review: Option<bool>,
    pub confirmed: Option<u32>,
    pub seen: Option<u32>,
    pub hidden_readback: Option<u32>,
    pub restored: Option<u32>,
}

impl UidReport {
    pub const TARGETS: [&str; 5] = ["watermark", "menu", "card", "menuName", "cardName"];

    /// The targets of a mask, as named below `settings.efmr.uid`.
    pub fn targets(mask: u32) -> impl Iterator<Item = &'static str> {
        Self::TARGETS.into_iter().enumerate().filter(move |(bit, _)| mask & (1 << bit) != 0).map(|(_, name)| name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HudReport {
    /// The name of its text below `settings.efmr.runtime.hudState`.
    pub state: String,
    pub key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HdrOffReason {
    /// Switched off in its file.
    Disabled,
    /// The display offers no HDR10.
    Display,
    Failed,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum HdrReport {
    #[serde(rename_all = "camelCase")]
    On { peak: Option<u32>, windows_hdr: bool },
    Off { reason: HdrOffReason },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeSnapshot {
    pub installed: Option<RuntimeBuild>,
    pub loaded: Option<RuntimeBuild>,
    pub comparison: Comparison,
    /// The log was not read to its end, or a reload is half written.
    pub partial: bool,
    pub scripts: Option<ScriptCounts>,
    pub uid: Option<UidReport>,
    pub hud: Option<HudReport>,
    pub hdr: Option<HdrReport>,
    /// The key that reloads in the running game, whatever is saved by now.
    pub reload_key: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sample {
    confirmed: u32,
    seen: Option<u32>,
    hidden_readback: Option<u32>,
    restored: Option<u32>,
}

/// Lines that belong to the script summary that follows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Pending {
    /// The hidden targets above the requested ones.
    request: Option<Option<u32>>,
    verified: Option<(u32, bool)>,
    hud: Option<HudReport>,
}

#[derive(Clone, Debug, Default)]
struct State {
    loaded: Option<RuntimeBuild>,
    scripts: Option<ScriptCounts>,
    request: Option<u32>,
    verified: Option<(u32, bool)>,
    hud: Option<HudReport>,
    sample: Option<Sample>,
    hdr: Option<HdrReport>,
    next: Pending,
    /// Nothing for F10, which has no line of its own.
    reload_key: Option<String>,
    /// The key of a reload under way. Only its success makes it the current one.
    next_reload_key: Option<Option<String>>,
}

fn number(captures: &Captures, index: usize) -> Option<u32> {
    captures.get(index)?.as_str().parse().ok()
}

impl State {
    fn consume(&mut self, line: &str) {
        if line.starts_with("EFMR ready ") {
            let loaded = HEADER.captures(line).and_then(|found| RuntimeBuild::new(&found[1], Some(&found[2])));
            *self = Self { loaded, ..Self::default() };
            return;
        }
        if self.loaded.is_none() {
            return;
        }
        if line.starts_with("HDR output ") {
            self.hdr = hdr_report(line).or(self.hdr);
        } else if PREPARING.is_match(line) {
            self.next_reload_key = Some(None);
        } else if let Some(found) = RELOAD_KEY.captures(line).filter(|found| Shortcut::ReloadKey.accepts(&found[1], true)) {
            let key = Some(found[1].to_owned());
            match &mut self.next_reload_key {
                Some(next) => *next = key,
                None => self.reload_key = key,
            }
        } else if let Some(found) = HUD_SHORTCUT
            .captures(line)
            .filter(|found| &found[2] != "off" && Shortcut::HudKey.accepts(&found[2], true))
        {
            self.next.hud = Some(HudReport { state: found[1].to_owned(), key: found[2].to_owned() });
        } else if let Some(found) = HUD_OPACITY.captures(line) {
            if let Some(hud) = self.hud.as_mut().filter(|hud| hud.state != "conflict") {
                hud.state = found[1].to_owned();
            }
        } else if let Some(found) = REQUEST.captures(line) {
            let (Some(requested), Some(hidden)) = (number(&found, 1), number(&found, 2)) else { return };
            if requested <= TARGET_MASK {
                // The same targets can go from hidden to shown on a reload.
                self.next.request = Some((hidden & !requested == 0).then_some(requested | hidden << TARGET_BITS));
            }
        } else if let Some(found) = VERIFIED.captures(line) {
            self.next.verified = number(&found, 1).zip(number(&found, 2).map(|unknown| unknown > 0));
        } else if let Some(found) = SCRIPTS.captures(line) {
            self.commit(line.starts_with("F10 reloaded "), &found);
        } else if let Some(found) = SAMPLE.captures(line) {
            self.sample = self.accepted_sample(&found).or(self.sample);
        }
    }

    /// The summary of a start or reload. A line it did not repeat is over, not inherited.
    fn commit(&mut self, reloaded: bool, found: &Captures) {
        let key = self.next_reload_key.take();
        if reloaded {
            self.reload_key = key.flatten();
        }
        let next = std::mem::take(&mut self.next);
        let request = next.request.flatten();
        if request.is_none() || request != self.request {
            self.sample = None;
        }
        self.request = request;
        self.verified = next.verified;
        self.hud = next.hud;
        self.scripts = number(found, 1)
            .zip(number(found, 2))
            .map(|(native_entries, fallback_packs)| ScriptCounts { native_entries, fallback_packs });
    }

    /// What a sample says, unless it contradicts itself or what was asked for.
    fn accepted_sample(&self, found: &Captures) -> Option<Sample> {
        let sample = Sample {
            confirmed: number(found, 1)?,
            seen: number(found, 2),
            hidden_readback: number(found, 3),
            restored: number(found, 4),
        };
        let Sample { confirmed, seen, hidden_readback, restored } = sample;
        let (readback, seen_bits) = (hidden_readback.unwrap_or(0), seen.unwrap_or(confirmed));
        if confirmed | seen_bits | readback | restored.unwrap_or(0) > TARGET_MASK
            || confirmed & !seen_bits != 0
            || readback & !seen_bits != 0
        {
            return None;
        }
        if let Some(request) = self.request
            && (seen_bits & !(request & TARGET_MASK) != 0 || readback & !(request >> TARGET_BITS) != 0)
        {
            return None;
        }
        // Releasing a target to the game can restore one outside the new request.
        Some(sample)
    }
}

/// The last swapchain of a session decides.
fn hdr_report(line: &str) -> Option<HdrReport> {
    if let Some(found) = HDR_ON.captures(line) {
        let peak = found[1].parse::<f64>().ok()?.round() as u32;
        return Some(HdrReport::On { peak: (peak > 0).then_some(peak), windows_hdr: &found[2] == "on" });
    }
    if let Some(found) = HDR_OFF.captures(line) {
        let reason = match &found[1] {
            "disabled in efmr-hdr.ini" => HdrOffReason::Disabled,
            "display offers no A2B10G10R10/HDR10_ST2084" => HdrOffReason::Display,
            "an earlier HDR swapchain failed in this session" => HdrOffReason::Failed,
            _ => HdrOffReason::Other,
        };
        return Some(HdrReport::Off { reason });
    }
    line.starts_with("HDR output failed layer=").then_some(HdrReport::Off { reason: HdrOffReason::Failed })
}

/// Where reading stopped and what was found so far. It holds no text of the log.
#[derive(Clone, Debug, Default)]
pub struct Cursor {
    state: State,
    /// Inside a line that is too long.
    skip: bool,
    /// The start of the first line that is not complete.
    pub(super) offset: u64,
}

/// Goes on reading where `previous` stopped; `bytes` start at its offset. The last line may still be
/// written, so it is read again from its start.
pub fn scan(bytes: &[u8], previous: Option<&Cursor>) -> Cursor {
    let mut cursor = previous.cloned().unwrap_or_default();
    let mut start = 0;
    while start < bytes.len() {
        let Some(length) = memchr::memchr(b'\n', &bytes[start..]) else {
            if cursor.skip || bytes.len() - start > MAX_LINE {
                cursor.skip = true;
                start = bytes.len();
            }
            break;
        };
        let line = &bytes[start..start + length];
        if !cursor.skip && length <= MAX_LINE && PREFIXES.iter().any(|prefix| line.starts_with(prefix.as_bytes())) {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if let Ok(line) = std::str::from_utf8(line) {
                cursor.state.consume(line);
            }
        }
        cursor.skip = false;
        start += length + 1;
    }
    cursor.offset += start as u64;
    cursor
}

/// The runtime on disk, as the caller has read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalRuntime {
    pub version: Option<String>,
    /// Whether it differs from the package. Nothing when that was not checked.
    pub outdated: Option<bool>,
}

/// `manifest` is that of the package the runtime was compared with. The commit of the installed file is
/// never taken from another build.
pub fn snapshot(local: &LocalRuntime, manifest: Option<&Manifest>, cursor: Option<&Cursor>, partial: bool) -> RuntimeSnapshot {
    let same = manifest.filter(|manifest| local.outdated == Some(false) && manifest.version == local.version);
    let installed = local
        .version
        .as_deref()
        .and_then(|version| RuntimeBuild::new(version, same.map(|manifest| manifest.source_commit.as_str())));
    let state = cursor.map(|cursor| &cursor.state);
    let loaded = state.and_then(|state| state.loaded.clone());
    let comparison = match (&installed, &loaded) {
        (Some(installed), Some(loaded)) if installed.version != loaded.version => Comparison::VersionMismatch,
        (Some(installed), Some(loaded)) => match (&installed.build, &loaded.build) {
            (Some(left), Some(right)) if left == right => Comparison::Match,
            (Some(_), Some(_)) => Comparison::BuildMismatch,
            _ => Comparison::VersionOnly,
        },
        _ => Comparison::Unknown,
    };
    let mut result = RuntimeSnapshot { installed, loaded, comparison, partial, ..Default::default() };
    let Some(state) = state.filter(|state| state.loaded.is_some() && !partial) else { return result };
    result.hdr = state.hdr;
    // A half-written reload does not go with the summary before it.
    if state.next != Pending::default() {
        result.partial = true;
        return result;
    }
    result.scripts = state.scripts;
    if state.scripts.is_some() {
        result.reload_key = Some(state.reload_key.clone().unwrap_or_else(|| "f10".into()));
    }
    result.hud = state.hud.clone();
    if state.verified.is_some() || state.request.is_some() || state.sample.is_some() {
        result.uid = Some(UidReport {
            requested: state.request.map(|request| request & TARGET_MASK),
            verified: state.verified.map(|verified| verified.0),
            review: state.verified.map(|verified| verified.1),
            confirmed: state.sample.map(|sample| sample.confirmed),
            seen: state.sample.and_then(|sample| sample.seen),
            hidden_readback: state.sample.and_then(|sample| sample.hidden_readback),
            restored: state.sample.and_then(|sample| sample.restored),
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "EFMR ready 0.1.0.101 aaaaaaaaaaaa\r\n";
    const ASK: &str = "UID controls requested=7 hidden=7\r\n";
    const START: &str =
        "scripts=35 instructions=92 selectors=4 callbacks=3 compute_family=0 nativeEntries=17 fallbackPacks=2\r\n";
    const RELOAD: &str = "F10 reloaded 29 scripts nativeEntries=12 fallbackPacks=0\n";
    const CHECK: &str = "UID controls active confirmed=1 seen=7 hiddenReadback=7 restored=0\r\n";

    fn session() -> String {
        [HEAD, ASK, "UID scripts verified=2 unrecognised=1\r\n", START, CHECK].concat()
    }

    fn parse(text: &str) -> RuntimeSnapshot {
        let local = LocalRuntime { version: Some("0.1.0.101".into()), outdated: Some(false) };
        let manifest = Manifest { version: local.version.clone(), source_commit: "a".repeat(40), ..Default::default() };
        snapshot(&local, Some(&manifest), Some(&scan(text.as_bytes(), None)), false)
    }

    #[test]
    fn the_latest_load_is_compared_with_the_installed_build() {
        let result = parse(&session());
        assert_eq!(result.comparison, Comparison::Match);
        assert_eq!(result.scripts, Some(ScriptCounts { native_entries: 17, fallback_packs: 2 }));
        let uid = UidReport {
            requested: Some(7),
            verified: Some(2),
            review: Some(true),
            confirmed: Some(1),
            seen: Some(7),
            hidden_readback: Some(7),
            restored: Some(0),
        };
        assert_eq!(result.uid, Some(uid));
        assert_eq!(parse(&session().replace("aaaaaaaaaaaa", "bbbbbbbbbbbb")).comparison, Comparison::BuildMismatch);
        assert_eq!(parse(&session().replace("aaaaaaaaaaaa", "local")).comparison, Comparison::VersionOnly);
        let next = parse(&(session() + "EFMR ready 0.1.0.90 123456789abc\n" + ASK + START + "UID controls active confirmed=1\n"));
        assert_eq!((next.comparison, next.uid.unwrap().seen), (Comparison::VersionMismatch, None));
        assert_eq!(UidReport::targets(0b10010).collect::<Vec<_>>(), ["menu", "cardName"]);
    }

    #[test]
    fn a_reload_replaces_the_summary_and_drops_what_it_does_not_repeat() {
        let same = parse(&(session() + ASK + RELOAD));
        assert_eq!(same.scripts, Some(ScriptCounts { native_entries: 12, fallback_packs: 0 }));
        assert_eq!((same.uid.unwrap().seen, same.uid.unwrap().review), (Some(7), None));
        let show = session() + "UID controls requested=7 hidden=0\n" + RELOAD;
        assert_eq!(parse(&show).uid.unwrap().confirmed, None);
        let released = parse(&(session() + RELOAD + "UID controls off confirmed=0 seen=0 hiddenReadback=0 restored=5\n"));
        assert_eq!((released.uid.unwrap().restored, released.uid.unwrap().requested), (Some(5), None));
        assert!(parse(&(session() + ASK)).partial);
    }

    #[test]
    fn contradicting_and_unrelated_lines_change_nothing() {
        let expected = parse(&session());
        for line in [
            "UID controls active confirmed=9",
            "UID controls active confirmed=2 seen=1 hiddenReadback=0 restored=0",
            "UID controls active confirmed=0 seen=1 hiddenReadback=3 restored=1",
            "UID controls active confirmed=0 text",
            "text F10 reloaded 4 scripts nativeEntries=0 fallbackPacks=9",
            "scripts=5 dispatches=19 errors=0 text",
        ] {
            assert_eq!(parse(&format!("{}{line}\n", session())), expected, "{line}");
        }
        assert_eq!(parse(&format!("EFMR ready 0.1.0.111 text\n{START}")).loaded, None);
    }

    #[test]
    fn the_reload_key_changes_only_with_a_reload_that_succeeded() {
        let first = format!("{HEAD}HUD shortcut toggle key=prior\n{START}Reload shortcut key=numpad5\n");
        assert_eq!(parse(&first).reload_key.as_deref(), Some("numpad5"));
        assert_eq!(parse(&first).hud, Some(HudReport { state: "toggle".into(), key: "prior".into() }));
        let begin = "Control reload preparing scripts in background\n";
        assert_eq!(parse(&format!("{first}{begin}F10 kept current scripts\n")).reload_key.as_deref(), Some("numpad5"));
        let second = format!("{first}{begin}Reload shortcut key=r\n{RELOAD}");
        assert_eq!(parse(&second).reload_key.as_deref(), Some("r"));
        let back = format!("{second}F10 preparing scripts in background\n{RELOAD}");
        assert_eq!(parse(&back).reload_key.as_deref(), Some("f10"));
        assert_eq!(parse(&(first + "HUD opacity hidden\n")).hud.unwrap().state, "hidden");
    }

    #[test]
    fn hdr_is_reported_with_known_reasons_only() {
        let on = "HDR output on layer=interposer displayPeak=1015.5 windowsHdr=on game format=44 colorSpace=0\r\n";
        assert_eq!(parse(&(session() + on)).hdr, Some(HdrReport::On { peak: Some(1016), windows_hdr: true }));
        let unknown = on.replace("1015.5", "0 (default 1000)");
        assert_eq!(parse(&(session() + &unknown)).hdr, Some(HdrReport::On { peak: None, windows_hdr: true }));
        for (line, reason) in [
            ("HDR output off layer=device: display offers no A2B10G10R10/HDR10_ST2084\n", HdrOffReason::Display),
            ("HDR output off layer=device: C:\\private\\path\n", HdrOffReason::Other),
            ("HDR output failed layer=device (vkCreateImage). SDR for the rest of this session\n", HdrOffReason::Failed),
        ] {
            assert_eq!(parse(&(session() + on + line)).hdr, Some(HdrReport::Off { reason }));
        }
        assert_eq!(parse(&(session() + on + HEAD)).hdr, None);
    }
}
