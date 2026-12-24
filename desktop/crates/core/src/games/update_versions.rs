//! The version of a game's client: the installed one from its files, the published one from its launcher's server.

use std::{cmp::Ordering, collections::BTreeSet, fs, sync::LazyLock, time::Duration};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use regex::Regex;

use super::updates::{ClientRegion, ClientState, ClientVersion};
use crate::{net, prelude::*, support::hash::md5};

/// Where the version of a game is asked for. Nothing else may be read from the answer.
pub type Ask<'a> = &'a (dyn Fn(&str, Option<&Value>) -> Result<Value> + Sync);

const TIMEOUT: Duration = Duration::from_secs(15);
const ANSWER_LIMIT: u64 = 2 << 20;
const TEXT_LIMIT: u64 = 1 << 20;
const ASSET_LIMIT: u64 = 16 << 20;

/// A release version: two to six numbers with dots. Anything else is no version.
pub fn version(text: &str) -> Option<&str> {
    let parts = text.split('.').count();
    let numbers = text.split('.').all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    (numbers && (2..=6).contains(&parts) && text.len() < 64).then_some(text)
}

/// Compares two release versions number by number. Nothing when one of them is none.
pub fn compare(left: &str, right: &str) -> Option<Ordering> {
    let numbers = |text: &str| -> Option<Vec<u64>> { version(text)?.split('.').map(|part| part.parse().ok()).collect() };
    let (mut left, mut right) = (numbers(left)?, numbers(right)?);
    let length = left.len().max(right.len());
    left.resize(length, 0);
    right.resize(length, 0);
    Some(left.cmp(&right))
}

/// The files a game's version is read from.
#[derive(Clone, Debug, Default)]
pub struct ClientFiles {
    pub game_id: String,
    pub game_path: String,
    pub official_launcher_path: String,
}

/// What the files on disk say. Its JSON is part of the fingerprint of an installation, so the fields keep their order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalClient {
    id: &'static str,
    pub installed: String,
    #[serde(serialize_with = "region_text")]
    pub region: Option<ClientRegion>,
    /// The digest of the installation's own list of files.
    pub manifest_hash: String,
    pub state: ClientState,
    /// The address its launcher asks, for launchers that say so in their files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The version of the program, for an installation that does not name the one of its launcher.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_version: Option<String>,
}

fn region_text<S: serde::Serializer>(region: &Option<ClientRegion>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(region.map_or("", ClientRegion::key))
}

impl LocalClient {
    fn new(state: ClientState) -> Self {
        Self {
            id: "client",
            installed: String::new(),
            region: None,
            manifest_hash: String::new(),
            state,
            source: None,
            client_version: None,
        }
    }

    /// It as a page shows it before a check.
    pub fn unchecked(&self) -> ClientVersion {
        let state = if self.state == ClientState::Unknown { ClientState::Unchecked } else { self.state };
        ClientVersion { installed: self.installed.clone(), region: self.region, state, ..Default::default() }
    }
}

/// The ids HoYoPlay gives a game: mainland and global.
fn hoyo(game_id: &str) -> Option<(&'static str, &'static str)> {
    match game_id {
        "genshin-impact" => Some(("1Z8W5NHUQb", "gopR6Cufr3")),
        "honkai-star-rail" => Some(("64kMb5iAWu", "4ziysqXOQ8")),
        "zzz" => Some(("x6znKlJ0xK", "U5hbdsT9W7")),
        _ => None,
    }
}

fn read(file: &Path, limit: u64) -> Option<Vec<u8>> {
    let data = fs::metadata(file).ok()?;
    if data.is_file() && data.len() <= limit { fs::read(file).ok() } else { None }
}

fn read_text(file: &Path) -> String {
    read(file, TEXT_LIMIT).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
}

fn read_json(file: &Path) -> Value {
    serde_json::from_str(read_text(file).trim_start_matches('\u{feff}')).unwrap_or_default()
}

/// The text of a file that holds only text. An encrypted one gives nothing.
fn plain_text(file: &Path) -> String {
    let bytes = read(file, TEXT_LIMIT).unwrap_or_default();
    if bytes.iter().any(|byte| matches!(byte, 0..=8 | 11 | 12 | 14..=31 | 127)) {
        return String::new();
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A value of an INI file, whatever its section.
fn ini<'a>(text: &'a str, name: &str) -> &'a str {
    let value = text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        key.trim().eq_ignore_ascii_case(name).then_some(value)
    });
    value.unwrap_or_default().split(';').next().unwrap_or_default().trim()
}

fn text_of<'a>(value: &'a Value, path: &str) -> &'a str {
    value.pointer(path).and_then(Value::as_str).unwrap_or_default()
}

fn id_of(value: &Value) -> String {
    value.as_str().map(str::to_owned).unwrap_or_else(|| value.to_string())
}

/// The folder of a file and up to five above it, without the root of the drive.
fn folders(file: &Path) -> Vec<PathBuf> {
    let folders = file.ancestors().skip(1).take(6);
    folders.filter(|folder| folder.parent().is_some()).map(Path::to_path_buf).collect()
}

mod unity {
    //! As much of Unity's serialized files as it takes to find a version in them.

    /// The bytes of one object. Numbers are read in the order the file was written in.
    pub struct Object<'a> {
        bytes: &'a [u8],
        big: bool,
    }

    struct Reader<'a> {
        bytes: &'a [u8],
        at: usize,
        big: bool,
    }

    impl Reader<'_> {
        fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
            let value = self.bytes.get(self.at..self.at + N)?.try_into().ok()?;
            self.at += N;
            Some(value)
        }
        fn u32(&mut self) -> Option<u32> {
            let value = self.take()?;
            Some(if self.big { u32::from_be_bytes(value) } else { u32::from_le_bytes(value) })
        }
        fn i32(&mut self) -> Option<i32> {
            self.u32().map(|value| value as i32)
        }
        fn i16(&mut self) -> Option<i16> {
            let value = self.take()?;
            Some(if self.big { i16::from_be_bytes(value) } else { i16::from_le_bytes(value) })
        }
        fn u64(&mut self) -> Option<u64> {
            let value = self.take()?;
            Some(if self.big { u64::from_be_bytes(value) } else { u64::from_le_bytes(value) })
        }
        fn skip(&mut self, count: usize) -> Option<()> {
            self.at = self.at.checked_add(count).filter(|at| *at <= self.bytes.len())?;
            Some(())
        }
        fn count(&mut self, most: i32) -> Option<usize> {
            self.i32().filter(|count| (0..=most).contains(count)).map(|count| count as usize)
        }
    }

    /// The objects of one class. A damaged file gives those before the damage.
    pub fn objects(bytes: &[u8], class: i32) -> Vec<Object<'_>> {
        let mut found = Vec::new();
        let _ = collect(bytes, class, &mut found);
        found
    }

    fn collect<'a>(bytes: &'a [u8], class: i32, found: &mut Vec<Object<'a>>) -> Option<()> {
        // The header is big-endian, the rest as its flag says.
        let mut header = Reader { bytes, at: 8, big: true };
        let format = header.u32()?;
        let endian = *bytes.get(16)?;
        if !(17..=30).contains(&format) || endian > 1 || bytes.len() < 48 {
            return None;
        }
        header.at = if format >= 22 { 32 } else { 12 };
        let data = if format >= 22 { usize::try_from(header.u64()?).ok()? } else { header.u32()? as usize };
        let start = if format >= 22 { 48 } else { 20 };
        if data <= start || data > bytes.len() {
            return None;
        }
        let end = start + bytes[start..].iter().position(|byte| *byte == 0).filter(|length| *length <= 64)?;
        let mut reader = Reader { bytes, at: end + 5, big: endian == 1 };
        let tree = reader.take::<1>()?[0] != 0;
        let mut classes = Vec::new();
        for _ in 0..reader.count(100_000)? {
            let id = reader.i32()?;
            reader.skip(1)?;
            let script = reader.i16()?;
            reader.skip(if id == 114 || script >= 0 { 32 } else { 16 })?;
            if tree {
                let (nodes, texts) = (reader.count(i32::MAX)?, reader.count(i32::MAX)?);
                reader.skip(nodes.checked_mul(if format >= 19 { 32 } else { 24 })?.checked_add(texts)?)?;
                if format >= 21 {
                    let dependencies = reader.i32()?.max(0) as usize;
                    reader.skip(dependencies.checked_mul(4)?)?;
                }
            }
            classes.push(id);
        }
        for _ in 0..reader.count(500_000)? {
            reader.at = reader.at.next_multiple_of(4);
            reader.skip(8)?;
            let offset = if format >= 22 { usize::try_from(reader.u64()?).ok()? } else { reader.u32()? as usize };
            let (size, kind) = (reader.u32()? as usize, reader.i32()?);
            if usize::try_from(kind).ok().and_then(|kind| classes.get(kind)) != Some(&class) {
                continue;
            }
            let start = data.checked_add(offset);
            let range = start.and_then(|start| bytes.get(start..start.checked_add(size)?));
            found.extend(range.map(|bytes| Object { bytes, big: reader.big }));
        }
        Some(())
    }

    impl Object<'_> {
        pub fn len(&self) -> usize {
            self.bytes.len()
        }

        /// The text at an offset and where the value after it begins. Nothing when there is no text.
        pub fn text(&self, at: usize) -> Option<(String, usize)> {
            let mut reader = Reader { bytes: self.bytes, at, big: self.big };
            let length = reader.u32()? as usize;
            let start = at + 4;
            let next = start + length.checked_next_multiple_of(4)?;
            if length > 256 || next > self.bytes.len() {
                return None;
            }
            let padding = &self.bytes[start + length..next];
            let text = String::from_utf8_lossy(&self.bytes[start..start + length]).into_owned();
            padding.iter().all(|byte| *byte == 0).then_some((text, next))
        }

        /// Every place a text could begin.
        pub fn places(&self, from: usize) -> impl Iterator<Item = usize> + use<> {
            (from..self.bytes.len().saturating_sub(7)).step_by(4)
        }
    }
}

fn unity_folders(files: &ClientFiles, root: &Path) -> Vec<PathBuf> {
    let stem = Path::new(&files.game_path).file_stem().map(|stem| format!("{}_Data", stem.to_string_lossy()));
    let fallback = if files.game_id == "arknights" { "Arknights_Data" } else { "Endfield_Data" };
    let names: BTreeSet<_> = stem.iter().map(String::as_str).chain([fallback]).collect();
    // The program's own name comes first.
    let mut names: Vec<_> = names.into_iter().collect();
    names.sort_by_key(|name| Some(*name) != stem.as_deref());
    names.into_iter().map(|name| root.join(name)).collect()
}

static AUDIT_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^V\d+[A-Za-z0-9_-]{3,}$").unwrap());

/// The version Arknights' launcher installed, which `GlobalOptions` holds right before its audit code.
fn arknights_version(files: &ClientFiles, root: &Path) -> Option<String> {
    for folder in unity_folders(files, root) {
        let Some(bytes) = read(&folder.join("sharedassets0.assets"), ASSET_LIMIT) else { continue };
        for object in unity::objects(&bytes, 114) {
            let Some((name, next)) = object.text(28) else { continue };
            if name != "GlobalOptions" {
                continue;
            }
            let usual = || {
                let (_, next) = object.text(next)?;
                let (config, next) = object.text(next)?;
                let (_, next) = object.text(next)?;
                let (found, next) = object.text(next + 36)?;
                let audit = object.text(next).map(|(audit, _)| audit).unwrap_or_default();
                let mut letters = audit.chars();
                let audited = letters.next().is_some_and(|letter| letter.eq_ignore_ascii_case(&'v'))
                    && letters.next().is_some_and(|letter| letter.is_ascii_digit());
                version(&found).filter(|_| config == "Config/config" || audited).map(str::to_owned)
            };
            let search = || {
                object.places(next).find_map(|at| {
                    let (found, next) = object.text(at)?;
                    let audited = AUDIT_CODE.is_match(&object.text(next)?.0);
                    version(&found).filter(|_| audited).map(str::to_owned)
                })
            };
            if let Some(found) = usual().or_else(search) {
                return Some(found);
            }
        }
    }
    None
}

/// `PlayerSettings.bundleVersion`, the version of the program.
fn bundle_version(files: &ClientFiles, root: &Path) -> Option<String> {
    for folder in unity_folders(files, root) {
        let Some(bytes) = read(&folder.join("globalgamemanagers"), ASSET_LIMIT) else { continue };
        for object in unity::objects(&bytes, 129) {
            if !(64..=65536).contains(&object.len()) {
                continue;
            }
            let category = object.places(0).find_map(|at| {
                object.text(at).filter(|(text, _)| text.starts_with("public.app-category.")).map(|(_, next)| next)
            });
            let mut hits = object
                .places(category.unwrap_or(0))
                .filter_map(|at| object.text(at))
                .filter(|(text, _)| version(text).is_some());
            let first = hits.next();
            // Without the mark before it a single version is the only one to trust.
            if let Some((found, _)) = first.filter(|_| category.is_some() || hits.next().is_none()) {
                return Some(found);
            }
        }
    }
    None
}

static KURO_HOST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^prod-(?:cn-)?(?:ali|vol)cdn-gamestarter\.kurogame\.(?:com|xyz)$").unwrap()
});

/// The address the launcher of Wuthering Waves asks for the game's version. It comes from the launcher's own files, so
/// only an address of its publisher in the known form counts.
fn kuro_index(files: &ClientFiles, near: &[PathBuf], region: Option<ClientRegion>) -> Option<(String, ClientRegion)> {
    let launcher = Some(&files.official_launcher_path).filter(|path| !path.is_empty());
    let mut roots = launcher.map(|path| folders(Path::new(path))).unwrap_or_default();
    roots.extend(near.iter().filter(|folder| !roots.contains(folder)).cloned().collect::<Vec<_>>());
    let mut candidates = Vec::new();
    for root in &roots {
        candidates.push(root.join("Assets/KRApp.conf"));
        let entries = fs::read_dir(root).into_iter().flatten().flatten();
        let mut versions: Vec<String> = entries
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| version(name).is_some())
            .collect();
        versions.sort_by(|left, right| compare(right, left).unwrap_or(Ordering::Equal));
        candidates.extend(versions.iter().map(|name| root.join(name).join("Assets/KRApp.conf")));
    }
    candidates.iter().find_map(|file| {
        // Public metadata that ships with the launcher, not account data.
        let encoded = read_text(file);
        let mut bytes = BASE64_STANDARD.decode(encoded.trim()).ok()?;
        bytes.iter_mut().for_each(|byte| *byte ^= 0x63);
        let config: Value = serde_json::from_slice(&bytes).ok()?;
        config.get("games")?.as_array()?.iter().find_map(|entry| {
            let (game, resource) = (text_of(entry, "/gameId"), id_of(entry.get("resId")?));
            let channel = match (game, resource.as_str()) {
                ("G153", "50004") => ClientRegion::Global,
                ("G152", "10003") => ClientRegion::Cn,
                ("G152", "10004") => ClientRegion::Bilibili,
                _ => return None,
            };
            let address = url::Url::parse(text_of(entry, "/configUrl")).ok()?;
            let plain = address.scheme() == "https"
                && address.username().is_empty()
                && address.password().is_none()
                && address.port().is_none()
                && address.query().is_none()
                && address.fragment().is_none();
            // The old address G152/10003_… still answers, but its version no longer changes.
            let path = Regex::new(&format!(
                r"^/launcher/game/{resource}_[A-Za-z0-9]+/{game}/[A-Za-z0-9_-]+/index\.json$"
            ));
            let known = plain && KURO_HOST.is_match(address.host_str()?) && path.ok()?.is_match(address.path());
            (known && region.is_none_or(|region| region == channel)).then(|| (address.to_string(), channel))
        })
    })
}

/// Reads the installed version and the server it belongs to, unless the user named one.
pub fn local_client(files: &ClientFiles, selected: ClientRegion) -> LocalClient {
    let program = Path::new(&files.game_path);
    if files.game_path.is_empty() || !program.exists() {
        return LocalClient::new(ClientState::Unconfigured);
    }
    let selected = Some(selected).filter(|region| *region != ClientRegion::Auto);
    let near = folders(program);
    let mut root = near.first().cloned().unwrap_or_default();
    let name = program.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut detected = None;
    let mut local = LocalClient::new(ClientState::Unknown);
    let place = root.to_string_lossy().to_lowercase();
    if hoyo(&files.game_id).is_some() {
        let config = read_text(&root.join("config.ini"));
        local.installed = version(ini(&config, "game_version")).unwrap_or_default().into();
        let data = ["GenshinImpact_Data", "YuanShen_Data", "StarRail_Data", "ZenlessZoneZero_Data"];
        let sdk = data.map(|data| read_text(&root.join(data).join("Plugins/PCGameSDK/Config.ini")));
        let names = |ending: &str| {
            let names = ["hk4e", "hkrpg", "nap"].map(|game| format!("{game}_{ending}"));
            let whole = |text: &str| {
                let words = text.split(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_');
                words.into_iter().any(|word| names.iter().any(|name| name == word))
            };
            whole(&config) || sdk.iter().any(|text| whole(text))
        };
        detected = if names("cn") || name == "yuanshen.exe" {
            Some(ClientRegion::Cn)
        } else if names("global") || names("os") || name == "genshinimpact.exe" {
            Some(ClientRegion::Global)
        } else if place.contains("mihoyo launcher") {
            Some(ClientRegion::Cn)
        } else if place.contains("hoyoplay") {
            Some(ClientRegion::Global)
        } else {
            None
        };
        // The packages of a channel can differ from the official mainland client.
        if ini(&config, "channel") == "14" {
            detected = Some(ClientRegion::Bilibili);
        }
    } else if files.game_id == "wuthering-waves" {
        let config_file = "launcherDownloadConfig.json";
        if let Some(folder) = near.iter().find(|folder| folder.join(config_file).exists()) {
            root = folder.clone();
        }
        let config = read_json(&root.join(config_file));
        let common = read_json(&root.join("launcherDownloadConfig/common.json"));
        detected = match config.get("appId").map(id_of).as_deref() {
            Some("10003") => Some(ClientRegion::Cn),
            Some("10004") => Some(ClientRegion::Bilibili),
            Some("50004") => Some(ClientRegion::Global),
            _ => None,
        };
        let bundles: Vec<&Value> =
            config.get("bundles").and_then(Value::as_object).map(|all| all.values().collect()).unwrap_or_default();
        let versions: Vec<_> = bundles.iter().filter_map(|bundle| version(text_of(bundle, "/version"))).collect();
        // New launchers leave the version on top at the one of the first installation; the common pack is what counts.
        let same = versions.first().filter(|first| versions.iter().all(|version| version == *first)).copied();
        let found = version(text_of(&common, "/version")).or(same).or_else(|| version(text_of(&config, "/version")));
        local.installed = found.unwrap_or_default().into();
        let pending = |value: &Value| !text_of(value, "/state").is_empty();
        if pending(&config) || pending(&common) || bundles.iter().any(|bundle| pending(bundle)) {
            local.state = ClientState::Incomplete;
        }
        if let Some((source, region)) = kuro_index(files, &near, selected.or(detected)) {
            local.source = Some(source);
            detected = detected.or(Some(region));
        }
    } else if ["endfield", "arknights"].contains(&files.game_id.as_str()) {
        let arknights = files.game_id == "arknights";
        let config = plain_text(&root.join("config.ini"));
        let named = version(ini(&config, "game_version")).or_else(|| version(ini(&config, "version")));
        let from_assets = || if arknights { arknights_version(files, &root) } else { bundle_version(files, &root) };
        local.installed = named.map(str::to_owned).or_else(from_assets).unwrap_or_default();
        if arknights && local.installed.is_empty() {
            local.client_version = bundle_version(files, &root);
        }
        // An encrypted list of 16 bytes is an empty one and tells nothing.
        let manifest = read(&root.join("game_files"), ASSET_LIMIT).filter(|bytes| bytes.len() > 16);
        local.manifest_hash = manifest.map(md5).unwrap_or_default();
        let places = format!("{place} {}", files.official_launcher_path.to_lowercase());
        detected = if ini(&config, "channel") == "2" {
            Some(ClientRegion::Bilibili)
        } else if places.contains("gryphlink") || places.contains("gryphline") {
            Some(ClientRegion::Global)
        } else if arknights || places.contains("hypergryph") {
            Some(ClientRegion::Cn)
        } else {
            None
        };
    } else {
        local.state = ClientState::Unsupported;
        return local;
    }
    local.region = selected.or(detected);
    if local.region.is_none() {
        local.state = ClientState::RegionRequired;
    }
    local
}

/// Asks a server of a publisher. Redirects are not followed and answers are short.
pub fn ask(address: &str, body: Option<&Value>) -> Result<Value> {
    let request = match body {
        Some(body) => net::post_json(address, body)?,
        None => net::get(address),
    };
    let request = request.header("Accept", "application/json").no_redirects().timeout(TIMEOUT);
    Ok(serde_json::from_slice(&request.bytes(ANSWER_LIMIT)?)?)
}

/// What the publisher's server says.
#[derive(Default)]
struct Published {
    latest: String,
    pre_download: String,
    manifest_hash: String,
    /// The version of the program, beside the launcher's.
    client: String,
}

/// Nothing for a channel whose versions are not published.
fn published(game_id: &str, local: &LocalClient, ask: Ask) -> Result<Option<Published>> {
    let region = local.region;
    if let (Some((mainland, global)), Some(ClientRegion::Cn | ClientRegion::Global)) = (hoyo(game_id), region) {
        let (host, launcher, id) = match region {
            Some(ClientRegion::Cn) => ("hyp-api.mihoyo.com", "jGHBHlcOq1", mainland),
            _ => ("sg-hyp-api.hoyoverse.com", "VYTpXlbWo8", global),
        };
        // getGamePackages can still answer with versions that are no longer current.
        let answer = ask(
            &format!("https://{host}/hyp/hyp-connect/api/getGameBranches?launcher_id={launcher}&game_ids%5B%5D={id}"),
            None,
        )?;
        ensure!(answer.get("retcode").and_then(Value::as_i64) == Some(0), "HoYoPlay refused the request");
        let branches = answer.pointer("/data/game_branches").and_then(Value::as_array);
        let entry = branches.into_iter().flatten().find(|branch| text_of(branch, "/game/id") == id);
        let entry = entry.cloned().unwrap_or_default();
        return Ok(Some(Published {
            latest: text_of(&entry, "/main/tag").into(),
            pre_download: text_of(&entry, "/pre_download/tag").into(),
            ..Default::default()
        }));
    }
    if game_id == "wuthering-waves" {
        const FOLDER: &str = "https://prod-cn-alicdn-gamestarter.kurogame.com/launcher/game/";
        let known = match region {
            Some(ClientRegion::Cn) => Some("10003_oLNgHF1CESo51DGHN2odtp40e3oI1HfZ/G152/official"),
            Some(ClientRegion::Bilibili) => Some("10004_IY6xmlAusbImBjWrpPj1OwNuirXEO44x/G152/bilibili"),
            _ => None,
        };
        let known = known.map(|path| format!("{FOLDER}{path}/index.json"));
        let Some(address) = local.source.clone().or(known) else { return Ok(None) };
        let answer = ask(&address, None)?;
        let of = |common: &str, own: &str| {
            let common = text_of(&answer, common);
            if common.is_empty() { text_of(&answer, own).to_owned() } else { common.to_owned() }
        };
        return Ok(Some(Published {
            latest: of("/resourcePacks/common/version", "/default/version"),
            pre_download: of("/predownload/resourcePacks/common/version", "/predownload/version"),
            ..Default::default()
        }));
    }
    let global = region == Some(ClientRegion::Global);
    let arknights = game_id == "arknights";
    if !["endfield", "arknights"].contains(&game_id) || arknights && global {
        return Ok(None);
    }
    let channel = match region {
        Some(ClientRegion::Global) => "6",
        Some(ClientRegion::Bilibili) => "2",
        _ => "1",
    };
    let code = match (arknights, global) {
        (true, _) => "GzD1CpaWgmSq1wew",
        (false, true) => "YDUTE5gscDZ229CW",
        (false, false) => "6LL0KJuqHBVz33WK",
    };
    let host = if global { "gryphline" } else { "hypergryph" };
    let request = json!({ "proxy_reqs": [{ "kind": "get_latest_game", "get_latest_game_req": {
        "appcode": code, "channel": channel, "sub_channel": channel, "version": "", "launcher_appcode": "" } }] });
    let answer = ask(&format!("https://launcher.{host}.com/api/proxy/batch_proxy"), Some(&request))?;
    let entry = answer.pointer("/proxy_rsps/0/get_latest_game_rsp").cloned().unwrap_or_default();
    Ok(Some(Published {
        latest: text_of(&entry, "/version").into(),
        manifest_hash: text_of(&entry, "/pkg/game_files_md5").to_lowercase(),
        client: version(text_of(&entry, "/client_version")).unwrap_or_default().into(),
        ..Default::default()
    }))
}

/// Compares the installation with what its publisher offers. A failure is a state.
pub fn check_client(game_id: &str, local: &LocalClient, ask: Ask) -> ClientVersion {
    let mut result = local.unchecked();
    result.state = local.state;
    use ClientState::{Incomplete, RegionRequired, Unconfigured, Unsupported};
    if matches!(local.state, Unconfigured | Unsupported | RegionRequired | Incomplete) {
        return result;
    }
    let published = match published(game_id, local, ask) {
        Ok(Some(published)) if version(&published.latest).is_some() => published,
        Ok(None) => {
            result.state = Unsupported;
            return result;
        }
        Ok(Some(_)) => {
            warn!("[updates] {game_id}: no release version in the answer");
            result.state = ClientState::Error;
            return result;
        }
        Err(error) => {
            warn!("[updates] {game_id}: {error:#}");
            result.state = ClientState::Error;
            return result;
        }
    };
    result.latest = published.latest;
    result.pre_download = version(&published.pre_download).unwrap_or_default().into();
    // For an installation that only tells the version of its program, those of the program are compared.
    let by_program = local.client_version.as_ref().filter(|_| local.installed.is_empty() && !published.client.is_empty());
    let is_digest = published.manifest_hash.len() == 32 && published.manifest_hash.bytes().all(|b| b.is_ascii_hexdigit());
    if !local.manifest_hash.is_empty() && is_digest {
        if local.manifest_hash == published.manifest_hash {
            result.installed = result.latest.clone();
        } else if local.installed.is_empty() {
            // Another list of files can also belong to a repaired or newer installation, so it proves no update.
            match by_program.filter(|version| compare(&published.client, version) != Some(Ordering::Equal)) {
                Some(version) => {
                    result.installed = version.clone();
                    result.latest = published.client;
                }
                None => {
                    result.state = ClientState::Verify;
                    return result;
                }
            }
        }
    } else if let Some(version) = by_program {
        result.installed = version.clone();
        result.latest = published.client;
    }
    result.state = match compare(&result.latest, &result.installed) {
        None => ClientState::Unknown,
        Some(Ordering::Greater) => ClientState::Available,
        Some(Ordering::Less) => ClientState::Ahead,
        Some(Ordering::Equal) => ClientState::Current,
    };
    result.update_available = result.state == ClientState::Available;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(tempfile::TempDir);

    impl Folder {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }
        fn write(&self, name: &str, contents: impl AsRef<[u8]>) -> String {
            let file = self.0.path().join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, contents).unwrap();
            file.display().to_string()
        }
        fn game(&self, id: &str, program: &str) -> ClientFiles {
            ClientFiles { game_id: id.into(), game_path: self.write(program, "program"), ..Default::default() }
        }
    }

    fn unity_text(text: &str) -> Vec<u8> {
        let mut bytes = (text.len() as u32).to_le_bytes().to_vec();
        bytes.extend(text.as_bytes());
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        bytes
    }

    /// A serialized file of format 22 with one object.
    fn unity_file(class: i32, data: &[u8]) -> Vec<u8> {
        let mut meta = b"2021.3.39f1\0".to_vec();
        meta.extend(19_i32.to_le_bytes());
        meta.push(0);
        meta.extend(1_i32.to_le_bytes());
        meta.extend(class.to_le_bytes());
        meta.push(0);
        meta.extend((-1_i16).to_le_bytes());
        meta.resize(meta.len() + if class == 114 { 32 } else { 16 }, 0);
        meta.extend(1_i32.to_le_bytes());
        while (48 + meta.len()) % 4 != 0 {
            meta.push(0);
        }
        meta.extend(1_i64.to_le_bytes());
        meta.extend(0_i64.to_le_bytes());
        meta.extend((data.len() as u32).to_le_bytes());
        meta.extend(0_i32.to_le_bytes());
        let mut file = vec![0; 48];
        file[8..12].copy_from_slice(&22_u32.to_be_bytes());
        file[32..40].copy_from_slice(&4096_u64.to_be_bytes());
        file.extend(meta);
        file.resize(4096, 0);
        file.extend(data);
        file
    }

    fn global_options(version: &str, audit: &str, extra: usize) -> Vec<u8> {
        let mut data = vec![0; 28];
        for text in ["GlobalOptions", "", "Config/config", ""] {
            data.extend(unity_text(text));
        }
        data.resize(data.len() + 36 + extra, 0);
        data.extend(unity_text(version));
        data.extend(unity_text(audit));
        data.extend([1, 0, 0, 0]);
        unity_file(114, &data)
    }

    fn player_settings(version: &str) -> Vec<u8> {
        let mut data = vec![0; 36];
        data.extend(unity_text("Hypergryph"));
        data.resize(data.len() + 64, 0);
        data.extend(unity_text("public.app-category.games"));
        data.resize(data.len() + 32, 0);
        data.extend(unity_text(version));
        data.resize(data.len() + 32, 0);
        unity_file(129, &data)
    }

    fn hypergryph(version: &str, client: &str, digest: &str) -> Value {
        json!({ "proxy_rsps": [{ "get_latest_game_rsp":
            { "version": version, "client_version": client, "pkg": { "game_files_md5": digest } } }] })
    }

    #[test]
    fn versions_compare_by_number_and_reject_other_text() {
        assert_eq!(compare("7.10.0", "7.9.0"), Some(Ordering::Greater));
        assert_eq!(compare("1.2", "1.2.0"), Some(Ordering::Equal));
        for text in ["", "X.X.X", "1.2.0-beta", "garbage", "7"] {
            assert_eq!(compare("1.2.0", text), None);
        }
    }

    #[test]
    fn hoyoplay_keeps_a_pre_download_apart() {
        let folder = Folder::new();
        let game = folder.game("genshin-impact", "game/YuanShen.exe");
        folder.write("game/config.ini", "[General]\ngame_version=7.1.0\nchannel=1\n");
        let mut local = local_client(&game, ClientRegion::Auto);
        assert_eq!((local.installed.as_str(), local.region), ("7.1.0", Some(ClientRegion::Cn)));
        let ask: Ask = &|address, body| {
            assert!(address.contains("getGameBranches") && address.ends_with("1Z8W5NHUQb") && body.is_none());
            Ok(json!({ "retcode": 0, "data": { "game_branches": [
                { "game": { "id": "1Z8W5NHUQb" }, "main": { "tag": "7.2.0" }, "pre_download": { "tag": "7.3.0" } }] } }))
        };
        let checked = check_client(&game.game_id, &local, ask);
        assert_eq!((checked.state, checked.update_available), (ClientState::Available, true));
        assert_eq!((checked.latest.as_str(), checked.pre_download.as_str()), ("7.2.0", "7.3.0"));
        local.installed = "7.2.0".into();
        assert_eq!(check_client(&game.game_id, &local, ask).state, ClientState::Current);
        local.installed = "7.4.0".into();
        assert_eq!(check_client(&game.game_id, &local, ask).state, ClientState::Ahead);
        local.region = Some(ClientRegion::Bilibili);
        assert_eq!(check_client(&game.game_id, &local, ask).state, ClientState::Unsupported);
        let offline: Ask = &|_, _| bail!("offline");
        local.region = Some(ClientRegion::Cn);
        assert_eq!(check_client(&game.game_id, &local, offline).state, ClientState::Error);
    }

    #[test]
    fn wuthering_waves_counts_the_common_pack_and_a_running_update() {
        let folder = Folder::new();
        let game = folder.game("wuthering-waves", "wuwa/Client/Binaries/Win64/Client-Win64-Shipping.exe");
        let config = json!({ "appId": "10003", "version": "3.7.0", "bundles": { "UHD": { "version": "3.7.1", "state": "" } } });
        folder.write("wuwa/launcherDownloadConfig.json", config.to_string());
        folder.write("wuwa/launcherDownloadConfig/common.json", json!({ "version": "3.7.1" }).to_string());
        let local = local_client(&game, ClientRegion::Auto);
        assert_eq!((local.installed.as_str(), local.region), ("3.7.1", Some(ClientRegion::Cn)));
        let ask: Ask = &|address, _| {
            assert!(address.contains("/10003_"));
            Ok(json!({ "resourcePacks": { "common": { "version": "3.7.1" } } }))
        };
        assert_eq!(check_client(&game.game_id, &local, ask).state, ClientState::Current);
        folder.write("wuwa/launcherDownloadConfig.json", json!({ "appId": "10003", "state": "downloading" }).to_string());
        assert_eq!(local_client(&game, ClientRegion::Auto).state, ClientState::Incomplete);
    }

    #[test]
    fn wuthering_waves_trusts_only_its_publishers_address() {
        let folder = Folder::new();
        let game = folder.game("wuthering-waves", "Kuro/Game/Wuthering Waves.exe");
        folder.write("Kuro/Game/launcherDownloadConfig.json", json!({ "appId": "50004", "version": "3.8.0" }).to_string());
        let set = |address: &str| {
            let games = json!({ "games": [{ "gameId": "G153", "resId": "50004", "configUrl": address }] });
            let bytes: Vec<u8> = games.to_string().bytes().map(|byte| byte ^ 0x63).collect();
            folder.write("Kuro/3.1.0.1/Assets/KRApp.conf", BASE64_STANDARD.encode(bytes));
            local_client(&game, ClientRegion::Auto)
        };
        let address = "https://prod-alicdn-gamestarter.kurogame.com/launcher/game/50004_Key/G153/official/index.json";
        let local = set(address);
        assert_eq!((local.source.as_deref(), local.region), (Some(address), Some(ClientRegion::Global)));
        for address in [
            "https://example.com/launcher/game/50004_Key/G153/official/index.json",
            "https://prod-alicdn-gamestarter.kurogame.com/launcher/game/G153/50004_OldKey/index.json",
        ] {
            let local = set(address);
            assert_eq!(local.source, None);
            let never: Ask = &|_, _| panic!("asked an address that is not the publisher's");
            assert_eq!(check_client(&game.game_id, &local, never).state, ClientState::Unsupported);
        }
    }

    #[test]
    fn a_matching_list_of_files_is_current_and_another_one_no_update() {
        let folder = Folder::new();
        let game = folder.game("endfield", "Hypergryph Launcher/games/Endfield/Endfield.exe");
        let manifest = "encrypted installation manifest";
        folder.write("Hypergryph Launcher/games/Endfield/game_files", manifest);
        let local = local_client(&game, ClientRegion::Auto);
        assert_eq!((local.region, local.installed.as_str()), (Some(ClientRegion::Cn), ""));
        let same: Ask = &|_, body| {
            let request = body.unwrap().pointer("/proxy_reqs/0/get_latest_game_req").unwrap().clone();
            assert_eq!((text_of(&request, "/appcode"), text_of(&request, "/channel")), ("6LL0KJuqHBVz33WK", "1"));
            Ok(hypergryph("1.6.4", "", &md5(manifest)))
        };
        let current = check_client("endfield", &local, same);
        assert_eq!((current.state, current.installed.as_str()), (ClientState::Current, "1.6.4"));
        let other: Ask = &|_, _| Ok(hypergryph("1.6.4", "", &"a".repeat(32)));
        let changed = check_client("endfield", &local, other);
        assert_eq!((changed.state, changed.update_available), (ClientState::Verify, false));
    }

    #[test]
    fn unity_files_tell_the_version_when_the_settings_are_encrypted() {
        let folder = Folder::new();
        let game = folder.game("arknights", "Arknights/Arknights.exe");
        folder.write("Arknights/config.ini", [0x09, 0x6d, 0xd2, 0x70, 0x00, 0xfe]);
        folder.write("Arknights/game_files", [0; 16]);
        let assets = "Arknights/Arknights_Data/sharedassets0.assets";
        folder.write(assets, global_options("79.0.0", "V079abcd1234", 0));
        let local = local_client(&game, ClientRegion::Auto);
        assert_eq!((local.installed.as_str(), local.manifest_hash.as_str()), ("79.0.0", ""));
        // Fields before the version move it; the audit code after it still marks it.
        folder.write(assets, global_options("80.0.0", "V080zsmx63ekt3k7fvnt", 12));
        assert_eq!(local_client(&game, ClientRegion::Auto).installed, "80.0.0");

        // Without that object the version of the program is compared with the one published for it.
        fs::remove_file(folder.0.path().join(assets)).unwrap();
        folder.write("Arknights/game_files", "another manifest of more than sixteen bytes");
        folder.write("Arknights/Arknights_Data/globalgamemanagers", player_settings("2.7.91"));
        let local = local_client(&game, ClientRegion::Auto);
        assert_eq!((local.installed.as_str(), local.client_version.as_deref()), ("", Some("2.7.91")));
        let ask: Ask = &|_, _| Ok(hypergryph("80.0.0", "2.8.01", &"c".repeat(32)));
        let checked = check_client("arknights", &local, ask);
        assert_eq!((checked.installed.as_str(), checked.latest.as_str()), ("2.7.91", "2.8.01"));
        assert_eq!(checked.state, ClientState::Available);
        folder.write("Arknights/Arknights_Data/globalgamemanagers", player_settings("2.8.01"));
        assert_eq!(check_client("arknights", &local_client(&game, ClientRegion::Auto), ask).state, ClientState::Verify);
    }

    #[test]
    fn an_unknown_server_is_not_guessed() {
        let folder = Folder::new();
        let game = folder.game("zzz", "game/ZenlessZoneZero.exe");
        let local = local_client(&game, ClientRegion::Auto);
        let never: Ask = &|_, _| panic!("asked without knowing the server");
        assert_eq!(check_client("zzz", &local, never).state, ClientState::RegionRequired);
        assert_eq!(local_client(&game, ClientRegion::Global).region, Some(ClientRegion::Global));
    }
}
