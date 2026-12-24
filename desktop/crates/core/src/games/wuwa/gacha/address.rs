//! The address of the wish history, which the game writes to its log.

use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read},
    sync::LazyLock,
    time::SystemTime,
};

use regex::{Regex, bytes};
use url::{Url, form_urlencoded};

use super::Region;
use crate::prelude::*;

/// A checked address with its parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    pub url: String,
    pub(super) params: Map<String, Value>,
    pub region: Region,
}

impl Address {
    /// Reads an address, from its query or, as the page's own links have it, from behind the `#`.
    pub fn parse(text: &str) -> Result<Self> {
        parse(text).with_context(|| t!("gacha.invalidUrl"))
    }

    pub fn param(&self, name: &str) -> &str {
        self.params.get(name).and_then(Value::as_str).unwrap_or_default()
    }

    pub fn player_id(&self) -> &str {
        self.param("player_id")
    }

    pub fn server_id(&self) -> &str {
        self.param("svr_id")
    }

    /// Scheme and host, as a browser on that page would send them.
    pub fn origin(&self) -> String {
        Url::parse(&self.url).map(|url| url.origin().ascii_serialization()).unwrap_or_default()
    }
}

fn parse(text: &str) -> Option<Address> {
    static HOST: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^aki-gm-resources(?:-oversea)?\.aki-game\.(?:com|net)$").unwrap());
    static PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^/aki/gacha(?:/index\.html)?/?$").unwrap());
    if text.len() > 8192 {
        return None;
    }
    let url = Url::parse(&text.trim().replace("&amp;", "&")).ok()?;
    let host = url.host_str()?;
    let plain = url.port().is_none() && url.username().is_empty() && url.password().is_none();
    if url.scheme() != "https" || !HOST.is_match(host) || !plain || !PATH.is_match(url.path()) {
        return None;
    }
    let query = match url.query().filter(|query| !query.is_empty()) {
        Some(query) => query,
        None => url.fragment().map_or("", |fragment| fragment.split_once('?').map_or(fragment, |(_, query)| query)),
    };
    let params: Map<String, Value> = form_urlencoded::parse(query.as_bytes())
        .map(|(name, value)| (name.into_owned(), Value::String(value.into_owned())))
        .collect();
    let usable = |name: &str| {
        params.get(name).and_then(Value::as_str).is_some_and(|value| {
            !value.is_empty() && value.len() <= 2048 && !value.bytes().any(|byte| byte < 0x20 || byte == 0x7f)
        })
    };
    if !["player_id", "svr_id", "record_id", "resources_id"].into_iter().all(usable) {
        return None;
    }
    let abroad = params.get("svr_area").and_then(Value::as_str) == Some("global");
    let region =
        if abroad || host.contains("-oversea") || host.ends_with(".net") { Region::Global } else { Region::Cn };
    Some(Address { url: url.to_string(), params, region })
}

/// The game's log encoding. A byte's own lowest bit, not its place in the file, chooses its key.
fn decrypt(data: &[u8]) -> Vec<u8> {
    data.iter().map(|byte| byte ^ if byte & 1 == 1 { 0xa5 } else { 0xef }).collect()
}

fn is_log(name: &Path) -> bool {
    name.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("log"))
}

/// The logs of a game named by its folder, its program or one of its logs, newest first.
fn find_logs(input: &Path) -> Result<Vec<PathBuf>> {
    const LOGS: &str = "Client/Saved/Logs";
    let text = input.to_string_lossy();
    let text = text.trim();
    let unquoted = ['"', '\''].iter().find_map(|quote| text.strip_prefix(*quote)?.strip_suffix(*quote)).unwrap_or(text);
    ensure!(!unquoted.is_empty(), t!("gacha.missingPath"));
    let root = paths::resolve(unquoted);
    let data = fs::metadata(&root).with_context(|| t!("gacha.noLogs"))?;
    if data.is_file() && is_log(&root) {
        return Ok(vec![root]);
    }
    let mut base = root.clone();
    if !data.is_dir() {
        base.pop();
        // A configured executable may be inside Client/Binaries/Win64.
        if let Some(folder) = base.ancestors().take(6).find(|folder| folder.join(LOGS).exists()) {
            base = folder.to_path_buf();
        }
    }
    let mut folders = vec![base.clone()];
    folders.extend([LOGS, "Saved/Logs", "Wuthering Waves Game/Client/Saved/Logs"].map(|suffix| paths::resolve(base.join(suffix))));
    let mut inspected = 0;
    collect_log_folders(&base, 1, &mut inspected, &mut folders);
    let mut seen = HashSet::new();
    folders.retain(|folder| seen.insert(folder.clone()));
    let mut logs: Vec<(PathBuf, SystemTime)> = Vec::new();
    for entry in folders.iter().filter_map(|folder| fs::read_dir(folder).ok()).flatten().flatten() {
        if !is_log(Path::new(&entry.file_name())) || !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        // The size and time in a directory listing lag behind a log that is still written to.
        if let Ok(modified) = fs::metadata(entry.path()).and_then(|data| data.modified()) {
            logs.push((entry.path(), modified));
        }
    }
    ensure!(!logs.is_empty(), t!("gacha.noLogs"));
    logs.sort_by_key(|(_, modified)| std::cmp::Reverse(*modified));
    Ok(logs.into_iter().map(|(file, _)| file).collect())
}

fn collect_log_folders(folder: &Path, depth: u32, inspected: &mut u32, folders: &mut Vec<PathBuf>) {
    *inspected += 1;
    if *inspected > 300 {
        return;
    }
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        // A link is not a folder here.
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            folders.push(entry.path().join("Client").join("Saved").join("Logs"));
            if depth > 0 {
                collect_log_folders(&entry.path(), depth - 1, inspected, folders);
            }
        }
    }
}

/// The last address in a log, plain or encoded. `None` when nothing of the file could be read.
fn last_address(file: &Path) -> Option<Option<Address>> {
    const CHUNK: usize = 1024 * 1024;
    /// Longer than any address, so one that crosses two chunks is found whole.
    const TAIL: usize = 8192;
    static LINK: LazyLock<bytes::Regex> = LazyLock::new(|| {
        let host = r"https://aki-gm-resources(?:-oversea)?\.aki-game\.(?:com|net)/aki/gacha";
        bytes::Regex::new(&format!(r#"(?-u){host}[^\x00-\x20"'<>\\]*"#)).unwrap()
    });
    let mut reader = File::open(file).ok()?;
    let mut found = None;
    let mut readable = None;
    let mut chunk = vec![0; CHUNK];
    let mut windows = [Vec::new(), Vec::new()];
    loop {
        let length = match reader.read(&mut chunk) {
            Ok(length) => length,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            // A log that fails half way gives no address, so that the next one is tried.
            Err(_) => return readable.map(|()| None),
        };
        if length == 0 {
            break;
        }
        readable = Some(());
        let data = &chunk[..length];
        for (window, bytes) in windows.iter_mut().zip([data.to_vec(), decrypt(data)]) {
            window.extend(bytes);
            for link in LINK.find_iter(window) {
                let link: String = link.as_bytes().iter().map(|byte| char::from(*byte)).collect();
                // Cut off and unrelated links are passed over.
                found = Address::parse(&link).ok().or(found);
            }
            window.drain(..window.len().saturating_sub(TAIL));
        }
    }
    readable.map(|()| found)
}

/// Reads the address from the newest log that has one. Nothing is written.
pub fn extract(input: &Path) -> Result<(Address, PathBuf)> {
    let mut readable = false;
    for file in find_logs(input)? {
        match last_address(&file) {
            Some(Some(address)) => return Ok((address, file)),
            found => readable |= found.is_some(),
        }
    }
    if readable { bail!(t!("gacha.noUrl")) } else { bail!(t!("gacha.readFailed")) }
}

#[cfg(test)]
pub(in crate::games::wuwa) mod tests {
    use std::time::Duration;

    use super::*;

    pub fn link(global: bool, credential: &str) -> String {
        let (host, domain, area) = if global { ("-oversea", "net", "global") } else { ("", "com", "cn") };
        format!(
            "https://aki-gm-resources{host}.aki-game.{domain}/aki/gacha/index.html?player_id=100000001\
             &svr_id=fixture-server&record_id={credential}&resources_id=fixture-pool&lang=zh-Hans&svr_area={area}"
        )
    }

    fn encrypt(data: &[u8]) -> Vec<u8> {
        data.iter().map(|byte| byte ^ if byte & 1 == 1 { 0xef } else { 0xa5 }).collect()
    }

    #[test]
    fn only_the_games_own_addresses_are_taken() {
        assert_eq!(Address::parse(&link(false, "token")).unwrap().region, Region::Cn);
        assert_eq!(Address::parse(&link(true, "token")).unwrap().region, Region::Global);
        assert_eq!(Address::parse(&link(false, "t").replace(".com", ".net")).unwrap().region, Region::Global);
        let escaped = link(false, "a%2Bb%3Dc").replace('&', "&amp;");
        assert_eq!(Address::parse(&escaped).unwrap().param("record_id"), "a+b=c");
        let behind = link(false, "t").replace("index.html?", "index.html#/record?");
        assert_eq!(Address::parse(&behind).unwrap().player_id(), "100000001");
        for text in [
            link(false, "t").replace("https:", "http:"),
            link(false, "t").replace("aki-game.com", "aki-game.com.example.com"),
            link(false, "t").replace("player_id=", "missing="),
            link(false, "a%0Ab"),
            "not a link".into(),
        ] {
            assert_eq!(Address::parse(&text).unwrap_err().to_string(), t!("gacha.invalidUrl"));
        }
    }

    #[test]
    fn the_last_address_of_the_newest_log_wins_across_chunks() {
        let folder = tempfile::tempdir().unwrap();
        let game = folder.path().join("Wuthering Waves Game");
        let logs = game.join("Client/Saved/Logs");
        fs::create_dir_all(&logs).unwrap();
        let (old, latest) = (logs.join("Client-backup.log"), logs.join("Client.log"));
        fs::write(&old, encrypt(link(false, "old").as_bytes())).unwrap();
        let time = SystemTime::now() - Duration::from_secs(9000);
        File::options().write(true).open(&old).unwrap().set_modified(time).unwrap();
        let text = format!("old {}\n{}{}\n", link(false, "first"), " ".repeat(1024 * 1024 - 350), link(false, "latest"));
        fs::write(&latest, encrypt(text.as_bytes())).unwrap();
        let record = |input: &Path| extract(input).map(|(address, _)| address.param("record_id").to_owned());
        assert_eq!(record(folder.path()).unwrap(), "latest");
        assert_eq!(extract(&latest).unwrap().1, paths::resolve(&latest));
        let program = game.join("Client/Binaries/Win64/Client-Win64-Shipping.exe");
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(&program, "").unwrap();
        assert_eq!(record(&program).unwrap(), "latest");
        fs::write(&latest, "a log without an address").unwrap();
        assert_eq!(record(folder.path()).unwrap(), "old");
        assert_eq!(record(&latest).unwrap_err().to_string(), t!("gacha.noUrl"));
        fs::write(&latest, link(true, "plain")).unwrap();
        assert_eq!(record(&latest).unwrap(), "plain");
        assert_eq!(record(&folder.path().join("missing")).unwrap_err().to_string(), t!("gacha.noLogs"));
    }
}
