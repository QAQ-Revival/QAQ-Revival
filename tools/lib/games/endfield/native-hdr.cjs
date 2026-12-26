'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { isUtf8 } = require('node:buffer');
const i18n = require('../../shared/i18n/core.cjs');

// efmr-hdr.ini beside the EFMR runtime. The runtime discards the whole
// file for an unknown key or an out-of-range value, so nothing else is written.
const FILE = 'efmr-hdr.ini', SECTION = '[hdr]', MAX_BYTES = 4096;
const DEFAULTS = { enabled: 'off', paper_white: 203, peak: 'auto', highlights: 1, curve: 'gamma22' };
const CALIBRATED = { ...DEFAULTS, paper_white: 'auto', ui_white: 'auto' };
function calibrated(version) {
  const parts = String(version).split('.').map(Number);
  if (parts.length !== 4 || !parts.every(Number.isInteger)) return false;
  const since = [1, 1, 0, 267];
  const at = parts.findIndex((part, i) => part !== since[i]);
  return at === -1 || parts[at] > since[at];
}
const number = (low, high) => value => {
  const n = typeof value === 'number' ? value : /^\d+(?:\.\d+)?$/.test(value) ? Number(value) : NaN;
  return Number.isFinite(n) && n >= low && n <= high ? n : undefined;
};
const PARSE = {
  enabled: value => ['on', 'off'].includes(value) ? value : undefined,
  paper_white: value => value === 'auto' ? value : number(80, 500)(value),
  ui_white: value => value === 'auto' ? value : number(80, 500)(value),
  peak: value => value === 'auto' ? value : number(400, 10000)(value),
  highlights: number(0, 2),
  curve: value => ['gamma22', 'srgb'].includes(value) ? value : undefined
};
const format = value => typeof value === 'number' ? String(Math.round(value * 100) / 100) : value;
const fail = key => Error(i18n.t(`backend.endfieldHdr.${key}`));

// Keep an existing file's comments, spacing, line endings and key order.
// A file this manager cannot read back exactly is never replaced.
function read(file, defaults) {
  const stat = fs.lstatSync(file, { throwIfNoEntry: false });
  if (!stat) return { values: { ...defaults }, exists: false };
  if (!stat.isFile() || stat.size > MAX_BYTES) return null;
  const bytes = fs.readFileSync(file);
  if (!bytes.length || bytes.length > MAX_BYTES || !isUtf8(bytes) || bytes.includes(0)) return null;
  const lines = bytes.toString('utf8').split('\n');
  const values = { ...defaults }, positions = {};
  let section = false;
  for (const [index, raw] of lines.entries()) {
    const line = (index ? raw : raw.replace(/^\uFEFF/, '')).replace(/^[ \t\r]+|[ \t\r]+$/g, '');
    if (!line || line.startsWith(';') || line.startsWith('#')) continue;
    if (!section && line === SECTION) {
      section = true;
      continue;
    }
    const entry = /^(\w+)[ \t]*=[ \t]*(\S+)$/.exec(line);
    if (!section || !entry || !Object.hasOwn(PARSE, entry[1]) || Object.hasOwn(positions, entry[1])) return null;
    const value = PARSE[entry[1]](entry[2]);
    if (value === undefined) return null;
    values[entry[1]] = value;
    positions[entry[1]] = index;
  }
  return section ? { values, lines, positions, exists: true } : null;
}

function vulkanHdrSettings(root, version) {
  try {
    const modern = calibrated(version);
    const values = read(path.join(root, FILE), modern ? CALIBRATED : DEFAULTS)?.values;
    if (!values || (!modern && (values.paper_white === 'auto' || values.ui_white !== undefined))) return { readOnly: true };
    return values;
  } catch {
    return { readOnly: true };
  }
}

module.exports = { vulkanHdrSettings, HDR_FILE: FILE };
