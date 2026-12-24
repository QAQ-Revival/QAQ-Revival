//! Reading MEGA share links.

use base64::{Engine as _, prelude::BASE64_URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Sha256, Sha512};
use url::Url;

use crate::{
    market::sites::post::{MegaKind, MegaShare},
    prelude::*,
};

fn share(url: String, kind: MegaKind) -> MegaShare {
    MegaShare { token: String::new(), url, kind, needs_key: false, needs_password: false }
}

const HOST: &str = r"(?i)^(www\.)?mega\.(nz|co\.nz|io)$";

fn fragment(url: &Url) -> &str {
    url.fragment().unwrap_or_default()
}

/// A share behind a password: algorithm, kind, handle, salt, encrypted key and checksum.
fn protected_payload(url: &Url) -> Result<Option<Vec<u8>>> {
    let Some(text) = fragment(url).strip_prefix("P!").filter(|_| url.path() == "/") else { return Ok(None) };
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte)) {
        return Ok(None);
    }
    let bytes = BASE64_URL_SAFE_NO_PAD.decode(text).ok().filter(|bytes| {
        bytes.len() > 2 && bytes[0] <= 2 && bytes[1] <= 1 && bytes.len() == if bytes[1] == 0 { 88 } else { 104 }
    });
    match bytes {
        Some(bytes) => Ok(Some(bytes)),
        None => bail!(t!("backend.megaRevival.invalidProtectedLink")),
    }
}

fn is_handle(text: &str) -> bool {
    text.len() == 8 && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
}

/// Reads a share link, completed with the key when the link does not carry one.
pub fn parse_mega_link(input: &str, supplied_key: &str) -> Result<MegaShare> {
    let input = input.trim();
    let address = match input.get(..7) {
        Some(scheme) if scheme.eq_ignore_ascii_case("mega://") => format!("https://mega.nz/{}", &input[7..]),
        _ => input.to_owned(),
    };
    let Ok(url) = Url::parse(&address) else { bail!(t!("backend.megaRevival.invalidLink")) };
    ensure!(
        matches!(url.scheme(), "https" | "http")
            && pattern!(HOST).is_match(url.host_str().unwrap_or_default())
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none(),
        t!("backend.megaRevival.shareLinksOnly")
    );
    if protected_payload(&url)?.is_some() {
        let url = format!("https://mega.nz/#{}", fragment(&url));
        return Ok(MegaShare { needs_password: true, ..share(url, MegaKind::Protected) });
    }
    let modern = pattern!(r"^/(file|folder)/([A-Za-z0-9_-]{8})/?$").captures(url.path());
    let legacy =
        pattern!(r"(?i)^(F)?!([A-Za-z0-9_-]{8})(?:!([A-Za-z0-9_-]+))?(?:([!?])([A-Za-z0-9_-]{8}))?$").captures(fragment(&url));
    let (kind, id, mut key, mut selection);
    if let Some(parts) = modern {
        kind = if &parts[1] == "file" { MegaKind::File } else { MegaKind::Folder };
        id = parts[2].to_owned();
        let mut rest = fragment(&url).split('/');
        key = rest.next().unwrap_or_default().to_owned();
        let rest: Vec<_> = rest.collect();
        selection = String::new();
        if !rest.is_empty() {
            ensure!(
                kind == MegaKind::Folder && rest.len() == 2 && ["file", "folder"].contains(&rest[0]) && is_handle(rest[1]),
                t!("backend.megaRevival.invalidChildLink")
            );
            selection = format!("/{}", rest.join("/"));
        }
    } else if let Some(parts) = legacy {
        kind = if parts.get(1).is_some() { MegaKind::Folder } else { MegaKind::File };
        id = parts[2].to_owned();
        key = parts.get(3).map(|key| key.as_str().to_owned()).unwrap_or_default();
        selection = String::new();
        if let (Some(mark), Some(child)) = (parts.get(4), parts.get(5)) {
            selection = format!("/{}/{}", if mark.as_str() == "?" { "folder" } else { "file" }, child.as_str());
        }
    } else {
        // The worker also opens the encrypted enc, enc2, fenc, fenc2 and elc containers.
        ensure!(
            pattern!(r"(?i)^mega://(?:f?enc2?|elc)\?[A-Za-z0-9_!/?=+%-]{1,12000}$").is_match(input),
            t!("backend.megaRevival.unsupportedLinkFormat")
        );
        return Ok(share(input.to_owned(), MegaKind::Encrypted));
    }
    if key.is_empty() {
        key = supplied_key.trim().to_owned();
    }
    let length = if kind == MegaKind::File { 43 } else { 22 };
    ensure!(
        key.is_empty()
            || (key.len() == length && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))),
        t!("backend.megaRevival.invalidDecryptionKey")
    );
    let name = if kind == MegaKind::File { "file" } else { "folder" };
    let mut url = format!("https://mega.nz/{name}/{id}");
    if !key.is_empty() {
        url += &format!("#{key}{selection}");
    }
    Ok(MegaShare { needs_key: key.is_empty(), ..share(url, kind) })
}

/// The share links in a text or in HTML, each once.
pub fn extract_mega_links(content: &str) -> Vec<MegaShare> {
    let text = pattern!("(?i)&amp;").replace_all(content, "&");
    let text = pattern!("(?i)&#(?:35|x23);").replace_all(&text, "#");
    let text = pattern!("(?i)&#(?:33|x21);").replace_all(&text, "!");
    let candidates =
        pattern!(r#"(?i)(?:https?://(?:www\.)?mega\.(?:co\.nz|nz|io)/|mega://)[^\s<>"'，。；）)\]]+"#).find_iter(&text);
    let mut links = Vec::<MegaShare>::new();
    for candidate in candidates {
        if let Ok(link) = parse_mega_link(candidate.as_str().trim_end_matches(['.', ',', ';', ':']), "")
            && !links.iter().any(|known| known.url == link.url)
        {
            links.push(link);
        }
    }
    links
}

/// Opens a share behind a password, the format `js/ui/export.js` of MEGA's web client writes.
/// The password is used here only; what is queued and stored is the ordinary share.
pub fn unlock_mega_link(input: &str, password: &str) -> Result<MegaShare> {
    let parsed = parse_mega_link(input, "")?;
    if !parsed.needs_password {
        return Ok(parsed);
    }
    let password = password.trim();
    ensure!(!password.is_empty(), t!("backend.megaRevival.linkPasswordRequired"));
    ensure!(password.len() <= 1024, t!("backend.megaRevival.linkPasswordTooLong"));
    let url = Url::parse(&parsed.url)?;
    let Some(bytes) = protected_payload(&url)? else { bail!(t!("backend.megaRevival.invalidProtectedLink")) };
    let mut derived = [0u8; 64];
    let rounds = if bytes[0] == 0 { 1000 } else { 100_000 };
    pbkdf2::pbkdf2_hmac::<Sha512>(password.as_bytes(), &bytes[8..40], rounds, &mut derived);
    let (data, checksum) = bytes.split_at(bytes.len() - 32);
    let (stream, mac_key) = derived.split_at(32);
    // Algorithm 1 has the key and the message of the checksum swapped.
    let (key, message) = if bytes[0] == 1 { (data, mac_key) } else { (mac_key, data) };
    let mut mac = Hmac::<Sha256>::new_from_slice(key)?;
    mac.update(message);
    ensure!(mac.verify_slice(checksum).is_ok(), t!("backend.megaRevival.linkPasswordIncorrect"));
    let folder = bytes[1] == 0;
    let key: Vec<u8> = data[40..].iter().zip(stream).map(|(left, right)| left ^ right).collect();
    parse_mega_link(
        &format!(
            "https://mega.nz/{}/{}#{}",
            if folder { "folder" } else { "file" },
            BASE64_URL_SAFE_NO_PAD.encode(&bytes[2..8]),
            BASE64_URL_SAFE_NO_PAD.encode(key)
        ),
        "",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn protected(algorithm: u8, folder: bool) -> (String, String) {
        let salt: Vec<u8> = (0..32).collect();
        let key = vec![7u8; if folder { 16 } else { 32 }];
        let handle = BASE64_URL_SAFE_NO_PAD.decode("AbcdEF12").unwrap();
        let mut derived = [0u8; 64];
        let rounds = if algorithm == 0 { 1000 } else { 100_000 };
        pbkdf2::pbkdf2_hmac::<Sha512>("作者密码".as_bytes(), &salt, rounds, &mut derived);
        let mut data = vec![algorithm, u8::from(!folder)];
        data.extend(handle);
        data.extend(salt);
        data.extend(key.iter().zip(derived).map(|(left, right)| left ^ right));
        let (mac_key, message) =
            if algorithm == 1 { (data.clone(), derived[32..].to_vec()) } else { (derived[32..].to_vec(), data.clone()) };
        let mut mac = Hmac::<Sha256>::new_from_slice(&mac_key).unwrap();
        mac.update(&message);
        data.extend(mac.finalize().into_bytes());
        (
            format!("https://mega.nz/#P!{}", BASE64_URL_SAFE_NO_PAD.encode(data)),
            format!(
                "https://mega.nz/{}/AbcdEF12#{}",
                if folder { "folder" } else { "file" },
                BASE64_URL_SAFE_NO_PAD.encode(key)
            ),
        )
    }

    #[test]
    fn a_share_behind_a_password_opens_with_it() {
        let real = "https://mega.nz/#P!AgE8iEVIvoDc8tZGJHvIJI5iHHkfFrBZkIqrklYUUbfzuh7GaPVRsM1UyHmMDwTRFKtbFgA1y51ieinAtFSea4u-fI5Ecuje-Ig1gTduCZrkn4ay0ebDP5V11e4GAj9kEmKGqsUCkJI";
        assert!(extract_mega_links(&format!("<p>{real}</p>"))[0].needs_password);
        for algorithm in 0..3 {
            for folder in [false, true] {
                let (url, normal) = protected(algorithm, folder);
                assert_eq!(unlock_mega_link(&url, " 作者密码 ").unwrap().url, normal);
                assert_eq!(unlock_mega_link(&url, "wrong").unwrap_err().to_string(), t!("backend.megaRevival.linkPasswordIncorrect"));
            }
        }
        assert!(unlock_mega_link(real, "").is_err());
        assert!(parse_mega_link("https://mega.nz/#P!short", "").is_err());
    }

    #[test]
    fn links_are_found_in_every_form_and_only_on_mega() {
        let (a, b, c) = ("a".repeat(43), "b".repeat(22), "c".repeat(22));
        let file = format!("https://mega.nz/file/AbcdEF12#{a}");
        let folder = format!("https://mega.nz/folder/BbcdEF12#{b}");
        let links = extract_mega_links(&format!(
            "<a href=\"{file}\">download</a> {file} {folder}/file/Child123 {folder}/folder/Subdir12 \
             https://mega.co.nz/#F!ZbcdEF12!{c} https://mega.nz/#!AbcdEF12!{a} mega://enc2?abcdefgh"
        ));
        assert_eq!(links.len(), 5);
        assert!(links.iter().any(|link| link.url.ends_with("/file/Child123")));
        assert!(links.iter().any(|link| link.url.ends_with("/folder/Subdir12")));
        assert!(parse_mega_link("https://mega.nz/file/AbcdEF12", "").unwrap().needs_key);
        assert_eq!(parse_mega_link("https://mega.nz/file/AbcdEF12", &a).unwrap().url, file);
        for invalid in [
            "file:///C:/Windows/notepad.exe",
            "https://mega.nz.evil/file/AbcdEF12#key",
            "https://mega.nz/file/AbcdEF12#short",
            "https://evil@mega.nz/file/AbcdEF12",
        ] {
            assert!(parse_mega_link(invalid, "").is_err(), "{invalid}");
        }
    }
}
