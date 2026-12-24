//! The small settings files EFMR reads beside its DLL: one section of `name=value` lines in at most
//! 4096 bytes. The runtime drops a whole file for a single line it does not know, and people edit
//! them by hand, so a change touches only the value it is about, and a file that cannot be read back
//! completely is never replaced.

use std::{collections::HashMap, fs, path::Path};

/// The runtime counts the entire UTF-8 file, a byte order mark included.
pub(super) const MAX_BYTES: usize = 4096;

pub(super) enum Contents {
    Missing,
    /// Not a plain text file of a size the runtime reads.
    Unusable,
    Lines(Vec<String>),
}

pub(super) fn read(file: &Path) -> Contents {
    match fs::symlink_metadata(file) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Contents::Missing,
        Ok(data) if data.is_file() && data.len() <= MAX_BYTES as u64 => {}
        _ => return Contents::Unusable,
    }
    let text = fs::read(file).ok().filter(|bytes| bytes.len() <= MAX_BYTES && !bytes.contains(&0));
    match text.map(String::from_utf8) {
        Some(Ok(text)) => Contents::Lines(text.split('\n').map(str::to_owned).collect()),
        _ => Contents::Unusable,
    }
}

pub(super) struct Entry<'a> {
    pub line: usize,
    pub name: &'a str,
    pub value: &'a str,
}

/// The entries of the only section. Nothing when there is anything beside it, comments apart.
pub(super) fn entries<'a>(lines: &'a [String], section: &str) -> Option<Vec<Entry<'a>>> {
    const BLANK: [char; 3] = [' ', '\t', '\r'];
    let mut entries = Vec::new();
    let mut inside = false;
    for (index, line) in lines.iter().enumerate() {
        let text = if index == 0 { line.strip_prefix('\u{feff}').unwrap_or(line) } else { line }.trim_matches(BLANK);
        if text.is_empty() || text.starts_with([';', '#']) {
            continue;
        }
        if !inside {
            if text != section {
                return None;
            }
            inside = true;
            continue;
        }
        let (name, value) = text.split_once('=')?;
        entries.push(Entry { line: index, name: name.trim_end_matches(BLANK), value: value.trim_start_matches(BLANK) });
    }
    inside.then_some(entries)
}

/// The part of a line that is the value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Extent {
    /// Up to the next blank.
    Word,
    /// Up to the end of the line. `ctrl f8` is one value.
    Line,
}

/// An existing file with the line of each of its entries.
#[derive(Clone, Debug, Default)]
pub(super) struct Document {
    pub lines: Vec<String>,
    pub positions: HashMap<String, usize>,
}

impl Document {
    /// Changes a value in place, or adds the entry at the end with the line ending of the first line.
    pub fn set(&mut self, name: &str, value: &str, extent: Extent) {
        let Some(&index) = self.positions.get(name) else {
            let ending = if self.lines.first().is_some_and(|line| line.ends_with('\r')) { "\r" } else { "" };
            let last = self.lines.len().saturating_sub(1);
            if self.lines.last().is_some_and(String::is_empty) {
                self.lines.insert(last, format!("{name}={value}{ending}"));
            } else {
                self.lines.push(format!("{name}={value}"));
            }
            return;
        };
        let line = &mut self.lines[index];
        let Some(equals) = line.find('=') else { return };
        let start = line.len() - line[equals + 1..].trim_start_matches([' ', '\t']).len();
        let length = match extent {
            Extent::Word => line[start..].find(char::is_whitespace).unwrap_or(line.len() - start),
            Extent::Line => line[start..].trim_end_matches([' ', '\t', '\r']).len(),
        };
        line.replace_range(start..start + length, value);
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }
}

/// A file made from nothing.
pub(super) fn new_text<'a>(section: &str, entries: impl IntoIterator<Item = (&'a str, String)>) -> String {
    let mut text = format!("{section}\r\n");
    for (name, value) in entries {
        text.push_str(&format!("{name}={value}\r\n"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(text: &str) -> Document {
        let lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
        let positions = entries(&lines, "[native]").unwrap().iter().map(|entry| (entry.name.to_owned(), entry.line)).collect();
        Document { lines, positions }
    }

    #[test]
    fn a_change_keeps_comments_spacing_and_line_endings() {
        let mut file = document("\u{feff}; mine\r\n[native]\r\n  hud_key =  ctrl f8\t \r\n# end\r\nmenu=on\r\n");
        file.set("hud_key", "f7", Extent::Line);
        file.set("menu", "off", Extent::Word);
        file.set("glow", "on", Extent::Line);
        assert_eq!(file.text(), "\u{feff}; mine\r\n[native]\r\n  hud_key =  f7\t \r\n# end\r\nmenu=off\r\nglow=on\r\n");
        let mut open = document("[native]\nmenu=on");
        open.set("glow", "on", Extent::Line);
        assert_eq!(open.text(), "[native]\nmenu=on\nglow=on");
    }

    #[test]
    fn anything_beside_the_section_is_refused() {
        let read = |text: &str| entries(&text.split('\n').map(str::to_owned).collect::<Vec<_>>(), "[uid]").map(|found| found.len());
        assert_eq!(read("[uid]\r\nmenu = hide\r\n; x\r\n"), Some(1));
        for refused in ["", "menu=hide\n", "[uid]\nmenu\n", "[uid]\n[uid]\n", "[other]\nmenu=hide", "[uid]\n[names]\nmenu=hide"] {
            assert_eq!(read(refused), None, "{refused}");
        }
    }
}
