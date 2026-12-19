"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { t } = require("../../../../shared/i18n/core.cjs");
const { kindOf, parseDds, parseJpeg, parsePng, textureBytes } = require("../../../textures/formats.cjs");
const { safeFile, limit } = require("./catalog.cjs");

const invalid = file => Error(t("mods.efmr3d.invalid", { file: path.basename(file) }));

function readTexture(root, file, reserve) {
  const kind = kindOf(file);
  const fd = fs.openSync(safeFile(root, file), "r");
  try {
    const size = fs.fstatSync(fd).size;
    let offset = 0, length = size, format = kind;
    function read(length, offset) {
      const data = Buffer.alloc(length);
      if (fs.readSync(fd, data, 0, length, offset) !== length) throw invalid(file);
      return data;
    }
    const header = read(Math.min(size, kind === "dds" ? 148 : 65536), 0);
    const info = kind === "dds" ? parseDds(header, size) : kind === "png" ? parsePng(header) : parseJpeg(header);
    if (!info || info.error || !info.width || !info.height) throw invalid(file);
    let { width, height } = info;
    if (kind === "dds") {
      if (info.faces !== 1 || info.arraySize !== 1 || info.depth !== 1 ||
          !/^(BC[1237]_|R8G8B8A8_|B8G8R8[AX]8_)/.test(info.format)) throw invalid(file);
      format = info.format;
      offset = info.headerBytes;
      // Seek directly to a useful mip rather than copying an entire 4K/8K chain through IPC.
      for (let level = 1; level < info.mips && Math.max(width, height) > 2048; level++) {
        offset += textureBytes({ width, height, format });
        width = Math.max(1, width >> 1);
        height = Math.max(1, height >> 1);
      }
      length = textureBytes({ width, height, format });
    }
    if (Math.max(width, height) > 8192 || length > 64 * 1024 ** 2) throw limit();
    reserve(kind === "dds" ? length : Math.max(Math.min(width, 2048) * Math.min(height, 2048) * 4, length));
    const data = read(length, offset);
    if (format.startsWith("B8")) {
      for (let i = 0; i < length; i += 4) {
        const blue = data[i];
        data[i] = data[i + 2];
        data[i + 2] = blue;
        if (format.includes("X")) data[i + 3] = 255;
      }
    }
    return { name: path.basename(file), format, width, height, data: new Uint8Array(data.buffer) };
  } finally { fs.closeSync(fd); }
}

function attributes(bytes, resource, size, count) {
  const half = resource.format?.startsWith("R16G16_FLOAT") || resource.stride === 4;
  const stride = resource.stride ?? (size === 3 ? 16 : half ? 4 : 8);
  const rows = bytes.length / stride;
  if (!Number.isInteger(stride) || stride > 256 || stride < size * (half ? 2 : 4) ||
      !Number.isInteger(rows) || !rows || (count && count !== rows)) throw invalid(resource.file);
  const values = new Float32Array(rows * size);
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.length);
  for (let row = 0; row < rows; row++) {
    for (let col = 0; col < size; col++) {
      const value = half ? view.getFloat16(row * stride + col * 2, true) : view.getFloat32(row * stride + col * 4, true);
      if (!Number.isFinite(value) || Math.abs(value) > 1e6) throw invalid(resource.file);
      values[row * size + col] = value;
    }
  }
  return values;
}

// The packed tangent frame varies by exporter. Build smooth area-weighted normals from
// the actual triangles and keep per-part bounds, excluding unreferenced buffer vertices.
function geometry(positions, indices, normals) {
  const min = [Infinity, Infinity, Infinity], max = [-Infinity, -Infinity, -Infinity];
  let surface = false;
  for (let i = 0; i < indices.length; i += 3) {
    const a = indices[i] * 3, b = indices[i + 1] * 3, c = indices[i + 2] * 3;
    const x = positions[b] - positions[a], y = positions[b+1] - positions[a+1], z = positions[b+2] - positions[a+2];
    const u = positions[c] - positions[a], v = positions[c+1] - positions[a+1], w = positions[c+2] - positions[a+2];
    const nx = y*w - z*v, ny = z*u - x*w, nz = x*v - y*u;
    if (!(nx || ny || nz)) continue;
    surface = true;
    for (let j = i; j < i + 3; j++) {
      const p = indices[j] * 3;
      normals[p] += nx;
      normals[p+1] += ny;
      normals[p+2] += nz;
      for (let k = 0; k < 3; k++) {
        min[k] = Math.min(min[k], positions[p+k]);
        max[k] = Math.max(max[k], positions[p+k]);
      }
    }
  }
  return surface ? { min, max } : null;
}

function loadModel(root, draws) {
  const meshes = [], textures = [], textureIds = new Map(), warnings = new Set();
  let budget = 128 * 1024 ** 2, remaining = 9000000;
  const reserve = bytes => {
    if (bytes > budget) throw limit();
    budget -= bytes;
  };
  const read = resource => {
    const file = safeFile(root, resource.file);
    reserve(fs.statSync(file).size);
    return fs.readFileSync(file);
  };
  function material(file) {
    if (!textureIds.has(file)) {
      let id = -1;
      try {
        const texture = readTexture(root, file, reserve);
        id = textures.push(texture) - 1;
      } catch { warnings.add(t("mods.efmr3d.textureFailed", { file: path.basename(file) })); }
      textureIds.set(file, id);
    }
    return textureIds.get(file);
  }
  const groups = new Map();
  for (const draw of draws) {
    const id = JSON.stringify([draw.pos.file, draw.uv?.file, draw.ib.file, draw.pos.stride, draw.ib.format]);
    if (!groups.has(id)) groups.set(id, []);
    groups.get(id).push(draw);
  }
  for (const group of groups.values()) {
    const { pos, uv, ib } = group[0];
    try {
      const positions = attributes(read(pos), pos, 3);
      const normals = new Float32Array(positions.length);
      const vertices = positions.length / 3;
      let coords = null;
      if (uv) {
        try { coords = attributes(read(uv), uv, 2, vertices); }
        catch { warnings.add(invalid(uv.file).message); }
      }
      const bytes = read(ib);
      const width = ib.format === "R16_UINT" ? 2 : ib.format === "R32_UINT" ? 4 : ib.format ? 0 : ib.stride ?? 4;
      if (![2, 4].includes(width) || bytes.length % width) throw invalid(ib.file);
      const source = new DataView(bytes.buffer, bytes.byteOffset, bytes.length);
      const parts = [], chunks = [];
      let offset = 0;
      for (const draw of group) {
        const { first, base, title, diffuse } = draw;
        const count = draw.count ?? bytes.length / width;
        if (!count || count % 3 || (first + count) * width > bytes.length) {
          warnings.add(invalid(ib.file).message);
          continue;
        }
        if (count > remaining) throw limit();
        remaining -= count;
        const indices = new Uint32Array(count);
        let valid = true;
        for (let i = 0; i < count; i++) {
          const at = (first + i) * width;
          const index = base + (width === 2 ? source.getUint16(at, true) : source.getUint32(at, true));
          if (index < 0 || index >= vertices) { valid = false; break; }
          indices[i] = index;
        }
        if (!valid) {
          warnings.add(invalid(ib.file).message);
          continue;
        }
        const bounds = geometry(positions, indices, normals);
        if (!bounds) continue;
        const texture = coords && diffuse ? material(diffuse.file) : -1;
        parts.push({ name: title || path.parse(ib.file).name, offset, count, texture, bounds });
        chunks.push(indices);
        offset += count;
      }
      if (!parts.length) continue;
      const indices = new Uint32Array(offset);
      chunks.forEach((chunk, i) => indices.set(chunk, parts[i].offset));
      meshes.push({ name: path.parse(ib.file).name, positions, normals, uv: coords, indices, parts });
    } catch (error) {
      warnings.add(error.code ? t("mods.efmr3d.unreadable") : error.message);
    }
  }
  if (!meshes.length) throw Error([...warnings][0] || t("mods.efmr3d.noMesh"));
  return { meshes, textures, warnings: [...warnings] };
}

module.exports = { loadModel };
