"use strict";

// Texture file headers: size, pixel format and mip levels without decoding a single pixel.
// DDS facts follow the public DirectX layout (124-byte header, optional 20-byte DX10 extension).
const fs = require("node:fs");

// DXGI formats a Mod texture uses. `bits` is per pixel for plain formats, `block` is bytes per 4x4 block.
const FORMATS = new Map([
  [2, { name: "R32G32B32A32_FLOAT", bits: 128, channels: 4, kind: "float" }],
  [10, { name: "R16G16B16A16_FLOAT", bits: 64, channels: 4, kind: "float" }],
  [11, { name: "R16G16B16A16_UNORM", bits: 64, channels: 4, kind: "wide" }],
  [24, { name: "R10G10B10A2_UNORM", bits: 32, channels: 4, kind: "wide" }],
  [26, { name: "R11G11B10_FLOAT", bits: 32, channels: 3, kind: "float" }],
  [28, { name: "R8G8B8A8_UNORM", bits: 32, channels: 4, kind: "color" }],
  [29, { name: "R8G8B8A8_UNORM_SRGB", bits: 32, channels: 4, kind: "color", srgb: true }],
  [34, { name: "R16G16_FLOAT", bits: 32, channels: 2, kind: "float" }],
  [35, { name: "R16G16_UNORM", bits: 32, channels: 2, kind: "wide" }],
  [41, { name: "R32_FLOAT", bits: 32, channels: 1, kind: "float" }],
  [49, { name: "R8G8_UNORM", bits: 16, channels: 2, kind: "color" }],
  [54, { name: "R16_FLOAT", bits: 16, channels: 1, kind: "float" }],
  [56, { name: "R16_UNORM", bits: 16, channels: 1, kind: "wide" }],
  [61, { name: "R8_UNORM", bits: 8, channels: 1, kind: "color" }],
  [65, { name: "A8_UNORM", bits: 8, channels: 1, kind: "color" }],
  [71, { name: "BC1_UNORM", block: 8, channels: 4, kind: "bc" }],
  [72, { name: "BC1_UNORM_SRGB", block: 8, channels: 4, kind: "bc", srgb: true }],
  [74, { name: "BC2_UNORM", block: 16, channels: 4, kind: "bc" }],
  [75, { name: "BC2_UNORM_SRGB", block: 16, channels: 4, kind: "bc", srgb: true }],
  [77, { name: "BC3_UNORM", block: 16, channels: 4, kind: "bc" }],
  [78, { name: "BC3_UNORM_SRGB", block: 16, channels: 4, kind: "bc", srgb: true }],
  [80, { name: "BC4_UNORM", block: 8, channels: 1, kind: "bc" }],
  [81, { name: "BC4_SNORM", block: 8, channels: 1, kind: "bc" }],
  [83, { name: "BC5_UNORM", block: 16, channels: 2, kind: "bc" }],
  [84, { name: "BC5_SNORM", block: 16, channels: 2, kind: "bc" }],
  [85, { name: "B5G6R5_UNORM", bits: 16, channels: 3, kind: "packed" }],
  [86, { name: "B5G5R5A1_UNORM", bits: 16, channels: 4, kind: "packed" }],
  [87, { name: "B8G8R8A8_UNORM", bits: 32, channels: 4, kind: "color" }],
  [88, { name: "B8G8R8X8_UNORM", bits: 32, channels: 3, kind: "color" }],
  [91, { name: "B8G8R8A8_UNORM_SRGB", bits: 32, channels: 4, kind: "color", srgb: true }],
  [93, { name: "B8G8R8X8_UNORM_SRGB", bits: 32, channels: 3, kind: "color", srgb: true }],
  [95, { name: "BC6H_UF16", block: 16, channels: 3, kind: "bc" }],
  [96, { name: "BC6H_SF16", block: 16, channels: 3, kind: "bc" }],
  [98, { name: "BC7_UNORM", block: 16, channels: 4, kind: "bc" }],
  [99, { name: "BC7_UNORM_SRGB", block: 16, channels: 4, kind: "bc", srgb: true }],
  [115, { name: "B4G4R4A4_UNORM", bits: 16, channels: 4, kind: "packed" }]
]);
const FORMAT_IDS = new Map([...FORMATS].map(([id, format]) => [format.name, id]));
const formatInfo = name => FORMATS.get(FORMAT_IDS.get(name)) || null;

// Legacy FourCC codes, as text or as the D3DFORMAT number some writers store there.
const FOURCC = {
  DXT1: 71, DXT2: 74, DXT3: 74, DXT4: 77, DXT5: 77, ATI1: 80, BC4U: 80, BC4S: 81, ATI2: 83, BC5U: 83, BC5S: 84,
  36: 11, 111: 54, 112: 34, 113: 10, 114: 41, 116: 2
};

const DDS_HEADER_BYTES = 128, DX10_HEADER_BYTES = 20;
const DDSD_MIPMAPCOUNT = 0x20000, DDPF_ALPHAPIXELS = 0x1, DDPF_FOURCC = 0x4, DDPF_RGB = 0x40, DDPF_LUMINANCE = 0x20000, DDPF_ALPHA = 0x2;
const DDSCAPS2_CUBEMAP = 0x200, DDSCAPS2_VOLUME = 0x200000, DX10_MISC_TEXTURECUBE = 0x4;
const MAX_DIMENSION = 65536;

const fullChain = (width, height, depth = 1) => Math.floor(Math.log2(Math.max(width, height, depth))) + 1;

// The DXGI format an uncompressed legacy pixel format describes, or 0.
function legacyMaskFormat(flags, bits, r, g, b, a) {
  if (flags & DDPF_RGB) {
    if (bits === 32 && r === 0xff && g === 0xff00 && b === 0xff0000) return 28;
    if (bits === 32 && r === 0xff0000 && g === 0xff00 && b === 0xff) return a ? 87 : 88;
    if (bits === 32 && r === 0xffff && g === 0xffff0000) return 35;
    if (bits === 32 && r === 0x3ff && g === 0xffc00 && b === 0x3ff00000) return 24;
    if (bits === 16 && r === 0xf800 && g === 0x7e0 && b === 0x1f) return 85;
    if (bits === 16 && r === 0x7c00 && g === 0x3e0 && b === 0x1f) return 86;
    if (bits === 16 && r === 0xf00 && g === 0xf0 && b === 0xf) return 115;
  }
  if (flags & DDPF_LUMINANCE) {
    if (bits === 8) return 61;
    if (bits === 16 && (flags & DDPF_ALPHAPIXELS)) return 49;
    if (bits === 16) return 56;
  }
  if ((flags & DDPF_ALPHA) && bits === 8) return 65;
  return 0;
}

// Parses the first 148 bytes of a DDS file. Returns { error } for anything that is not a texture we can describe.
function parseDds(buffer, fileSize = buffer.length) {
  if (buffer.length < DDS_HEADER_BYTES || buffer.readUInt32LE(0) !== 0x20534444) return { error: "notDds" };
  if (buffer.readUInt32LE(4) !== 124 || buffer.readUInt32LE(76) !== 32) return { error: "malformed" };
  const flags = buffer.readUInt32LE(8);
  const height = buffer.readUInt32LE(12), width = buffer.readUInt32LE(16);
  const caps2 = buffer.readUInt32LE(112);
  let depth = caps2 & DDSCAPS2_VOLUME ? Math.max(1, buffer.readUInt32LE(24)) : 1;
  let mips = flags & DDSD_MIPMAPCOUNT || buffer.readUInt32LE(28) > 1 ? Math.max(1, buffer.readUInt32LE(28)) : 1;
  const pfFlags = buffer.readUInt32LE(80);
  const fourCCText = buffer.toString("latin1", 84, 88), fourCCNumber = buffer.readUInt32LE(84);
  let formatId = 0, arraySize = 1, faces = 1, headerBytes = DDS_HEADER_BYTES;
  if (pfFlags & DDPF_FOURCC && fourCCText === "DX10") {
    if (buffer.length < DDS_HEADER_BYTES + DX10_HEADER_BYTES) return { error: "malformed" };
    headerBytes += DX10_HEADER_BYTES;
    formatId = buffer.readUInt32LE(128);
    const dimension = buffer.readUInt32LE(132);
    arraySize = buffer.readUInt32LE(140);
    if (!arraySize || dimension < 2 || dimension > 4) return { error: "malformed" };
    if (buffer.readUInt32LE(136) & DX10_MISC_TEXTURECUBE) faces = 6;
    if (dimension !== 4) depth = 1;
  } else if (pfFlags & DDPF_FOURCC) {
    formatId = FOURCC[fourCCText] || FOURCC[fourCCNumber] || 0;
  } else {
    formatId = legacyMaskFormat(pfFlags, buffer.readUInt32LE(88), buffer.readUInt32LE(92), buffer.readUInt32LE(96), buffer.readUInt32LE(100), buffer.readUInt32LE(104));
  }
  if (!(pfFlags & DDPF_FOURCC && fourCCText === "DX10") && caps2 & DDSCAPS2_CUBEMAP) {
    faces = 0;
    for (let bit = 0x400; bit <= 0x8000; bit <<= 1) if (caps2 & bit) faces += 1;
    if (!faces) return { error: "malformed" };
  }
  if (!width || !height || width > MAX_DIMENSION || height > MAX_DIMENSION || depth > 2048 || arraySize > 2048) return { error: "malformed" };
  if (mips > fullChain(width, height, depth)) return { error: "malformed" };
  const format = FORMATS.get(formatId);
  const info = {
    kind: "dds", width, height, depth, mips, arraySize, faces, cube: faces === 6 && arraySize >= 1,
    format: format?.name || null, formatId, headerBytes
  };
  if (!format) return { ...info, error: "unsupportedFormat" };
  const dataBytes = textureBytes(info);
  if (fileSize < headerBytes + dataBytes) return { ...info, error: "truncated" };
  return info;
}

function parsePng(buffer) {
  if (buffer.length < 24 || buffer.readUInt32BE(0) !== 0x89504e47 || buffer.readUInt32BE(4) !== 0x0d0a1a0a || buffer.toString("latin1", 12, 16) !== "IHDR") return { error: "malformed" };
  const width = buffer.readUInt32BE(16), height = buffer.readUInt32BE(20);
  if (!width || !height || width > MAX_DIMENSION || height > MAX_DIMENSION) return { error: "malformed" };
  return { kind: "png", width, height };
}

// Walks JPEG markers up to the frame header. Returns null when the buffer ends before it.
function parseJpeg(buffer) {
  if (buffer.length < 4 || buffer[0] !== 0xff || buffer[1] !== 0xd8) return { error: "malformed" };
  let offset = 2;
  while (offset + 4 <= buffer.length) {
    if (buffer[offset] !== 0xff) return { error: "malformed" };
    const marker = buffer[offset + 1];
    if (marker === 0xff) { offset += 1; continue; }
    if (marker === 0xd8 || marker === 0x01 || (marker >= 0xd0 && marker <= 0xd7)) { offset += 2; continue; }
    if (marker === 0xd9 || marker === 0xda) return { error: "malformed" };
    const length = buffer.readUInt16BE(offset + 2);
    if (length < 2) return { error: "malformed" };
    if (marker >= 0xc0 && marker <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(marker)) {
      if (offset + 9 > buffer.length) return null;
      const height = buffer.readUInt16BE(offset + 5), width = buffer.readUInt16BE(offset + 7);
      if (!width || !height) return { error: "malformed" };
      return { kind: "jpg", width, height };
    }
    offset += 2 + length;
  }
  return null;
}

// Bytes of every level, face and array slice as stored: the size a loader uploads. Driver padding is not counted.
function textureBytes({ format, width, height, depth = 1, mips = 1, arraySize = 1, faces = 1 }) {
  const info = typeof format === "string" ? formatInfo(format) : format;
  if (!info) return 0;
  let total = 0;
  for (let level = 0; level < mips; level += 1) {
    const w = Math.max(1, width >>> level), h = Math.max(1, height >>> level), d = Math.max(1, depth >>> level);
    total += info.block ? Math.ceil(w / 4) * Math.ceil(h / 4) * info.block * d : (w * h * info.bits / 8) * d;
  }
  return total * arraySize * faces;
}

const EXTENSIONS = { ".dds": "dds", ".png": "png", ".jpg": "jpg", ".jpeg": "jpg" };
const kindOf = file => EXTENSIONS[String(file).slice(String(file).lastIndexOf(".")).toLowerCase()] || null;

// Reads just enough of a file to describe it. JPEG frame headers can sit behind large metadata blocks.
async function readHeader(file, size) {
  const kind = kindOf(file);
  if (!kind) return { error: "unsupported" };
  const handle = await fs.promises.open(file, "r");
  try {
    if (kind === "dds") {
      const buffer = Buffer.alloc(DDS_HEADER_BYTES + DX10_HEADER_BYTES);
      const { bytesRead } = await handle.read(buffer, 0, buffer.length, 0);
      return parseDds(buffer.subarray(0, bytesRead), size);
    }
    if (kind === "png") {
      const buffer = Buffer.alloc(24);
      const { bytesRead } = await handle.read(buffer, 0, 24, 0);
      return parsePng(buffer.subarray(0, bytesRead));
    }
    let length = 64 * 1024;
    for (;;) {
      const buffer = Buffer.alloc(Math.min(length, size || length));
      const { bytesRead } = await handle.read(buffer, 0, buffer.length, 0);
      const parsed = parseJpeg(buffer.subarray(0, bytesRead));
      if (parsed) return parsed;
      if (bytesRead < length || length >= 4 * 1024 * 1024) return { error: "malformed" };
      length *= 4;
    }
  } finally {
    await handle.close();
  }
}

module.exports = { FORMATS, formatInfo, parseDds, parsePng, parseJpeg, textureBytes, fullChain, kindOf, readHeader, DDS_HEADER_BYTES };
