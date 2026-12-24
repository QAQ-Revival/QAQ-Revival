//! Passwords an archive's author wrote down next to it.

use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    sync::LazyLock,
    time::Duration,
};

use regex::Regex;

use super::{extract::extension, program::Program, zip};
use crate::prelude::*;

const LARGEST_NOTE: u64 = 32 << 10;
const MOST_HINTS: usize = 8;

static LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(?:解[压壓]密?[码碼]|密[码碼]|口令|(?-u:\b)(?:password|passcode|pwd))[\s_:=：为為是-]+(?:["“]([^"”\r\n]{1,128})["”]|([^\s,，;；。】\])）]{1,128}))"#,
    )
    .unwrap()
});
/// Notes that may hold nothing but the password.
static NOTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:readme.*|password|pwd|解[压壓].*|密[码碼]|必[读讀]|[说說]明)(?:\.txt|\.md)?$").unwrap()
});

#[derive(Default)]
struct Hints(Vec<String>);

impl Hints {
    fn add(&mut self, value: &str) {
        if !value.is_empty() && !self.0.iter().any(|known| known == value) {
            self.0.push(value.to_owned());
        }
    }

    /// `alone` is for a text that can be the password itself.
    fn read(&mut self, text: &str, alone: bool) {
        let text = text.trim();
        let mut labelled = false;
        for found in LABEL.captures_iter(text) {
            labelled = true;
            if let Some(value) = found.get(1).or(found.get(2)) {
                self.add(value.as_str());
            }
        }
        let single = !text.contains(char::is_whitespace) && text.chars().count() <= 128 && !text.contains("://");
        if !labelled && alone && single {
            self.add(text);
        }
    }
}

fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => encoding_rs::GB18030.decode_without_bom_handling(bytes).0.into_owned(),
    }
}

/// The comment at the end of a ZIP file, without reading the rest of it.
fn zip_comment(archive: &Path) -> std::io::Result<Option<String>> {
    const RECORD: usize = 22;
    let mut file = File::open(archive)?;
    let size = file.metadata()?.len();
    let length = size.min(RECORD as u64 + u64::from(u16::MAX));
    file.seek(SeekFrom::Start(size - length))?;
    let mut tail = Vec::with_capacity(length as usize);
    file.take(length).read_to_end(&mut tail)?;
    let Some(start) = memchr::memmem::rfind(&tail, b"PK\x05\x06") else { return Ok(None) };
    let record = &tail[start..];
    if record.len() < RECORD || RECORD + usize::from(u16::from_le_bytes([record[20], record[21]])) != record.len() {
        return Ok(None);
    }
    Ok(Some(decode(&record[RECORD..])))
}

/// Notes in the archive itself. They can be readable although the Mod is locked.
fn embedded_notes(archive: &Path) -> String {
    Program::new(zip::seven_zip())
        .arguments(["x", "-so", "-y", "-r"])
        .argument(archive)
        .arguments(["*.txt", "*.md", "README"])
        .timeout(Duration::from_secs(5))
        .limit(LARGEST_NOTE as usize)
        .run()
        .map(|output| output.stdout)
        .unwrap_or_default()
}

/// Candidates from the file name, the ZIP comment, unencrypted notes in the archive and named
/// notes beside it, at most eight, most likely first.
pub fn supplied(archive: &Path) -> Result<Vec<String>> {
    let mut hints = Hints::default();
    let stem = archive.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    hints.read(&stem, false);
    let kind = extension(archive);
    if kind == "zip"
        && let Some(comment) = zip_comment(archive)?
    {
        hints.read(&comment, false);
    }
    if matches!(kind.as_str(), "zip" | "7z") {
        hints.read(&embedded_notes(archive), false);
    }
    // Only notes that belong to this package; the rest of the folder is not looked at.
    let folder = archive.parent().unwrap_or(Path::new(""));
    let own = format!("{stem}.txt");
    for name in [own.as_str(), "README.txt", "README.md", "密码.txt", "解压密码.txt", "password.txt"] {
        let file = folder.join(name);
        let small = fs::symlink_metadata(&file).is_ok_and(|data| data.is_file() && data.len() <= LARGEST_NOTE);
        let Some(contents) = small.then(|| fs::read(&file).ok()).flatten() else { continue };
        let text = decode(&contents);
        if !text.contains('\0') {
            hints.read(&text, name == own || NOTE.is_match(name));
        }
    }
    hints.0.truncate(MOST_HINTS);
    Ok(hints.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn hints_come_from_the_name_the_comment_and_the_instructions() {
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("mod【密码：示例】.zip");
        let mut writer = ::zip::ZipWriter::new(File::create(&archive).unwrap());
        writer.set_comment("password comment123").unwrap();
        writer.start_file("sample", ::zip::write::SimpleFileOptions::default()).unwrap();
        writer.write_all(b"a").unwrap();
        writer.finish().unwrap();
        fs::write(folder.path().join("README.txt"), "解压密码: notes#45").unwrap();
        assert_eq!(supplied(&archive).unwrap(), ["示例", "comment123", "notes#45"]);
    }

    #[test]
    fn a_note_can_be_the_password_but_a_link_is_not() {
        let mut hints = Hints::default();
        hints.read("just-this\r\n", true);
        hints.read("https://example.org/x", true);
        hints.read("several words", true);
        hints.read("Password = \"with space\"; pwd:second.", false);
        assert_eq!(hints.0, ["just-this", "with space", "second."]);
    }
}
