//! Texture file headers: size, pixel format and mip levels without decoding a pixel.
//!
//! DDS facts follow the public DirectX layout, a 128-byte header and an optional 20-byte
//! extension for DX10.

use std::{fs::File, io::Read};

use crate::prelude::*;

/// How a format stores pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    /// Bits per pixel.
    Plain(u32),
    /// Bytes per block of 4 × 4 pixels.
    Block(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatKind {
    /// 8 bits per channel.
    Color,
    /// More than 8 bits per channel.
    Wide,
    Float,
    Packed,
    /// Block compressed.
    Compressed,
}

/// A DXGI format a Mod texture uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    /// The `DXGI_FORMAT` number.
    pub id: u32,
    /// The DXGI name without its prefix.
    pub name: &'static str,
    pub storage: Storage,
    pub channels: u32,
    pub kind: FormatKind,
}

impl Format {
    pub fn from_id(id: u32) -> Option<&'static Self> {
        FORMATS.iter().find(|format| format.id == id)
    }
    pub fn from_name(name: &str) -> Option<&'static Self> {
        FORMATS.iter().find(|format| format.name == name)
    }
    pub fn is_srgb(&self) -> bool {
        self.name.ends_with("_SRGB")
    }
    /// Stored in blocks of 4 × 4 pixels.
    pub fn is_blocks(&self) -> bool {
        matches!(self.storage, Storage::Block(_))
    }
    /// Bytes of one level as a file stores it, without padding.
    pub fn level_bytes(&self, width: u32, height: u32, depth: u32) -> u64 {
        let (width, height, depth) = (u64::from(width), u64::from(height), u64::from(depth));
        match self.storage {
            Storage::Block(bytes) => width.div_ceil(4) * height.div_ceil(4) * u64::from(bytes) * depth,
            Storage::Plain(bits) => width * height * u64::from(bits) / 8 * depth,
        }
    }
}

const fn plain(id: u32, name: &'static str, bits: u32, channels: u32, kind: FormatKind) -> Format {
    Format { id, name, storage: Storage::Plain(bits), channels, kind }
}
const fn blocks(id: u32, name: &'static str, bytes: u32, channels: u32) -> Format {
    Format { id, name, storage: Storage::Block(bytes), channels, kind: FormatKind::Compressed }
}

pub static FORMATS: [Format; 36] = {
    use FormatKind::{Color, Float, Packed, Wide};
    [
        plain(2, "R32G32B32A32_FLOAT", 128, 4, Float),
        plain(10, "R16G16B16A16_FLOAT", 64, 4, Float),
        plain(11, "R16G16B16A16_UNORM", 64, 4, Wide),
        plain(24, "R10G10B10A2_UNORM", 32, 4, Wide),
        plain(26, "R11G11B10_FLOAT", 32, 3, Float),
        plain(28, "R8G8B8A8_UNORM", 32, 4, Color),
        plain(29, "R8G8B8A8_UNORM_SRGB", 32, 4, Color),
        plain(34, "R16G16_FLOAT", 32, 2, Float),
        plain(35, "R16G16_UNORM", 32, 2, Wide),
        plain(41, "R32_FLOAT", 32, 1, Float),
        plain(49, "R8G8_UNORM", 16, 2, Color),
        plain(54, "R16_FLOAT", 16, 1, Float),
        plain(56, "R16_UNORM", 16, 1, Wide),
        plain(61, "R8_UNORM", 8, 1, Color),
        plain(65, "A8_UNORM", 8, 1, Color),
        blocks(71, "BC1_UNORM", 8, 4),
        blocks(72, "BC1_UNORM_SRGB", 8, 4),
        blocks(74, "BC2_UNORM", 16, 4),
        blocks(75, "BC2_UNORM_SRGB", 16, 4),
        blocks(77, "BC3_UNORM", 16, 4),
        blocks(78, "BC3_UNORM_SRGB", 16, 4),
        blocks(80, "BC4_UNORM", 8, 1),
        blocks(81, "BC4_SNORM", 8, 1),
        blocks(83, "BC5_UNORM", 16, 2),
        blocks(84, "BC5_SNORM", 16, 2),
        plain(85, "B5G6R5_UNORM", 16, 3, Packed),
        plain(86, "B5G5R5A1_UNORM", 16, 4, Packed),
        plain(87, "B8G8R8A8_UNORM", 32, 4, Color),
        plain(88, "B8G8R8X8_UNORM", 32, 3, Color),
        plain(91, "B8G8R8A8_UNORM_SRGB", 32, 4, Color),
        plain(93, "B8G8R8X8_UNORM_SRGB", 32, 3, Color),
        blocks(95, "BC6H_UF16", 16, 3),
        blocks(96, "BC6H_SF16", 16, 3),
        blocks(98, "BC7_UNORM", 16, 4),
        blocks(99, "BC7_UNORM_SRGB", 16, 4),
        plain(115, "B4G4R4A4_UNORM", 16, 4, Packed),
    ]
};
/// Why a header does not describe a texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderError {
    /// The file does not begin like its extension says, or its sizes make no sense.
    Malformed,
    /// Not a kind of file that is read here.
    Unsupported,
}

/// What a DDS header says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DdsHeader {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub mips: u32,
    pub array_size: u32,
    /// 6 for a cube, 1 for anything else but an incomplete legacy cube.
    pub faces: u32,
    /// Nothing for a format we do not know.
    pub format: Option<&'static Format>,
    /// Where the pixels begin.
    pub header_bytes: u32,
    /// The file ends before the pixels the header promises.
    pub truncated: bool,
}

impl DdsHeader {
    pub fn is_cube(&self) -> bool {
        self.faces == 6
    }
    /// A cube, an array or a volume rather than one picture.
    pub fn is_layered(&self) -> bool {
        self.faces > 1 || self.array_size > 1 || self.depth > 1
    }
    /// Bytes of every level, face and slice, the size a loader uploads.
    pub fn data_bytes(&self) -> u64 {
        self.format.map_or(0, |format| {
            texture_bytes(format, self.width, self.height, self.depth, self.mips) * u64::from(self.array_size) * u64::from(self.faces)
        })
    }
}

/// The header of any picture a Mod uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Header {
    Dds(DdsHeader),
    Png { width: u32, height: u32 },
    Jpg { width: u32, height: u32 },
}

pub const DDS_HEADER_BYTES: usize = 128;
/// Enough of a file for [`parse_dds`].
pub const DDS_HEAD: usize = DDS_HEADER_BYTES + 20;
const MAX_DIMENSION: u32 = 65536;

/// The levels down to one pixel.
pub fn full_chain(width: u32, height: u32, depth: u32) -> u32 {
    width.max(height).max(depth).max(1).ilog2() + 1
}

/// Bytes of a texture with all its levels.
pub fn texture_bytes(format: &Format, width: u32, height: u32, depth: u32, mips: u32) -> u64 {
    let at = |size: u32, level: u32| size.checked_shr(level).unwrap_or(0).max(1);
    (0..mips).map(|level| format.level_bytes(at(width, level), at(height, level), at(depth, level))).sum()
}

mod flags {
    pub const MIP_COUNT: u32 = 0x20000;
    pub const ALPHA_PIXELS: u32 = 0x1;
    pub const ALPHA: u32 = 0x2;
    pub const FOUR_CC: u32 = 0x4;
    pub const RGB: u32 = 0x40;
    pub const LUMINANCE: u32 = 0x20000;
    pub const CUBE: u32 = 0x200;
    pub const VOLUME: u32 = 0x200000;
    pub const DX10_CUBE: u32 = 0x4;
}

/// Legacy codes, as text or as the `D3DFORMAT` number some writers store there.
fn four_cc_format(code: [u8; 4]) -> u32 {
    match &code {
        b"DXT1" => 71,
        b"DXT2" | b"DXT3" => 74,
        b"DXT4" | b"DXT5" => 77,
        b"ATI1" | b"BC4U" => 80,
        b"BC4S" => 81,
        b"ATI2" | b"BC5U" => 83,
        b"BC5S" => 84,
        _ => match u32::from_le_bytes(code) {
            36 => 11,
            111 => 54,
            112 => 34,
            113 => 10,
            114 => 41,
            116 => 2,
            _ => 0,
        },
    }
}

/// The format an uncompressed legacy pixel layout stands for, or 0.
fn mask_format(flags: u32, bits: u32, [r, g, b, a]: [u32; 4]) -> u32 {
    if flags & flags::RGB != 0 {
        match (bits, r, g, b) {
            (32, 0xff, 0xff00, 0xff0000) => return 28,
            (32, 0xff0000, 0xff00, 0xff) => return if a != 0 { 87 } else { 88 },
            (32, 0xffff, 0xffff0000, _) => return 35,
            (32, 0x3ff, 0xffc00, 0x3ff00000) => return 24,
            (16, 0xf800, 0x7e0, 0x1f) => return 85,
            (16, 0x7c00, 0x3e0, 0x1f) => return 86,
            (16, 0xf00, 0xf0, 0xf) => return 115,
            _ => {}
        }
    }
    if flags & flags::LUMINANCE != 0 {
        match bits {
            8 => return 61,
            16 => return if flags & flags::ALPHA_PIXELS != 0 { 49 } else { 56 },
            _ => {}
        }
    }
    if flags & flags::ALPHA != 0 && bits == 8 { 65 } else { 0 }
}

/// Reads the beginning of a DDS file, [`DDS_HEAD`] bytes or what there is of them.
pub fn parse_dds(header: &[u8], file_size: u64) -> Result<DdsHeader, HeaderError> {
    let malformed = Err(HeaderError::Malformed);
    if header.len() < DDS_HEADER_BYTES || !header.starts_with(b"DDS ") {
        return malformed;
    }
    let word = |offset: usize| u32::from_le_bytes(header[offset..offset + 4].try_into().unwrap_or_default());
    if word(4) != 124 || word(76) != 32 {
        return malformed;
    }
    let (height, width, caps) = (word(12), word(16), word(112));
    let mut depth = if caps & flags::VOLUME != 0 { word(24).max(1) } else { 1 };
    let mips = if word(8) & flags::MIP_COUNT != 0 || word(28) > 1 { word(28).max(1) } else { 1 };
    let pixel_flags = word(80);
    let code: [u8; 4] = header[84..88].try_into().unwrap_or_default();
    let four_cc = pixel_flags & flags::FOUR_CC != 0;
    let (mut array_size, mut faces, mut header_bytes) = (1, 1, DDS_HEADER_BYTES);
    let format = if four_cc && &code == b"DX10" {
        if header.len() < DDS_HEAD {
            return malformed;
        }
        header_bytes = DDS_HEAD;
        array_size = word(140);
        let dimension = word(132);
        if array_size == 0 || !(2..=4).contains(&dimension) {
            return malformed;
        }
        if word(136) & flags::DX10_CUBE != 0 {
            faces = 6;
        }
        if dimension != 4 {
            depth = 1;
        }
        word(128)
    } else {
        if caps & flags::CUBE != 0 {
            faces = (caps >> 10 & 0x3f).count_ones();
            if faces == 0 {
                return malformed;
            }
        }
        if four_cc { four_cc_format(code) } else { mask_format(pixel_flags, word(88), [word(92), word(96), word(100), word(104)]) }
    };
    let sane = (1..=MAX_DIMENSION).contains(&width) && (1..=MAX_DIMENSION).contains(&height) && depth <= 2048 && array_size <= 2048;
    if !sane || mips > full_chain(width, height, depth) {
        return malformed;
    }
    let format = Format::from_id(format);
    let mut info =
        DdsHeader { width, height, depth, mips, array_size, faces, format, header_bytes: header_bytes as u32, truncated: false };
    info.truncated = file_size < u64::from(info.header_bytes) + info.data_bytes();
    Ok(info)
}

fn picture(width: u32, height: u32) -> Option<(u32, u32)> {
    ((1..=MAX_DIMENSION).contains(&width) && (1..=MAX_DIMENSION).contains(&height)).then_some((width, height))
}

/// Reads the first 24 bytes of a PNG.
pub fn parse_png(header: &[u8]) -> Option<(u32, u32)> {
    if header.len() < 24 || !header.starts_with(b"\x89PNG\r\n\x1a\n") || &header[12..16] != b"IHDR" {
        return None;
    }
    let word = |offset: usize| u32::from_be_bytes(header[offset..offset + 4].try_into().unwrap_or_default());
    picture(word(16), word(20))
}

/// Walks JPEG markers up to the frame header. `Ok(None)` when the bytes end before it.
pub fn parse_jpeg(bytes: &[u8]) -> Result<Option<(u32, u32)>, HeaderError> {
    if !bytes.starts_with(&[0xff, 0xd8]) || bytes.len() < 4 {
        return Err(HeaderError::Malformed);
    }
    let pair = |offset: usize| u32::from(bytes[offset]) << 8 | u32::from(bytes[offset + 1]);
    let mut offset = 2;
    while offset + 4 <= bytes.len() {
        if bytes[offset] != 0xff {
            return Err(HeaderError::Malformed);
        }
        match bytes[offset + 1] {
            0xff => offset += 1,
            0x01 | 0xd0..=0xd8 => offset += 2,
            0xd9 | 0xda => return Err(HeaderError::Malformed),
            marker => {
                let length = pair(offset + 2);
                if length < 2 {
                    return Err(HeaderError::Malformed);
                }
                if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
                    if offset + 9 > bytes.len() {
                        return Ok(None);
                    }
                    let (height, width) = (pair(offset + 5), pair(offset + 7));
                    return if width > 0 && height > 0 { Ok(Some((width, height))) } else { Err(HeaderError::Malformed) };
                }
                offset += 2 + length as usize;
            }
        }
    }
    Ok(None)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureKind {
    Dds,
    Png,
    Jpg,
}

impl TextureKind {
    /// By the extension; nothing for other files.
    pub fn of(file: &Path) -> Option<Self> {
        let extension = file.extension()?.to_str()?;
        [("dds", Self::Dds), ("png", Self::Png), ("jpg", Self::Jpg), ("jpeg", Self::Jpg)]
            .into_iter()
            .find_map(|(name, kind)| name.eq_ignore_ascii_case(extension).then_some(kind))
    }
}

fn read_head(file: &mut File, length: usize) -> std::io::Result<Vec<u8>> {
    let mut head = Vec::with_capacity(length);
    file.take(length as u64).read_to_end(&mut head)?;
    Ok(head)
}

/// Reads just enough of a file to describe it. The outer error is one of the disk.
pub fn read_header(path: &Path, size: u64) -> std::io::Result<Result<Header, HeaderError>> {
    let Some(kind) = TextureKind::of(path) else { return Ok(Err(HeaderError::Unsupported)) };
    let mut file = File::open(path)?;
    match kind {
        TextureKind::Dds => Ok(parse_dds(&read_head(&mut file, DDS_HEAD)?, size).map(Header::Dds)),
        TextureKind::Png => {
            let picture = parse_png(&read_head(&mut file, 24)?).ok_or(HeaderError::Malformed);
            Ok(picture.map(|(width, height)| Header::Png { width, height }))
        }
        TextureKind::Jpg => {
            // The frame header can sit behind large blocks of metadata.
            let mut head = Vec::new();
            for length in [64 << 10, 256 << 10, 1 << 20, 4 << 20] {
                head.extend(read_head(&mut file, length - head.len())?);
                match parse_jpeg(&head) {
                    Ok(None) if head.len() == length => {}
                    Ok(None) => break,
                    Ok(Some((width, height))) => return Ok(Ok(Header::Jpg { width, height })),
                    Err(error) => return Ok(Err(error)),
                }
            }
            Ok(Err(HeaderError::Malformed))
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[derive(Clone, Copy)]
    pub(crate) struct Dds {
        pub width: u32,
        pub height: u32,
        pub mips: u32,
        /// A DXGI name for a DX10 header, or a legacy code of four letters.
        pub format: &'static str,
        pub array_size: u32,
        pub cube: bool,
        pub caps: u32,
    }

    impl Dds {
        pub(crate) fn new(format: &'static str, width: u32, height: u32, mips: u32) -> Self {
            Self { width, height, mips, format, array_size: 1, cube: false, caps: 0 }
        }

        /// A whole file, its pixels zero.
        pub(crate) fn file(self) -> Vec<u8> {
            let mut bytes = vec![0; DDS_HEAD];
            let mut word = |offset: usize, value: u32| bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            word(0, u32::from_le_bytes(*b"DDS "));
            word(4, 124);
            word(8, 0x1007 | if self.mips > 1 { flags::MIP_COUNT } else { 0 });
            word(12, self.height);
            word(16, self.width);
            word(28, self.mips);
            word(76, 32);
            word(80, flags::FOUR_CC);
            word(112, self.caps);
            if let Some(format) = Format::from_name(self.format) {
                word(84, u32::from_le_bytes(*b"DX10"));
                word(128, format.id);
                word(132, 3);
                word(136, if self.cube { flags::DX10_CUBE } else { 0 });
                word(140, self.array_size);
            } else {
                word(84, u32::from_le_bytes(self.format.as_bytes().try_into().unwrap()));
                bytes.truncate(DDS_HEADER_BYTES);
            }
            let info = parse_dds(&bytes, u64::MAX).unwrap();
            bytes.resize(info.header_bytes as usize + info.data_bytes() as usize, 0);
            bytes
        }
    }

    fn parse(file: &[u8]) -> Result<DdsHeader, HeaderError> {
        parse_dds(&file[..file.len().min(DDS_HEAD)], file.len() as u64)
    }

    #[test]
    fn dds_headers_give_format_levels_and_bytes() {
        let bc7 = parse(&Dds::new("BC7_UNORM_SRGB", 2048, 1024, 12).file()).unwrap();
        assert_eq!((bc7.width, bc7.height, bc7.mips, bc7.format.unwrap().name), (2048, 1024, 12, "BC7_UNORM_SRGB"));
        // 2048 × 1024 at a byte per pixel, a third more for the chain, small levels rounded up to blocks.
        assert_eq!(bc7.data_bytes(), 2_796_240);
        let dxt = parse(&Dds::new("DXT5", 64, 64, 1).file()).unwrap();
        assert_eq!((dxt.format.unwrap().name, dxt.header_bytes, dxt.data_bytes()), ("BC3_UNORM", 128, 4096));
        let cube = parse(&Dds { cube: true, array_size: 2, ..Dds::new("BC7_UNORM", 16, 16, 1) }.file()).unwrap();
        assert!(cube.is_cube() && cube.is_layered());
        assert_eq!(cube.data_bytes(), 256 * 12);
        let legacy_cube = parse(&Dds { caps: 0xfe00, ..Dds::new("DXT1", 8, 8, 1) }.file()).unwrap();
        assert_eq!((legacy_cube.faces, legacy_cube.data_bytes()), (6, 32 * 6));
    }

    #[test]
    fn legacy_masks_name_their_format() {
        let mut file = Dds::new("DXT1", 4, 4, 1).file();
        file.resize(DDS_HEADER_BYTES + 64, 0);
        for (offset, value) in [(80, flags::RGB), (88, 32), (92, 0xff0000), (96, 0xff00), (100, 0xff), (104, 0xff000000)] {
            file[offset..offset + 4].copy_from_slice(&u32::to_le_bytes(value));
        }
        assert_eq!(parse(&file).unwrap().format.unwrap().name, "B8G8R8A8_UNORM");
        for (offset, value) in [(88, 16), (92, 0xf00), (96, 0xf0), (100, 0xf)] {
            file[offset..offset + 4].copy_from_slice(&u32::to_le_bytes(value));
        }
        assert_eq!(parse(&file).unwrap().format.unwrap().name, "B4G4R4A4_UNORM");
    }

    #[test]
    fn nonsense_is_malformed_and_a_short_file_truncated() {
        let file = Dds::new("BC7_UNORM", 64, 64, 1).file();
        assert!(parse(&file[..file.len() - 1]).unwrap().truncated);
        assert_eq!(parse(b"DDS "), Err(HeaderError::Malformed));
        let mut many = file.clone();
        many[8..12].copy_from_slice(&(0x1007 | flags::MIP_COUNT).to_le_bytes());
        many[28] = 9;
        assert_eq!(parse(&many), Err(HeaderError::Malformed));
        let mut unknown = file;
        unknown[128] = 200;
        let info = parse(&unknown).unwrap();
        assert!(info.format.is_none() && !info.truncated);
    }

    #[test]
    fn pictures_give_their_size() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 4, 0, 0, 0, 2, 0]);
        assert_eq!(parse_png(&png), Some((1024, 512)));
        let mut jpg = vec![0xff, 0xd8, 0xff, 0xe1, 0, 8, 1, 2, 3, 4, 5, 6];
        assert_eq!(parse_jpeg(&jpg), Ok(None));
        jpg.extend([0xff, 0xc2, 0, 17, 8, 2, 0, 4, 0, 3]);
        assert_eq!(parse_jpeg(&jpg), Ok(Some((1024, 512))));
        assert_eq!(parse_jpeg(&[0xff, 0xd8, 0xff, 0xda, 0, 2]), Err(HeaderError::Malformed));
    }
}
