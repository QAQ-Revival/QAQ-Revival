//! ZIP files read by this program itself, and the bundled `7za.exe`.

use std::{
    fs::{self, File},
    io::{self, BufReader, Read, Seek},
};

use crate::prelude::*;

pub type Archive = ::zip::ZipArchive<BufReader<File>>;

/// `7za.exe` of the installation. A build folder has it in the npm package the Electron manager
/// uses, in this checkout or in the one it is a worktree of.
pub fn seven_zip() -> PathBuf {
    let shipped = paths::resources_dir().join("7za.exe");
    if shipped.is_file() {
        return shipped;
    }
    let package = Path::new("app/node_modules/7zip-bin/win/x64/7za.exe");
    let Some(repository) = paths::repository() else { return shipped };
    let mut checkouts = vec![repository.to_path_buf()];
    // `gitdir: <checkout>/.git/worktrees/<name>`
    if let Ok(link) = fs::read_to_string(repository.join(".git"))
        && let Some(folder) = link.trim().strip_prefix("gitdir:")
        && let Some(checkout) = Path::new(folder.trim()).ancestors().nth(3)
    {
        checkouts.push(checkout.to_path_buf());
    }
    checkouts.iter().map(|checkout| checkout.join(package)).find(|file| file.is_file()).unwrap_or(shipped)
}

pub fn open(file: &Path) -> Result<Archive> {
    let source = File::open(file).with_context(|| file.display().to_string())?;
    Ok(::zip::ZipArchive::new(BufReader::new(source))?)
}

/// The text of an entry's name with forward slashes.
fn decode_name(raw: &[u8], name: &str) -> String {
    let utf8 = String::from_utf8_lossy(raw);
    // The crate reads names without the UTF-8 flag as CP437, which differs in every high byte.
    let marked = raw.is_ascii() || name == utf8;
    let decoded = if marked {
        None
    } else {
        encoding_rs::GBK.decode_without_bom_handling_and_without_replacement(raw).map(|text| text.into_owned())
    };
    decoded.unwrap_or_else(|| utf8.into_owned()).replace('\\', "/")
}

/// Entry names as text with forward slashes, in archive order. Names without the UTF-8 flag are
/// GBK, which old Chinese archives use, unless they do not decode as such.
pub fn entry_names<R: Read + Seek>(archive: &mut ::zip::ZipArchive<R>) -> Result<Vec<String>> {
    (0..archive.len())
        .map(|index| {
            let entry = archive.by_index_raw(index)?;
            Ok(decode_name(entry.name_raw(), entry.name()))
        })
        .collect()
}

/// The contents of one entry, found by the name [`entry_names`] gives it.
pub fn read<R: Read + Seek>(archive: &mut ::zip::ZipArchive<R>, name: &str) -> Result<Vec<u8>> {
    let index = entry_names(archive)?.iter().position(|entry| entry == name).ok_or(::zip::result::ZipError::FileNotFound)?;
    let mut contents = Vec::new();
    archive.by_index(index)?.read_to_end(&mut contents)?;
    Ok(contents)
}

/// The name as a path below the target. Nothing when no part of it can be used.
pub fn relative_path(name: &str) -> Option<PathBuf> {
    let parts = name.split(['/', '\\']).filter(|part| !matches!(*part, "" | "." | ".."));
    // A colon would name a drive or a stream of another file.
    let path: PathBuf = parts.map(|part| part.replace(':', "_")).collect();
    (!path.as_os_str().is_empty()).then_some(path)
}

/// Unpacks everything `keep` accepts below `target` and returns how many files that were.
/// `keep` gets the name [`entry_names`] gives. Entries never leave `target`.
pub fn extract<R: Read + Seek>(
    archive: &mut ::zip::ZipArchive<R>,
    target: &Path,
    mut keep: impl FnMut(&str) -> bool,
) -> Result<usize> {
    let mut files = 0;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let name = decode_name(entry.name_raw(), entry.name());
        if !keep(&name) {
            continue;
        }
        let Some(relative) = relative_path(&name) else { continue };
        let path = target.join(relative);
        if entry.is_dir() || name.ends_with('/') {
            fs::create_dir_all(path)?;
            continue;
        }
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        io::copy(&mut entry, &mut File::create(&path)?)?;
        files += 1;
    }
    Ok(files)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    /// A ZIP of stored entries with their names as they are, without the UTF-8 flag.
    pub(crate) fn raw_zip(entries: &[(&[u8], &[u8])]) -> Vec<u8> {
        let mut output = Vec::new();
        let mut directory = Vec::new();
        for (name, contents) in entries {
            let offset = output.len() as u32;
            let mut fields = Vec::new();
            for value in [20u16, 0, 0, 0, 33] {
                fields.extend(value.to_le_bytes());
            }
            for value in [crc32fast::hash(contents), contents.len() as u32, contents.len() as u32] {
                fields.extend(value.to_le_bytes());
            }
            fields.extend((name.len() as u16).to_le_bytes());
            fields.extend([0, 0]);
            output.extend(b"PK\x03\x04");
            output.extend(&fields);
            output.extend(*name);
            output.extend(*contents);
            directory.extend(b"PK\x01\x02\x14\x00");
            directory.extend(&fields);
            directory.extend([0; 10]);
            directory.extend(offset.to_le_bytes());
            directory.extend(*name);
        }
        let start = output.len() as u32;
        output.extend(&directory);
        output.extend(b"PK\x05\x06\0\0\0\0");
        for value in [entries.len() as u16; 2] {
            output.extend(value.to_le_bytes());
        }
        output.extend((directory.len() as u32).to_le_bytes());
        output.extend(start.to_le_bytes());
        output.write_all(&[0, 0]).unwrap();
        output
    }

    #[test]
    fn unmarked_names_are_gbk_unless_they_cannot_be() {
        let gbk = encoding_rs::GBK.encode("外套\\贴图.dds").0;
        let bytes = raw_zip(&[(&gbk, b"a"), (b"plain/mod.ini", b"b"), (b"odd\xff", b"c"), (b"../../up/C:x.txt", b"d")]);
        let mut archive = ::zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert_eq!(entry_names(&mut archive).unwrap(), ["外套/贴图.dds", "plain/mod.ini", "odd\u{fffd}", "../../up/C:x.txt"]);
        assert_eq!(read(&mut archive, "外套/贴图.dds").unwrap(), b"a");

        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("in/target");
        assert_eq!(extract(&mut archive, &target, |name| !name.starts_with("plain")).unwrap(), 3);
        assert_eq!(fs::read(target.join("外套/贴图.dds")).unwrap(), b"a");
        assert_eq!(fs::read(target.join("up/C_x.txt")).unwrap(), b"d");
        assert!(!target.join("plain").exists() && !folder.path().join("up").exists());
    }

    #[test]
    fn marked_names_are_utf8() {
        let mut writer = ::zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer.start_file("皮肤/a.ini", ::zip::write::SimpleFileOptions::default()).unwrap();
        let mut archive = writer.finish_into_readable().unwrap();
        assert_eq!(entry_names(&mut archive).unwrap(), ["皮肤/a.ini"]);
    }
}
