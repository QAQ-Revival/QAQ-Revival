//! The settings of the games themselves that Mods depend on, set before a start with an importer. The values are the
//! ones the authors of the importers ask for; anything already right is left alone, and so is everything else.

use std::{fs, time::Duration};

use rusqlite::{Connection, OpenFlags, OptionalExtension as _};

use super::profiles::wuwa_root;
use crate::{
    games::{
        definitions::{GENSHIN_IMPACT, WUTHERING_WAVES, ZENLESS_ZONE_ZERO},
        wuwa::tuning::{BASE_FOV, FOV, IniFile, edit_ini, ini_value},
    },
    install::mi_forks,
    prelude::*,
    support::js,
    system::registry::{self, Hive, Key},
};

/// The code of the error when the game has not written its settings yet.
pub const START_ONCE: &str = "startOnce";
const UNKNOWN_FORMAT: &str = "unknownFormat";

/// Whether [`adjust`] has anything to do for a game.
pub fn adjusts(game_id: &str) -> bool {
    matches!(game_id, WUTHERING_WAVES | GENSHIN_IMPACT | ZENLESS_ZONE_ZERO)
}

/// `program` is the game's as configured.
pub fn adjust(game_id: &str, program: &Path) -> Result<()> {
    match game_id {
        WUTHERING_WAVES => adjust_wuthering_waves(program),
        GENSHIN_IMPACT => adjust_genshin(),
        ZENLESS_ZONE_ZERO => adjust_zenless(program),
        _ => Ok(()),
    }
}

/// Ray tracing does not work on Direct3D 11, and the wounded effect swaps the textures Mods replace after a few hits.
const WUWA_OFF: [&str; 4] = ["RayTracing", "RayTracedReflection", "RayTracedGI", "SkinDamageMode"];

fn adjust_wuthering_waves(program: &Path) -> Result<()> {
    let root = wuwa_root(program).with_context(|| t!("backend.importers.gameRequired"))?;
    // The game keeps its settings in SQLite. There is none before its first start.
    for entry in fs::read_dir(root.join(r"Client\Saved\LocalStorage")).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let number = name.strip_prefix("localstorage").and_then(|name| name.strip_suffix(".db"));
        if number.is_some_and(|number| number.bytes().all(|byte| byte.is_ascii_digit())) {
            switch_off(&entry.path()).with_context(|| entry.path().display().to_string())?;
        }
    }
    keep_mesh_distance(&root)
}

fn switch_off(file: &Path) -> Result<()> {
    const READ: &str = "SELECT value FROM LocalStorage WHERE key = ?";
    const WRITE: &str = "INSERT INTO LocalStorage(key, value) VALUES(?, '0') \
        ON CONFLICT(key) DO UPDATE SET value = excluded.value";
    let database = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    database.busy_timeout(Duration::from_secs(2))?;
    for key in WUWA_OFF {
        let value: Option<String> = database.query_row(READ, [key], |row| row.get(0)).optional()?;
        if value.as_deref() != Some("0") {
            database.execute(WRITE, [key])?;
        }
    }
    Ok(())
}

/// From this camera angle on, characters switch to a simplified mesh that Mods do not replace. The tuning page keeps
/// the wanted value in `UserEngine.ini`; the game reads it from `Engine.ini` on Direct3D 11.
fn keep_mesh_distance(root: &Path) -> Result<()> {
    let read = |file: &Path| IniFile::decode(fs::read(file).ok().as_deref());
    let file = root.join(r"Client\Saved\Config\WindowsNoEditor\Engine.ini");
    let engine = read(&file)?;
    let wanted = ini_value(&read(&root.join(r"Client\Config\UserEngine.ini"))?.text, FOV).unwrap_or(BASE_FOV);
    if ini_value(&engine.text, FOV) != Some(wanted) {
        let text = edit_ini(&engine.text, &[("ConsoleVariables", &[(FOV, Some(wanted))])]);
        mi_forks::write_atomic(&file, Some(&engine.encode(&text)))?;
    }
    Ok(())
}

const GENSHIN_KEYS: [&str; 2] = [r"SOFTWARE\miHoYo\Genshin Impact", r"SOFTWARE\miHoYo\原神"];
const GENSHIN_VALUE: &str = "GENERAL_DATA_h2389025596";
/// Draws characters on a target of another size, where Mods do not match.
const DYNAMIC_RESOLUTION: i64 = 21;

/// The game keeps its settings as JSON in the registry.
fn adjust_genshin() -> Result<()> {
    let read = |path: &&'static str| Some((*path, Key::open(Hive::CurrentUser, path)?.binary(GENSHIN_VALUE)?));
    let (path, bytes) = GENSHIN_KEYS.iter().find_map(read).ok_or_else(|| coded(START_ONCE, START_ONCE))?;
    match without_dynamic_resolution(&bytes)? {
        Some(next) => registry::write_binary(Hive::CurrentUser, path, GENSHIN_VALUE, &next),
        None => Ok(()),
    }
}

/// The settings with dynamic character resolution off, nothing when it is off already. Two of the values are JSON
/// again. Bytes above 0x7f are kept as they are.
fn without_dynamic_resolution(bytes: &[u8]) -> Result<Option<Vec<u8>>> {
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
    let text: String = bytes[..end].iter().map(|byte| char::from(*byte)).collect();
    let mut settings: Map<String, Value> = serde_json::from_str(&text)?;
    let inner = |name: &str| -> Result<Value> {
        Ok(serde_json::from_str(settings.get(name).and_then(Value::as_str).unwrap_or_default())?)
    };
    let (mut graphics, mut performance) = (inner("graphicsData")?, inner("globalPerfData")?);
    let mut changed = false;

    let grades = graphics.get_mut("customVolatileGrades").and_then(Value::as_array_mut);
    let grades = grades.ok_or_else(|| coded(UNKNOWN_FORMAT, "customVolatileGrades"))?;
    match grades.iter_mut().find(|entry| entry["key"] == DYNAMIC_RESOLUTION) {
        Some(grade) if grade["value"] == 2 => {
            grade["value"] = 1.into();
            changed = true;
        }
        Some(_) => {}
        None => {
            grades.push(json!({ "key": DYNAMIC_RESOLUTION, "value": 1 }));
            changed = true;
        }
    }
    let items = performance.get_mut("saveItems").and_then(Value::as_array_mut);
    let items = items.ok_or_else(|| coded(UNKNOWN_FORMAT, "saveItems"))?;
    match items.iter_mut().find(|entry| entry["entryType"] == DYNAMIC_RESOLUTION) {
        Some(item) if item["index"] == 1 => {
            item["index"] = 0.into();
            item["itemVersion"] = "OSRELWin5.0.0".into();
            changed = true;
        }
        Some(_) => {}
        None => {
            items.push(json!({ "entryType": DYNAMIC_RESOLUTION, "index": 0, "itemVersion": "OSRELWin5.0.0" }));
            changed = true;
        }
    }
    if !changed {
        return Ok(None);
    }
    settings.insert("graphicsData".into(), js::stringify(&graphics).into());
    settings.insert("globalPerfData".into(), js::stringify(&performance).into());
    let mut output: Vec<u8> = js::stringify(&settings).chars().map(|letter| u32::from(letter) as u8).collect();
    output.push(0);
    Ok(Some(output))
}

/// Zenless Zone Zero keeps its settings as JSON in one .NET string, scrambled with a fixed word. A character that
/// lands on certain letters of the word is spread over two bytes.
mod zenless {
    use super::*;

    const HEAD: [u8; 22] = [0, 1, 0, 0, 0, 255, 255, 255, 255, 1, 0, 0, 0, 0, 0, 0, 0, 6, 1, 0, 0, 0];
    const END: u8 = 0x0b;
    const WORD: [u8; 29] = [
        0x55, 0x6e, 0xd1, 0x96, 0x74, 0xd1, 0x83, 0xce, 0x95, 0x6e, 0x67, 0x69, 0x6e, 0xd0, 0xb5, 0x2e, 0x47, 0xd0,
        0xb0, 0x6d, 0x65, 0xce, 0x9f, 0x62, 0x6a, 0x65, 0xd1, 0x81, 0x74,
    ];

    fn unknown() -> Error {
        coded(UNKNOWN_FORMAT, UNKNOWN_FORMAT)
    }

    fn letter(index: usize) -> u8 {
        WORD[index % WORD.len()]
    }

    fn is_spread(index: usize) -> bool {
        letter(index) & 0xc0 == 0xc0
    }

    pub fn decode(bytes: &[u8]) -> Result<String> {
        let mut rest = bytes.strip_prefix(&HEAD).ok_or_else(unknown)?;
        let mut length = 0_usize;
        // Seven bits to a byte, the lowest first.
        for shift in (0..=28).step_by(7) {
            let (byte, after) = rest.split_first().ok_or_else(unknown)?;
            rest = after;
            length |= usize::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                break;
            }
            ensure!(shift < 28, unknown());
        }
        let contents = rest.strip_suffix(&[END]).filter(|contents| contents.len() == length).ok_or_else(unknown)?;
        let mut text = String::with_capacity(length);
        let mut high = 0;
        for (index, byte) in contents.iter().enumerate() {
            let value = byte ^ letter(index);
            if is_spread(index) {
                high = if value == 0 { 0 } else { 0x40 };
            } else {
                text.push(char::from(value.wrapping_add(high)));
                high = 0;
            }
        }
        Ok(text)
    }

    pub fn encode(text: &str) -> Result<Vec<u8>> {
        let mut contents: Vec<u8> = Vec::with_capacity(text.len() * 2);
        for character in text.chars() {
            ensure!(character.is_ascii(), unknown());
            let mut code = character as u8;
            if is_spread(contents.len()) {
                let high = u8::from(code > 0x40);
                contents.push(high ^ letter(contents.len()));
                code -= high * 0x40;
            }
            contents.push(code ^ letter(contents.len()));
        }
        let mut output = HEAD.to_vec();
        let mut rest = contents.len();
        while rest > 0x7f {
            output.push((rest & 0x7f) as u8 | 0x80);
            rest >>= 7;
        }
        output.push(rest as u8);
        output.extend(contents);
        output.push(END);
        Ok(output)
    }

    /// JSON in the game's own layout: Windows line ends, four spaces, and each colon after the longest key so far.
    pub fn layout(value: &Value, level: usize) -> String {
        let block = |open: char, close: char, lines: Vec<String>| {
            let end = if lines.is_empty() { "" } else { "\r\n" };
            format!("{open}\r\n{}{end}{}{close}", lines.join(",\r\n"), "    ".repeat(level - 1))
        };
        let indent = "    ".repeat(level);
        match value {
            Value::Array(items) => {
                let lines = items.iter().map(|item| format!("{indent}{}", layout(item, level + 1)));
                block('[', ']', lines.collect())
            }
            Value::Object(fields) => {
                let mut longest = 0;
                let mut lines = Vec::with_capacity(fields.len());
                for (key, item) in fields {
                    longest = longest.max(key.len());
                    let gap = " ".repeat(longest - key.len() + 1);
                    lines.push(format!("{indent}\"{key}\"{gap}: {}", layout(item, level + 1)));
                }
                block('{', '}', lines)
            }
            Value::String(text) => format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")),
            Value::Number(number) => match number.as_i64() {
                Some(number) => number.to_string(),
                None => js::number(number.as_f64().unwrap_or_default()),
            },
            other => other.to_string(),
        }
    }
}

/// Image Quality "Custom", High-Precision Character Animation off, Character Quality "High".
const ZENLESS: [(&str, i64); 3] = [("3", 3), ("13162", 0), ("99", 1)];

fn adjust_zenless(program: &Path) -> Result<()> {
    let folder = program.parent().unwrap_or(program);
    let file = folder.join(r"ZenlessZoneZero_Data\Persistent\LocalStorage\GENERAL_DATA.bin");
    if !file.exists() {
        return Err(coded(START_ONCE, START_ONCE));
    }
    let text = zenless::decode(&fs::read(&file)?)?;
    let mut settings: Map<String, Value> = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
    let map = settings.entry("SystemSettingDataMap").or_insert_with(|| json!({}));
    let map = map.as_object_mut().ok_or_else(|| coded(UNKNOWN_FORMAT, "SystemSettingDataMap"))?;
    let mut changed = false;
    for (id, wanted) in ZENLESS {
        let fresh = || json!({ "$Type": "MoleMole.SystemSettingLocalData", "Version": 0 });
        let entry = map.entry(id).or_insert_with(fresh);
        if entry["Data"] != wanted {
            entry["Data"] = wanted.into();
            changed = true;
        }
    }
    if changed {
        let text = format!("\r\n{}", zenless::layout(&Value::Object(settings), 1));
        mi_forks::write_atomic(&file, Some(&zenless::encode(&text)?))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::test_files::write;
    use std::collections::BTreeMap;

    #[test]
    fn wuthering_waves_gets_its_ray_tracing_off_and_keeps_the_mesh_distance_of_the_tuning_page() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let program = write(root, "Wuthering Waves.exe", "");
        write(root, "Client/Config/UserEngine.ini", format!("[ConsoleVariables]\r\n{FOV}=384\r\n"));
        let engine = write(root, "Client/Saved/Config/WindowsNoEditor/Engine.ini", "[Core.System]\r\nPaths=a\r\n");
        let file = write(root, "Client/Saved/LocalStorage/LocalStorage.db", "");
        let database = Connection::open(&file).unwrap();
        let table = "CREATE TABLE LocalStorage(key text primary key not null, value text not null);
            INSERT INTO LocalStorage VALUES('RayTracing','1'),('ImageDetail','2')";
        database.execute_batch(table).unwrap();
        adjust(WUTHERING_WAVES, &program).unwrap();
        let mut statement = database.prepare("SELECT key, value FROM LocalStorage").unwrap();
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
        let values: BTreeMap<String, String> = rows.map(|row| row.unwrap()).collect();
        let expected = WUWA_OFF.map(|key| (key, "0")).into_iter().chain([("ImageDetail", "2")]);
        assert_eq!(values, expected.map(|(key, value)| (key.into(), value.into())).collect());
        let text = fs::read_to_string(&engine).unwrap();
        assert!(text.starts_with("[Core.System]\r\nPaths=a\r\n"));
        assert!(text.contains(&format!("[ConsoleVariables]\r\n{FOV}=384")));
        let time = fs::metadata(&engine).unwrap().modified().unwrap();
        adjust(WUTHERING_WAVES, &program).unwrap();
        assert_eq!(fs::metadata(&engine).unwrap().modified().unwrap(), time, "a value that is right is left alone");
    }

    #[test]
    fn zenless_settings_are_read_and_written_in_the_games_own_format() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("ZenlessZoneZero.exe");
        assert_eq!(error_code(&adjust(ZENLESS_ZONE_ZERO, &program).unwrap_err()), Some(START_ONCE));
        let before = json!({ "$Type": "MoleMole.GeneralLocalDataItem", "list": [1, "@A~\\\""], "SystemSettingDataMap":
            { "3": { "$Type": "t", "Version": 4, "Data": 1 }, "7": { "Data": 9 } } });
        let bytes = zenless::encode(&format!("\r\n{}", zenless::layout(&before, 1))).unwrap();
        let file = write(folder.path(), "ZenlessZoneZero_Data/Persistent/LocalStorage/GENERAL_DATA.bin", bytes);
        adjust(ZENLESS_ZONE_ZERO, &program).unwrap();
        let after: Value = serde_json::from_str(&zenless::decode(&fs::read(&file).unwrap()).unwrap()).unwrap();
        assert_eq!(after["list"], before["list"]);
        let map = &after["SystemSettingDataMap"];
        assert_eq!(map["3"], json!({ "$Type": "t", "Version": 4, "Data": 3 }));
        assert_eq!([&map["7"]["Data"], &map["99"]["Data"], &map["13162"]["Data"]], [&json!(9), &json!(1), &json!(0)]);

        // As the XXMI Launcher's own code writes it.
        let known = "0001000000ffffffff01000000000000000601000000645864d0ad79d189ceb54e47494cd1bb4f2ad1954f45cea542483fd1c14d7742d19b7ed1a3ceb54e474b2fd0970e67d0904d5fcebf39676fd1a154754ed1b654d1a3ceb55f4b6464d0950e67d0904d45cebf421e17d0b4115864d1b654d1a3ceb5336a63130b";
        let text = format!("\r\n{}", zenless::layout(&json!({ "Name": "Z@9", "A": [1, true] }), 1));
        let written = zenless::encode(&text).unwrap();
        assert_eq!(crate::support::hash::hex(&written), known);
        assert_eq!(zenless::decode(&written).unwrap(), text);
        assert!(zenless::decode(&written[..30]).is_err());
    }

    #[test]
    fn genshins_character_resolution_is_fixed_without_touching_anything_else() {
        let graphics = json!({ "customVolatileGrades": [{ "key": 21, "value": 2 }, { "key": 1, "value": 5 }] });
        let performance = "{\"saveItems\":[]}";
        let settings = json!({ "other": "é", "graphicsData": graphics.to_string(), "globalPerfData": performance });
        let mut bytes: Vec<u8> = settings.to_string().chars().map(|letter| letter as u8).collect();
        bytes.push(0);
        let next = without_dynamic_resolution(&bytes).unwrap().unwrap();
        assert_eq!(next.last(), Some(&0));
        assert!(next.contains(&0xe9), "bytes above ASCII stay as they are");
        let text: String = next[..next.len() - 1].iter().map(|byte| char::from(*byte)).collect();
        let after: Value = serde_json::from_str(&text).unwrap();
        let inner = |name: &str| serde_json::from_str::<Value>(after[name].as_str().unwrap()).unwrap();
        let grades = json!([{ "key": 21, "value": 1 }, { "key": 1, "value": 5 }]);
        assert_eq!(inner("graphicsData")["customVolatileGrades"], grades);
        let items = json!([{ "entryType": 21, "index": 0, "itemVersion": "OSRELWin5.0.0" }]);
        assert_eq!(inner("globalPerfData")["saveItems"], items);
        assert_eq!(without_dynamic_resolution(&next).unwrap(), None, "settings that are right are not written");
    }
}
