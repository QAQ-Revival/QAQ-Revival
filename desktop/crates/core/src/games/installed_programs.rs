//! What Windows lists as installed, and Steam's libraries: where a program put itself when it is not in a usual folder.

use std::{fs, sync::LazyLock};

use regex::Regex;

use crate::{
    prelude::*,
    system::registry::{self, Hive, Key},
};

/// Where Windows lists programs that can be removed.
pub const UNINSTALL: [(Hive, &str); 3] = [
    (Hive::LocalMachine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    (Hive::LocalMachine, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    (Hive::CurrentUser, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
];

/// Drives games are looked for on.
pub const DRIVES: [&str; 5] = [r"C:\", r"D:\", r"E:\", r"F:\", r"G:\"];

/// The file of an entry's icon, without the index behind it and without quotes.
pub fn icon_file(value: &str) -> &str {
    static INDEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r",-?\d+$").expect("a valid expression"));
    let file = INDEX.find(value).map_or(value, |index| &value[..index.start()]);
    file.strip_prefix('"').unwrap_or(file).strip_suffix('"').unwrap_or(file.strip_prefix('"').unwrap_or(file))
}

/// The folder an uninstall entry of that exact key name records.
pub fn install_folder(key: &str) -> Option<PathBuf> {
    UNINSTALL.iter().find_map(|(hive, root)| {
        let entry = Key::open(*hive, &format!(r"{root}\{key}"))?;
        let location = entry.string("InstallLocation").unwrap_or_default();
        let folder = location.trim().trim_matches('"');
        if !folder.is_empty() {
            return Some(paths::resolve(folder));
        }
        let icon = entry.string("DisplayIcon").unwrap_or_default();
        let icon = Path::new(icon_file(icon.trim()));
        if icon.is_absolute() { icon.parent().map(Path::to_path_buf) } else { None }
    })
}

/// The values of a name in one of Steam's text files.
fn steam_values(text: &str, name: &str) -> Vec<String> {
    let pattern = format!(r#"(?i)"{name}"\s+"((?:[^"\\]|\\.)*)""#);
    let Ok(pattern) = Regex::new(&pattern) else { return Vec::new() };
    pattern.captures_iter(text).map(|found| unescape(&found[1])).collect()
}

fn unescape(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        output.extend(if letter == '\\' { letters.next() } else { Some(letter) });
    }
    output
}

fn read_text(file: impl AsRef<Path>) -> String {
    fs::read(file).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
}

/// Where Steam is installed.
pub fn steam_path() -> Option<PathBuf> {
    let path = registry::string(Hive::CurrentUser, r"Software\Valve\Steam", "SteamPath")?;
    (!path.trim().is_empty()).then(|| paths::resolve(path.trim()))
}

/// The folders of an app in the libraries of a Steam installation. A folder may be gone.
pub fn steam_folders_in(steam: &Path, app_id: &str) -> Vec<PathBuf> {
    let mut libraries = vec![paths::resolve(steam)];
    for library in steam_values(&read_text(steam.join(r"steamapps\libraryfolders.vdf")), "path") {
        let library = paths::resolve(library);
        if !libraries.iter().any(|known| paths::same(known, &library)) {
            libraries.push(library);
        }
    }
    libraries
        .iter()
        .filter_map(|library| {
            let apps = library.join("steamapps");
            let manifest = read_text(apps.join(format!("appmanifest_{app_id}.acf")));
            let folder = steam_values(&manifest, "installdir").into_iter().next()?;
            let plain = !folder.is_empty() && !folder.contains(['\\', '/']) && folder != "." && folder != "..";
            plain.then(|| apps.join("common").join(folder))
        })
        .collect()
}

/// The installation folder of a Steam app in any library.
pub fn steam_folder(app_id: &str) -> Option<PathBuf> {
    steam_folders_in(&steam_path()?, app_id).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_names_its_file() {
        assert_eq!(icon_file(r#""C:\A b\launcher.exe",0"#), r"C:\A b\launcher.exe");
        assert_eq!(icon_file(r"C:\A\a.exe,-101"), r"C:\A\a.exe");
        assert_eq!(icon_file(r"C:\A\a.exe"), r"C:\A\a.exe");
    }

    #[test]
    fn a_steam_app_is_found_in_every_library() {
        let folder = tempfile::tempdir().unwrap();
        let (steam, library) = (folder.path().join("Steam"), folder.path().join("Library A"));
        for root in [&steam, &library] {
            fs::create_dir_all(root.join("steamapps")).unwrap();
        }
        let quoted = |path: &Path| path.to_string_lossy().replace('\\', r"\\");
        let text = format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            quoted(&steam),
            quoted(&library)
        );
        fs::write(steam.join(r"steamapps\libraryfolders.vdf"), text).unwrap();
        let manifest = |name: &str| format!("\"AppState\"\n{{\n\t\"installdir\"\t\t\"{name}\"\n}}\n");
        fs::write(library.join(r"steamapps\appmanifest_7.acf"), manifest("The Game")).unwrap();
        assert_eq!(steam_folders_in(&steam, "7"), [paths::resolve(library.join(r"steamapps\common\The Game"))]);
        fs::write(library.join(r"steamapps\appmanifest_7.acf"), manifest(r"..\\Game")).unwrap();
        assert!(steam_folders_in(&steam, "7").is_empty());
    }
}
