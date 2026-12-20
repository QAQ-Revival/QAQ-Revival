'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { isUtf8 } = require('node:buffer');
const i18n = require('../../../shared/i18n/core.cjs');
const { writeAtomic } = require('../../install/mi-forks.cjs');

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

function normalize(change) {
  if (!change || typeof change !== 'object' || Array.isArray(change) || !Object.keys(change).length) throw fail('invalidValue');
  const next = {};
  for (const [key, value] of Object.entries(change)) {
    const parsed = Object.hasOwn(PARSE, key) && (typeof value === 'number' || typeof value === 'string') ? PARSE[key](value) : undefined;
    if (parsed === undefined) throw fail('invalidValue');
    next[key] = typeof parsed === 'number' ? Number(format(parsed)) : parsed;
  }
  return next;
}

// Returns the bytes the file held before, or undefined when nothing changed.
function setVulkanHdr(root, change, version) {
  const next = normalize(change);
  const defaults = calibrated(version) ? CALIBRATED : DEFAULTS;
  if (defaults === DEFAULTS && (next.paper_white === 'auto' || next.ui_white !== undefined)) throw fail('invalidValue');
  const file = path.join(root, FILE);
  let current;
  try { current = read(file, defaults); } catch { throw fail('vulkanProtected'); }
  if (!current) throw fail('vulkanProtected');
  const { values, lines, positions, exists } = current;
  if (defaults === DEFAULTS && (values.paper_white === 'auto' || values.ui_white !== undefined)) throw fail('vulkanProtected');
  const keys = Object.keys(next).filter(key => values[key] !== next[key]);
  // A missing file already means off.
  if (!keys.length || (!exists && keys.every(key => key === 'enabled') && next.enabled === 'off')) return undefined;
  for (const key of keys) {
    const text = key + '=' + format(next[key]);
    if (lines) {
      const index = positions[key];
      if (index === undefined) {
        const cr = lines[0].endsWith('\r') ? '\r' : '';
        if (lines.at(-1) === '') lines.splice(-1, 0, text + cr);
        else lines.push(text);
      } else {
        lines[index] = lines[index].replace(/(=[ \t]*)\S+/, '$1' + format(next[key]));
      }
    }
    values[key] = next[key];
  }
  const text = lines ? lines.join('\n') : [SECTION, ...Object.keys(defaults)
    .filter(key => key === 'enabled' || defaults === DEFAULTS || values[key] !== defaults[key])
    .map(key => `${key}=${format(values[key])}`), ''].join('\r\n');
  const bytes = Buffer.from(text, 'utf8');
  if (bytes.length > MAX_BYTES) throw fail('vulkanProtected');
  const before = exists ? fs.readFileSync(file) : null;
  try { writeAtomic(file, bytes); } catch { throw fail('vulkanWriteFailed'); }
  return before;
}

function restoreVulkanHdr(root, before) {
  if (before !== undefined) writeAtomic(path.join(root, FILE), before);
}

module.exports = { vulkanHdrSettings, setVulkanHdr, restoreVulkanHdr, HDR_FILE: FILE };
