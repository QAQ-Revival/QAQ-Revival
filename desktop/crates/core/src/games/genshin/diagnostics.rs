//! A look at the game, its importer and their last log. Nothing is changed.

use std::{
    fs::{self, File},
    io::{Read as _, Seek as _, SeekFrom},
    sync::LazyLock,
    time::UNIX_EPOCH,
};

use chrono::{DateTime, SecondsFormat, Utc};
use regex::Regex;

use super::GAME_ID;
use crate::{prelude::*, support::hash::sha256, system::windows::parse_launch_args};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckLevel {
    Ok,
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub id: String,
    pub title: String,
    pub level: CheckLevel,
    pub message: String,
    /// What was looked at. Left out of exported reports.
    #[serde(skip_serializing, default)]
    pub path: Option<PathBuf>,
}

/// A known problem found in a log, with how many lines name it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogHint {
    pub id: String,
    pub title: String,
    pub advice: String,
    pub count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogReport {
    pub name: String,
    pub modified_at: String,
    /// Only the end of a long log was read.
    pub tail_only: bool,
    pub hints: Vec<LogHint>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckSummary {
    pub errors: usize,
    pub warnings: usize,
    pub passed: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckReport {
    pub checked_at: String,
    /// Changes when anything that was checked does.
    pub revision: String,
    /// Whether every start checks first.
    pub preflight_enabled: bool,
    pub launch_args: String,
    pub checks: Vec<Check>,
    pub logs: Vec<LogReport>,
    pub summary: CheckSummary,
    /// What to tell the user after a change.
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeInfo {
    /// A complete program or library for x64 Windows.
    pub valid: bool,
    /// For the user, whether valid or not.
    pub reason: String,
}

/// Reads the headers of a program and checks that all of its sections are there.
pub fn pe_info(file: &Path) -> PeInfo {
    let (valid, reason) = match pe_state(file) {
        Ok(state) => (state == "validX64Program", state),
        Err(_) => (false, "fileUnreadable"),
    };
    PeInfo { valid, reason: t!(format!("backend.genshinDiagnostics.{reason}")) }
}

/// Whether a file is a complete program or library for x64 Windows.
pub fn is_x64_program(file: &Path) -> bool {
    pe_state(file).is_ok_and(|state| state == "validX64Program")
}

/// The name of the text that describes the file.
fn pe_state(file: &Path) -> std::io::Result<&'static str> {
    let data = fs::metadata(file)?;
    let size = data.len();
    if !data.is_file() || size < 64 {
        return Ok("programMissing");
    }
    let mut file = File::open(file)?;
    let mut read = |offset: u64, length: usize| -> std::io::Result<Vec<u8>> {
        let mut bytes = vec![0; length];
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut bytes)?;
        Ok(bytes)
    };
    let word = |bytes: &[u8], at: usize| u64::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]));
    let long = |bytes: &[u8], at: usize| word(bytes, at) | word(bytes, at + 2) << 16;
    let dos = read(0, 64)?;
    let offset = long(&dos, 60);
    if !dos.starts_with(b"MZ") || offset > size - 24 {
        return Ok("invalidProgramHeader");
    }
    let header = read(offset, 24)?;
    let (sections, optional) = (word(&header, 6), word(&header, 20));
    let table = offset + 24 + optional;
    if !header.starts_with(b"PE\0\0")
        || !(1..=96).contains(&sections)
        || !(2..=4096).contains(&optional)
        || table + sections * 40 > size
    {
        return Ok("programIncomplete");
    }
    let x64 = word(&header, 4) == 0x8664 && word(&read(offset + 24, 2)?, 0) == 0x20b;
    let table = read(table, sections as usize * 40)?;
    if table.chunks_exact(40).any(|section| long(section, 20) + long(section, 16) > size) {
        return Ok("programDataTruncated");
    }
    Ok(if x64 { "validX64Program" } else { "architectureMismatch" })
}

/// Whether two paths lead to the same file, through links as well.
pub fn same_path(left: &Path, right: &Path) -> bool {
    let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| paths::resolve(path));
    let key = |path: PathBuf| {
        let text = path.to_string_lossy().to_lowercase();
        text.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(text)
    };
    let empty = left.as_os_str().is_empty() || right.as_os_str().is_empty();
    !empty && key(real(left)) == key(real(right))
}

/// Known problems in the end of a log. With `scoped` every line belongs to the game; otherwise only
/// lines that name it count. Nothing when the log cannot be read.
pub fn read_log_hints(file: &Path, scoped: bool) -> Option<LogReport> {
    const TAIL: u64 = 256 * 1024;
    /// The end of the text's name and what a line of that kind has.
    static RULES: LazyLock<[(&str, &str, Regex); 4]> = LazyLock::new(|| {
        let rule = |id, text, pattern: &str| (id, text, Regex::new(&format!("(?i){pattern}")).unwrap());
        [
            rule("game-code", "gameError", r"(?-u:\b)(?:10612(?:[-\s]+4001)?|15[-\s]+4001)(?-u:\b)"),
            rule("missing-file", "missingPath", "not found|no such file|file.*missing|找不到|不存在"),
            rule("access", "permission", "access.*denied|permission.*denied|拒绝访问|权限不足"),
            rule(
                "library",
                "component",
                "(?:failed|error|无法|失败).*(?:dll|library|component)|(?:dll|library).*(?:failed|error|失败)",
            ),
        ]
    });
    static OWN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)GIMI|GenshinImpact|YuanShen|原神|10612|15[-\s]*4001").unwrap());
    let data = fs::metadata(file).ok().filter(fs::Metadata::is_file)?;
    let start = data.len().saturating_sub(TAIL);
    let mut source = File::open(file).ok()?;
    source.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    source.take(TAIL).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let mut hints: Vec<LogHint> = Vec::new();
    // The first line of a tail is cut off.
    for line in text.lines().skip(usize::from(start > 0)).filter(|line| scoped || OWN.is_match(line)) {
        for (id, name, _) in RULES.iter().filter(|(_, _, pattern)| pattern.is_match(line)) {
            match hints.iter_mut().find(|hint| hint.id == *id) {
                Some(hint) => hint.count += 1,
                None => hints.push(LogHint {
                    id: id.to_string(),
                    title: t!(format!("backend.genshinDiagnostics.{name}LogTitle")),
                    advice: t!(format!("backend.genshinDiagnostics.{name}LogAdvice")),
                    count: 1,
                }),
            }
        }
    }
    Some(LogReport {
        name: file.file_name()?.to_string_lossy().into_owned(),
        modified_at: DateTime::<Utc>::from(data.modified().ok()?).to_rfc3339_opts(SecondsFormat::Millis, true),
        tail_only: start > 0,
        hints,
    })
}

/// A configured path, nothing unless it is absolute.
fn absolute(game: &GameConfig, name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(game.text(name));
    path.is_absolute().then(|| paths::resolve(path))
}

/// Whether a path names one of the game's programs.
pub(super) fn is_game_program(file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default();
    super::catalog::EXECUTABLES.iter().any(|program| name.eq_ignore_ascii_case(program))
}

/// The importer's folder, when the Mods folder is one called `Mods`.
pub(super) fn importer_folder(mods: &Path) -> Option<&Path> {
    if mods.file_name()?.eq_ignore_ascii_case("mods") { mods.parent() } else { None }
}

#[derive(Default)]
struct Checks {
    list: Vec<Check>,
    /// Size and time of everything looked at.
    stamps: Vec<(PathBuf, Option<(u64, u128)>)>,
}

impl Checks {
    fn add(&mut self, id: impl Into<String>, title: impl Into<String>, level: CheckLevel, message: impl Into<String>, path: Option<&Path>) {
        self.list.push(Check {
            id: id.into(),
            title: title.into(),
            level,
            message: message.into(),
            path: path.map(Path::to_path_buf),
        });
    }
    fn stamp(&mut self, file: &Path) {
        let stamp = fs::metadata(file).ok().map(|data| {
            let modified = data.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok());
            (data.len(), modified.map_or(0, |time| time.as_nanos()))
        });
        self.stamps.push((file.to_path_buf(), stamp));
    }
    fn count(&self, level: CheckLevel) -> usize {
        self.list.iter().filter(|check| check.level == level).count()
    }
}

/// Checks a game's configuration.
pub fn check(game: &GameConfig, include_logs: bool) -> Result<CheckReport> {
    use CheckLevel::{Error, Info, Ok as Passed, Warning};
    macro_rules! text {
        ($name:literal) => {
            t!(concat!("backend.genshinDiagnostics.", $name))
        };
    }
    static OTHER_API: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("(?i)^(?:-force-d3d12|-dx12|--dx12|-d3d12|-vulkan|-force-vulkan)$").unwrap());
    ensure!(game.id() == GAME_ID, text!("genshinOnly"));
    let launch_args = game.text("launchArgs");
    let (program, mods) = (absolute(game, "gamePath"), absolute(game, "modFolderPath"));
    let mut checks = Checks::default();

    let info = program.as_deref().filter(|file| is_game_program(file)).map(pe_info).filter(|info| info.valid);
    let (level, message) = match &info {
        Some(info) => (Passed, info.reason.clone()),
        None => (Error, text!("gameExecutableAdvice")),
    };
    checks.add("game", text!("gameExecutableTitle"), level, message, program.as_deref());

    let importer = mods.as_deref().filter(|mods| mods.is_dir()).and_then(importer_folder);
    let (level, message) = match importer {
        Some(_) => (Passed, text!("modsDirectoryExists")),
        None => (Error, text!("modsDirectoryAdvice")),
    };
    checks.add("mods", text!("modsDirectoryTitle"), level, message, mods.as_deref());

    if let Some(root) = importer {
        for (id, title, relative) in
            [("ini", text!("mainConfig"), "d3dx.ini"), ("core", text!("coreConfig"), r"Core\GIMI\main.ini")]
        {
            let file = root.join(relative);
            let present = small_file(&file, 2 * 1024 * 1024).is_ok_and(|contents| !contents.is_empty());
            checks.stamp(&file);
            let (level, message) =
                if present { (Passed, text!("configReadable")) } else { (Error, text!("componentMissing")) };
            checks.add(id, title, level, message, Some(&file));
        }
        let library = root.join("d3d11.dll");
        let info = pe_info(&library);
        checks.stamp(&library);
        let (level, message) = if info.valid {
            (Passed, text!("graphicsComponentValid"))
        } else {
            (Error, info.reason + &text!("graphicsComponentAdvice"))
        };
        checks.add("dll", text!("graphicsComponentTitle"), level, message, Some(&library));
    } else {
        checks.add("gimi", text!("gimiDirectoryTitle"), Error, text!("gimiDirectoryMissing"), None);
    }

    if parse_launch_args(&launch_args).iter().any(|word| OTHER_API.is_match(word)) {
        checks.add("graphics-args", text!("graphicsApiTitle"), Warning, text!("graphicsApiAdvice"), None);
    }
    if let Some(folder) = program.as_deref().filter(|_| info.is_some()).and_then(Path::parent) {
        for name in ["d3d11.dll", "dxgi.dll", "dinput8.dll"] {
            let file = folder.join(name);
            if file.exists() {
                let title = text!("extraComponentTitlePrefix") + name;
                checks.add(format!("extra-{name}"), title, Warning, text!("extraComponentAdvice"), Some(&file));
            }
        }
    }
    if !game.flag("adjustGameSettings", true) {
        checks.add("graphics-config", text!("gameGraphicsTitle"), Info, text!("dynamicResolutionAdvice"), None);
    }
    for file in [&program, &mods].into_iter().flatten() {
        checks.stamp(file);
    }
    let revision = sha256(format!("{program:?}{mods:?}{launch_args:?}{:?}", checks.stamps));
    let log = importer.filter(|_| include_logs).and_then(|root| read_log_hints(&root.join("d3d11_log.txt"), true));
    let summary = CheckSummary {
        errors: checks.count(Error),
        warnings: checks.count(Warning),
        passed: checks.count(Passed),
    };
    Ok(CheckReport {
        checked_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        revision,
        preflight_enabled: game.flag("genshinPreflightEnabled", false),
        launch_args,
        checks: checks.list,
        logs: log.into_iter().collect(),
        summary,
        message: None,
    })
}

/// A file's contents, unless it is larger than `limit` or no file at all.
pub(super) fn small_file(file: &Path, limit: u64) -> Result<Vec<u8>> {
    let data = fs::metadata(file)?;
    ensure!(data.is_file() && data.len() <= limit, t!("backend.genshinAnticrash.unsupportedFile"));
    Ok(fs::read(file)?)
}

/// The report without paths, as it is saved for others.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportedReport<'a> {
    schema_version: u32,
    game: &'a str,
    checked_at: &'a str,
    summary: CheckSummary,
    checks: &'a [Check],
    logs: &'a [LogReport],
    scope: &'a str,
}

pub fn export(report: &CheckReport) -> Result<String> {
    let exported = ExportedReport {
        schema_version: 1,
        game: GAME_ID,
        checked_at: &report.checked_at,
        summary: report.summary,
        checks: &report.checks,
        logs: &report.logs,
        scope: "Local path, file structure and configuration checks only. No raw logs, account details or absolute paths are included.",
    };
    Ok(serde_json::to_string_pretty(&exported)? + "\n")
}

#[cfg(test)]
pub(in crate::games) mod tests {
    use super::*;

    /// The smallest library [`pe_info`] accepts, with `mark` behind it.
    pub fn library(mark: &str) -> Vec<u8> {
        let mut bytes = vec![0; 1024];
        let mut put = |at: usize, value: &[u8]| bytes[at..at + value.len()].copy_from_slice(value);
        put(0, b"MZ");
        put(60, &128_u32.to_le_bytes());
        put(128, b"PE\0\0");
        put(132, &0x8664_u16.to_le_bytes());
        put(134, &1_u16.to_le_bytes());
        put(148, &240_u16.to_le_bytes());
        put(152, &0x20b_u16.to_le_bytes());
        put(392, b".text");
        put(408, &512_u32.to_le_bytes());
        put(412, &512_u32.to_le_bytes());
        bytes.extend(mark.as_bytes());
        bytes
    }

    pub fn game(folder: &Path) -> GameConfig {
        let game = json!({ "id": GAME_ID, "gamePath": folder.join(r"GI\YuanShen.exe"),
            "modFolderPath": folder.join(r"GI-GIMI\Mods") });
        serde_json::from_value(game).map(GameConfig).unwrap()
    }

    fn levels(report: &CheckReport) -> Vec<(&str, CheckLevel)> {
        report.checks.iter().map(|check| (check.id.as_str(), check.level)).collect()
    }

    #[test]
    fn a_whole_installation_passes_and_a_report_names_no_paths() {
        let folder = tempfile::tempdir().unwrap();
        let mut game = game(folder.path());
        assert_eq!(check(&game, true).unwrap().summary.errors, 3);
        let importer = folder.path().join("GI-GIMI");
        fs::create_dir_all(importer.join("Core/GIMI")).unwrap();
        fs::create_dir_all(importer.join("Mods")).unwrap();
        fs::create_dir_all(folder.path().join("GI")).unwrap();
        fs::write(folder.path().join("GI/YuanShen.exe"), library("")).unwrap();
        fs::write(importer.join("d3dx.ini"), "x").unwrap();
        fs::write(importer.join("d3d11.dll"), library("")).unwrap();
        fs::write(importer.join("d3d11_log.txt"), "ignored\n10612-4001\nerror 10612\nfailed to load a dll\n106120").unwrap();
        let report = check(&game, true).unwrap();
        assert_eq!(levels(&report).iter().filter(|(_, level)| *level == CheckLevel::Error).count(), 1);
        fs::write(importer.join("Core/GIMI/main.ini"), "x").unwrap();
        fs::write(folder.path().join("GI/dxgi.dll"), "x").unwrap();
        game.set("launchArgs", "-DX12 -window");
        game.set("adjustGameSettings", false);
        let next = check(&game, true).unwrap();
        assert_ne!(next.revision, report.revision);
        let ids = levels(&next);
        assert_eq!(ids.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["game", "mods", "ini", "core", "dll", "graphics-args", "extra-dxgi.dll", "graphics-config"]);
        assert_eq!(next.summary, CheckSummary { errors: 0, warnings: 2, passed: 5 });
        let hints: Vec<_> = next.logs[0].hints.iter().map(|hint| (hint.id.as_str(), hint.count)).collect();
        assert_eq!(hints, [("game-code", 2), ("library", 1)]);
        let exported = export(&next).unwrap();
        assert!(!exported.contains("GI-GIMI") && exported.contains("\"id\": \"extra-dxgi.dll\""));
        assert!(check(&game, false).unwrap().logs.is_empty());
        game.set("id", "zzz");
        assert!(check(&game, false).is_err());
    }

    #[test]
    fn a_shared_log_counts_only_lines_that_name_the_game() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("log.txt");
        fs::write(&file, "StarRail: file missing\nGIMI: file missing\n错误10612\n").unwrap();
        let ids = |scoped| read_log_hints(&file, scoped).unwrap().hints.iter().map(|hint| hint.count).collect::<Vec<_>>();
        assert_eq!(ids(false), [1, 1]);
        assert_eq!(ids(true), [2, 1]);
        fs::write(&file, format!("GIMI file missing{}\nlast", "x".repeat(300 * 1024))).unwrap();
        let report = read_log_hints(&file, true).unwrap();
        assert!(report.tail_only && report.hints.is_empty());
    }

    #[test]
    fn broken_programs_are_told_apart() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("x.dll");
        let state = |bytes: &[u8]| {
            fs::write(&file, bytes).unwrap();
            pe_state(&file).unwrap()
        };
        let whole = library("");
        assert_eq!(state(&whole), "validX64Program");
        assert_eq!(state(&whole[..900]), "programDataTruncated");
        assert_eq!(state(&whole[..300]), "programIncomplete");
        assert_eq!(state(b"MZ"), "programMissing");
        assert_eq!(state(&[0; 100]), "invalidProgramHeader");
        let mut other = whole.clone();
        other[132] = 0x4c;
        assert_eq!(state(&other), "architectureMismatch");
        assert!(!pe_info(&folder.path().join("none")).valid);
        assert!(same_path(folder.path(), &folder.path().join("..").join(folder.path().file_name().unwrap())));
    }
}
