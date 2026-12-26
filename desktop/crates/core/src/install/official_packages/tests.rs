use std::{
    io::{Cursor, Write},
    sync::Arc,
};

use super::*;
use crate::net::testing::TestServer;

/// A throwaway key, an archive with `d3dx.ini` and `Core/EFMI/main.ini`, and its signature.
const KEY: &str = "MHYwEAYHKoZIzj0CAQYFK4EEACIDYgAElO7pvcqUki5/Py1cBcuM3+DFONnecUd33RfT65/wWfyyjy7qf9hu/fX/tr93H5QV9ZeyvuL6h6PRxyybg30ZJTMHQFrO59I+fO45Iclc3doshdErJ3xTU25Rm2SsnUzj";
const ARCHIVE: &str = "UEsDBBQAAAgIAH0imV33e/iWGAAAABYAAAASAAAAQ29yZS9FRk1JL21haW4uaW5pS8/JT0rMUVApSy0qzszPU7BVMNQzNQQAUEsDBBQAAAgIAH0imV085QHpHAAAABoAAAAIAAAAZDNkeC5pbmmL9slPTEktiuXlKkksSk8tUbBVqNBLrUjl5QIAUEsBAhQKFAAACAgAfSKZXfd7+JYYAAAAFgAAABIAAAAAAAAAAAAAAKSBAAAAAENvcmUvRUZNSS9tYWluLmluaVBLAQIUChQAAAgIAH0imV085QHpHAAAABoAAAAIAAAAAAAAAAAAAACkgUgAAABkM2R4LmluaVBLBQYAAAAAAgACAHYAAACKAAAAAAA=";
const SIGNATURE: &str = "MGUCMQDgcLaCj1BwBZjn/YDrP+s4w9/HU0wXcS6IXQRxJr7EcFvIQmgbFbDX0Ltr1wPm6q4CMG0FLHNFjTmiue1y2d/eMORbsdsj8cAApPodiRxrVeh3JWJW14N1w5DIRcImHf9KJQ==";

pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        writer.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// What the test's GitHub publishes.
#[derive(Default)]
struct Published {
    versions: Vec<&'static str>,
    archive: Vec<u8>,
    api: bool,
    feed: bool,
}

struct Fixture {
    folder: tempfile::TempDir,
    server: TestServer,
    published: Arc<Mutex<Published>>,
}

fn fixture() -> Fixture {
    let archive = BASE64_STANDARD.decode(ARCHIVE).unwrap();
    let published = Published { versions: vec!["1.5.1"], archive, api: true, feed: true };
    let published = Arc::new(Mutex::new(published));
    let known = published.clone();
    let server = TestServer::start(move |request| {
        let known = known.lock().unwrap();
        let path = request.split(' ').nth(1).unwrap_or_default();
        let body = if path.starts_with("/repos/SpectrumQT/EFMI-Package/") {
            let release = |version: &&str| {
                json!({ "tag_name": format!("v{version}"), "prerelease": true, "body": format!("Text\r\n## Signature\r\n- {SIGNATURE}\r\n"),
                    "assets": [{ "name": format!("EFMI-PACKAGE-v{version}.zip"), "size": 1, "digest": null }] })
            };
            known.api.then(|| serde_json::to_vec(&known.versions.iter().map(release).collect::<Vec<_>>()).unwrap())
        } else if path == "/SpectrumQT/EFMI-Package/releases.atom" {
            let feed: String = known.versions.iter().map(|version| entry(version, SIGNATURE)).collect();
            known.feed.then(|| feed.into_bytes())
        } else {
            let asked = |version: &&str| path == format!("/SpectrumQT/EFMI-Package/releases/download/v{version}/EFMI-PACKAGE-v{version}.zip");
            known.versions.iter().any(asked).then(|| known.archive.clone())
        };
        let status = if body.is_some() { "200 OK" } else { "404 Not Found" };
        let body = body.unwrap_or_default();
        [format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes(), &body].concat()
    });
    Fixture { folder: tempfile::tempdir().unwrap(), server, published }
}

fn entry(version: &str, signature: &str) -> String {
    format!(
        "<entry><link href=\"https://github.com/a/b/releases/tag/v{version}\"/><content type=\"html\">&lt;h2&gt;Signature&lt;/h2&gt;\n\
         &lt;ul&gt;\n&lt;li&gt;{signature}&lt;/li&gt;</content></entry>"
    )
}

impl Fixture {
    /// The package as after a start of the manager.
    fn open(&self, key: &'static str) -> OfficialPackage {
        let origin = Origin { key, ..ORIGINS[1] };
        let hosts = Hosts { api: self.server.address.clone(), site: self.server.address.clone() };
        OfficialPackage::new(origin, &paths::resolve(self.folder.path()), hosts)
    }
    fn offline(&self) {
        let mut published = self.published.lock().unwrap();
        (published.api, published.feed, published.versions) = (false, false, vec![]);
    }
}

fn version(bundle: Bundle) -> String {
    bundle.manifest.version.unwrap()
}

#[test]
fn an_archive_is_taken_only_with_its_authors_signature_and_kept_for_use_offline() {
    let test = fixture();
    let refused = |package: OfficialPackage| {
        assert_eq!(error_code(&package.download(|_, _| {}).unwrap_err()), Some(SIGNATURE_INVALID));
        assert!(package.versions().is_empty());
    };
    // Signed by someone else, and changed by one byte.
    refused(test.open(SPECTRUM));
    test.published.lock().unwrap().archive.push(0);
    refused(test.open(KEY));
    test.published.lock().unwrap().archive.pop();
    let mut seen = 0;
    let bundle = test.open(KEY).download(|done, _| seen = done).unwrap();
    assert_eq!(seen, BASE64_STANDARD.decode(ARCHIVE).unwrap().len() as u64);
    assert_eq!(bundle.read("Core/EFMI/main.ini").unwrap(), b"global $version = 1.51");
    let config = bundle.files["d3dx.ini"].clone();
    assert_eq!(version(bundle), "1.5.1");

    test.offline();
    let later = test.open(KEY);
    assert_eq!(version(later.active().unwrap()), "1.5.1");
    assert!(later.state(Some("1.5.0")).update_available && !later.state(Some("1.5.1")).update_available);
    later.check(true);
    let state = later.state(Some("1.5.0"));
    assert!(state.error.is_some(), "the failed check is told");
    assert_eq!(state.latest.as_deref(), Some("1.5.1"), "and what was found before still counts");
    assert_eq!(version(later.download(|_, _| {}).unwrap()), "1.5.1", "what is on disk needs no network");
    fs::write(config, "changed").unwrap();
    assert_eq!(error_code(&test.open(KEY).active().unwrap_err()), Some(MISSING));
}

#[test]
fn the_newest_release_counts_and_two_versions_stay() {
    let test = fixture();
    let package = test.open(KEY);
    for versions in [vec!["1.5.1"], vec!["1.5.1", "1.5.2"], vec!["1.5.9", "1.5.10", "1.5.2"]] {
        test.published.lock().unwrap().versions = versions;
        // The feed says the same as the interface.
        test.published.lock().unwrap().api = false;
        package.check(true);
        package.download(|_, _| {}).unwrap();
    }
    assert_eq!(package.versions(), ["1.5.10", "1.5.2"]);
    let left: Vec<_> = fs::read_dir(&package.store).unwrap().flatten().map(|entry| entry.file_name()).collect();
    assert_eq!(left.len(), 3, "the versions and the catalog: {left:?}");
}

#[test]
fn a_release_counts_only_with_a_signature_and_its_own_archive() {
    let page = format!(r#"<section id="release-v9.9"></section><section id="release-v1.2.3">
        <h2>Signature</h2><ul><li>{SIGNATURE}</li></ul></section>"#);
    assert_eq!(from_page(&page), [Release { version: "1.2.3".into(), signature: SIGNATURE.into() }]);
    let signature = "QUJD".repeat(10);
    let release = |tag: &str, body: &str, archive: &str| ListedRelease {
        tag_name: tag.into(),
        body: Some(body.into()),
        assets: vec![github::ListedAsset { name: archive.into(), ..Default::default() }],
        ..Default::default()
    };
    let notes = format!("x\r\n## Signature\r\n- {signature}\r\n");
    let releases = [
        ListedRelease { draft: true, ..release("v3.0.0", &notes, "P-v3.0.0.zip") },
        release("v2.1.0", &notes, "P-v2.0.0.zip"),
        release("v2.0.0", &notes, "P-v2.0.0.zip"),
        release("v1.0.0", "none", "P-v1.0.0.zip"),
        release("v1.0.0-beta", &notes, "P-v1.0.0-beta.zip"),
    ];
    let expected = [Release { version: "2.0.0".into(), signature: signature.clone() }];
    assert_eq!(from_api(&releases, "P"), expected);
    let empty = "<entry><link href=\"https://github.com/a/b/releases/tag/v3.0.0\"/><content>nothing</content></entry>";
    assert_eq!(from_feed(&(entry("2.0.0", &signature) + empty)), expected);
    // `=` arrives as a number, inside HTML inside XML.
    let padded = format!("{}QQ==", "QUJD".repeat(10));
    let escaped = padded.replace('=', "&amp;#61;");
    assert_eq!(from_feed(&entry("2.0.0", &escaped))[0].signature, padded);
}

#[test]
fn an_archive_that_would_leave_its_folder_is_refused() {
    assert_eq!(unpack(&zip(&[("./a/b.txt", b"1")])).unwrap().keys().collect::<Vec<_>>(), ["a/b.txt"]);
    for name in ["../x.txt", "a/../../x.txt", "/x.txt", "C:/x.txt", "a\\..\\x.txt", "con. /x", "a//x.txt"] {
        assert_eq!(error_code(&unpack(&zip(&[(name, b"1")])).unwrap_err()), Some(INVALID_PACKAGE), "{name}");
    }
    assert!(unpack(&zip(&[])).is_err());
    assert!(unpack(b"not an archive").is_err());
}

#[test]
fn every_key_is_one_the_signature_check_understands() {
    for origin in ORIGINS {
        // A key of another form would refuse every archive of its author.
        let key = BASE64_STANDARD.decode(origin.key).unwrap();
        assert_eq!((key.len(), key[23]), (120, 4), "{}", origin.name);
    }
    assert!(is_signed(KEY, SIGNATURE, &BASE64_STANDARD.decode(ARCHIVE).unwrap()));
    assert!(!is_signed(KEY, "", b"") && !is_signed("", SIGNATURE, b""));
}

/// A package for tests of what uses it, with these versions already downloaded. Its GitHub knows nothing.
pub fn offline_package(name: &str, folder: &Path, versions: &[(&str, &[(&str, &[u8])])]) -> OfficialPackage {
    let origin = *ORIGINS.iter().find(|origin| origin.name == name).unwrap();
    let server = TestServer::start(|_| "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
    let package = OfficialPackage::new(origin, folder, Hosts { api: server.address.clone(), site: server.address });
    let mut latest = None;
    for (version, files) in versions {
        let release = Release { version: version.to_string(), signature: "eA==".into() };
        let files = files.iter().map(|(name, bytes)| (name.to_string(), bytes.to_vec())).collect();
        package.keep(&release, &files, &package.store.join(".incoming")).unwrap();
        latest = Some(release);
    }
    *package.catalog.lock().unwrap() = Some(Catalog { latest, checked_at: Some(Utc::now().timestamp_millis()), error: None });
    package
}
