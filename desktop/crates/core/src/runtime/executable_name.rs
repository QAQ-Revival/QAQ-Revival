//! The names a program shows in its version resource, edited in place.
//!
//! Only the text of four fields and its length change. Offsets, code, icons, the manifest and
//! what a one-file launcher appended stay as they are.

use crate::prelude::*;

const NAME_FIELDS: [&str; 4] = ["FileDescription", "ProductName", "InternalName", "OriginalFilename"];
const VERSION_RESOURCE: u32 = 16;
const SUBDIRECTORY: u32 = 0x8000_0000;

/// Where a name is in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameField {
    pub key: String,
    header: usize,
    value: usize,
    /// Bytes from the text to the end of its block.
    length: usize,
    /// How many characters fit, without the terminator.
    capacity: usize,
}

struct Reader<'a> {
    bytes: &'a [u8],
}

fn align(offset: usize) -> usize {
    offset.next_multiple_of(4)
}

impl Reader<'_> {
    fn check(&self, offset: usize, length: usize, limit: usize) -> Result<()> {
        ensure!(offset.checked_add(length).is_some_and(|end| end <= limit), t!("backend.executableName.corruptVersionResource"));
        Ok(())
    }
    fn u16(&self, offset: usize) -> Result<usize> {
        self.check(offset, 2, self.bytes.len())?;
        Ok(u16::from_le_bytes([self.bytes[offset], self.bytes[offset + 1]]).into())
    }
    fn u32(&self, offset: usize) -> Result<u32> {
        self.check(offset, 4, self.bytes.len())?;
        Ok(u32::from_le_bytes(self.bytes[offset..offset + 4].try_into().unwrap_or_default()))
    }
}

struct Section {
    address: usize,
    size: usize,
    offset: usize,
}

struct Resources<'a> {
    reader: Reader<'a>,
    sections: Vec<Section>,
    base: usize,
    limit: usize,
    fields: Vec<NameField>,
}

/// The name fields of a program. Empty for a file that is not one or has no version resource.
pub fn name_fields(bytes: &[u8]) -> Result<Vec<NameField>> {
    if bytes.len() < 64 || !bytes.starts_with(b"MZ") {
        return Ok(Vec::new());
    }
    let reader = Reader { bytes };
    let header = reader.u32(60)? as usize;
    reader.check(header, 24, bytes.len())?;
    ensure!(&bytes[header..header + 4] == b"PE\0\0", t!("backend.executableName.invalidPeHeader"));
    let optional = header + 24;
    let optional_size = reader.u16(header + 20)?;
    reader.check(optional, optional_size, bytes.len())?;
    let directories = optional
        + match reader.u16(optional)? {
            0x10b => 96,
            0x20b => 112,
            _ => bail!(t!("backend.executableName.unsupportedPeFormat")),
        };
    reader.check(directories, 24, optional + optional_size)?;
    let (address, size) = (reader.u32(directories + 16)? as usize, reader.u32(directories + 20)? as usize);
    if address == 0 || size == 0 {
        return Ok(Vec::new());
    }
    let sections = (0..reader.u16(header + 6)?)
        .map(|index| {
            let entry = optional + optional_size + index * 40;
            Ok(Section {
                address: reader.u32(entry + 12)? as usize,
                size: reader.u32(entry + 16)? as usize,
                offset: reader.u32(entry + 20)? as usize,
            })
        })
        .collect::<Result<_>>()?;
    let mut resources = Resources { reader, sections, base: 0, limit: 0, fields: Vec::new() };
    resources.base = resources.file_offset(address, size)?;
    resources.limit = resources.base + size;
    resources.directory(0, 0)?;
    Ok(resources.fields)
}

impl Resources<'_> {
    fn file_offset(&self, address: usize, length: usize) -> Result<usize> {
        let section = self
            .sections
            .iter()
            .find(|section| address >= section.address && address - section.address + length <= section.size)
            .with_context(|| t!("backend.executableName.invalidVersionAddress"))?;
        let offset = section.offset + address - section.address;
        self.reader.check(offset, length, self.reader.bytes.len())?;
        Ok(offset)
    }

    /// Type, name and language, one level each. The leaves point at version blocks.
    fn directory(&mut self, relative: usize, depth: usize) -> Result<()> {
        let directory = self.base + relative;
        self.reader.check(directory, 16, self.limit)?;
        let count = self.reader.u16(directory + 12)? + self.reader.u16(directory + 14)?;
        self.reader.check(directory + 16, count * 8, self.limit)?;
        for entry in (0..count).map(|index| directory + 16 + index * 8) {
            if depth == 0 && self.reader.u32(entry)? != VERSION_RESOURCE {
                continue;
            }
            let target = self.reader.u32(entry + 4)?;
            if target & SUBDIRECTORY != 0 {
                ensure!(depth < 2, t!("backend.executableName.invalidVersionDirectory"));
                self.directory((target & !SUBDIRECTORY) as usize, depth + 1)?;
            } else {
                ensure!(depth == 2, t!("backend.executableName.invalidVersionDepth"));
                let data = self.base + target as usize;
                self.reader.check(data, 16, self.limit)?;
                let length = self.reader.u32(data + 4)? as usize;
                let start = self.file_offset(self.reader.u32(data)? as usize, length)?;
                self.version(start, start + length, 0, false)?;
            }
        }
        Ok(())
    }

    /// One block of the version tree. `strings` is set below `StringFileInfo`.
    fn version(&mut self, start: usize, end: usize, depth: usize, strings: bool) -> Result<()> {
        self.reader.check(start, 6, end)?;
        let size = self.reader.u16(start)?;
        let value_length = self.reader.u16(start + 2)?;
        let text = self.reader.u16(start + 4)? == 1;
        self.reader.check(start, size, end)?;
        ensure!(size >= 8 && depth <= 4, t!("backend.executableName.invalidVersionStructure"));
        let end = start + size;
        let mut cursor = start + 6;
        while cursor + 2 <= end && self.reader.u16(cursor)? != 0 {
            cursor += 2;
        }
        self.reader.check(cursor, 2, end)?;
        let key = encoding_rs::UTF_16LE.decode_without_bom_handling(&self.reader.bytes[start + 6..cursor]).0.into_owned();
        let value = align(cursor + 2);
        let value_bytes = value_length * if text { 2 } else { 1 };
        // Some one-file launchers count the length of a string in bytes. Windows accepts them;
        // the enclosing block bounds those values.
        self.reader.check(value, if depth == 3 && text { value_length } else { value_bytes }, end)?;
        if strings && depth == 3 && text && NAME_FIELDS.contains(&key.as_str()) {
            let length = end - value;
            self.fields.push(NameField { key, header: start, value, length, capacity: (length / 2).saturating_sub(1) });
            return Ok(());
        }
        // Strings are leaves; the padding behind them is not another block.
        if depth >= 3 {
            return Ok(());
        }
        let strings = strings || depth == 1 && key == "StringFileInfo";
        let mut child = align(value + value_bytes);
        while child + 6 <= end {
            let size = self.reader.u16(child)?;
            if size == 0 {
                break;
            }
            self.version(child, end, depth + 1, strings)?;
            child = align(child + size);
        }
        Ok(())
    }
}

/// Version strings are usually near the end of the program. No byte before the first
/// block (including its length field) is modified by write_name.
pub(super) fn unchanged_prefix(fields: &[NameField], length: usize) -> usize {
    fields.iter().map(|field| field.header).min().unwrap_or(length)
}

fn suffix(field: &NameField) -> &'static str {
    if field.key == "OriginalFilename" { ".exe" } else { "" }
}

/// The longest name every field has room for, at most 25 characters.
pub fn name_length(fields: &[NameField]) -> Result<usize> {
    let length = fields.iter().map(|field| field.capacity.saturating_sub(suffix(field).len())).fold(25, usize::min);
    ensure!(length >= 9, t!("backend.executableName.nameResourceTooShort"));
    Ok(length)
}

pub fn write_name(bytes: &mut [u8], fields: &[NameField], name: &str) -> Result<()> {
    for field in fields {
        let text: Vec<u16> = name.encode_utf16().chain(suffix(field).encode_utf16()).collect();
        ensure!(text.len() <= field.capacity, t!("backend.executableName.randomNameTooLong"));
        let value = &mut bytes[field.value..field.value + field.length];
        value.fill(0);
        for (target, unit) in value.chunks_exact_mut(2).zip(&text) {
            target.copy_from_slice(&unit.to_le_bytes());
        }
        let length = u16::try_from(text.len() + 1)?.to_le_bytes();
        bytes[field.header + 2..field.header + 4].copy_from_slice(&length);
    }
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn put16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
    fn put32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn block(key: &str, value: &[u8], value_length: usize, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
        let mut bytes = vec![0; 6];
        bytes.extend(key.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        bytes.resize(align(bytes.len()), 0);
        bytes.extend(value);
        for child in children {
            bytes.resize(align(bytes.len()), 0);
            bytes.extend(child);
        }
        let size = bytes.len() as u16;
        put16(&mut bytes, 0, size);
        put16(&mut bytes, 2, value_length as u16);
        put16(&mut bytes, 4, text.into());
        bytes
    }

    /// A 64-bit program that is nothing but a version resource and a payload behind it.
    /// `in_bytes` counts string lengths in bytes, as some launchers do.
    pub(in crate::runtime) fn program(product: &str, in_bytes: bool) -> Vec<u8> {
        let string = |key: &str, text: &str| {
            let mut value: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            let units = value.len() / 2;
            value.resize(80, 0);
            block(key, &value, if in_bytes { units * 2 } else { units }, true, &[])
        };
        let strings = [
            string("CompanyName", "QAQ-Revival"),
            string("FileDescription", product),
            string("InternalName", product),
            string("OriginalFilename", &format!("{product}.exe")),
            string("ProductName", product),
        ];
        let table = block("040904B0", &[], 0, true, &strings);
        let info = block("StringFileInfo", &[], 0, true, &[table]);
        let resource = block("VS_VERSION_INFO", &[7; 52], 52, false, &[info]);
        assert!(resource.len() < 1400);

        let mut bytes = vec![0; 2048];
        bytes[..2].copy_from_slice(b"MZ");
        put32(&mut bytes, 60, 128);
        bytes[128..132].copy_from_slice(b"PE\0\0");
        put16(&mut bytes, 134, 1);
        put16(&mut bytes, 148, 240);
        put16(&mut bytes, 152, 0x20b);
        put32(&mut bytes, 280, 0x1000);
        put32(&mut bytes, 284, 1536);
        put32(&mut bytes, 404, 0x1000);
        put32(&mut bytes, 408, 1536);
        put32(&mut bytes, 412, 512);
        for (offset, id, target) in [(512, 16, 24 | SUBDIRECTORY), (536, 1, 48 | SUBDIRECTORY), (560, 1033, 72)] {
            put16(&mut bytes, offset + 14, 1);
            put32(&mut bytes, offset + 16, id);
            put32(&mut bytes, offset + 20, target);
        }
        put32(&mut bytes, 584, 0x1000 + 96);
        put32(&mut bytes, 588, resource.len() as u32);
        bytes[608..608 + resource.len()].copy_from_slice(&resource);
        bytes.extend(b"launcher payload must survive");
        bytes
    }

    pub(in crate::runtime) fn names(bytes: &[u8]) -> Vec<(String, String)> {
        let fields = name_fields(bytes).unwrap();
        let text = |field: &NameField| {
            let units: Vec<u16> =
                bytes[field.value..field.value + field.length].chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
            String::from_utf16_lossy(&units).trim_end_matches('\0').to_owned()
        };
        fields.iter().map(|field| (field.key.clone(), text(field))).collect()
    }

    #[test]
    fn only_the_four_names_and_their_lengths_change() {
        for in_bytes in [false, true] {
            let original = program("XXMI Launcher", in_bytes);
            let fields = name_fields(&original).unwrap();
            assert_eq!(fields.len(), 4);
            assert_eq!(name_length(&fields).unwrap(), 25);
            let mut changed = original.clone();
            write_name(&mut changed, &fields, "r0123456789").unwrap();
            assert_eq!(changed.len(), original.len());
            for (key, text) in names(&changed) {
                assert_eq!(text, if key == "OriginalFilename" { "r0123456789.exe" } else { "r0123456789" });
            }
            for field in &fields {
                changed[field.header + 2..field.header + 4].copy_from_slice(&original[field.header + 2..field.header + 4]);
                let range = field.value..field.value + field.length;
                changed[range.clone()].copy_from_slice(&original[range]);
            }
            assert_eq!(changed, original);
        }
    }

    #[test]
    fn a_file_without_names_is_left_alone_and_a_damaged_one_refused() {
        assert_eq!(name_fields(b"original executable bytes").unwrap(), []);
        assert_eq!(name_length(&[]).unwrap(), 25);
        let mut damaged = program("QAQ-Revival", false);
        put32(&mut damaged, 588, 40_000);
        assert!(name_fields(&damaged).is_err());
    }
}
