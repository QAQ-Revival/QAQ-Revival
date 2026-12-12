'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { isUtf8 } = require('node:buffer');
const i18n = require('../../../shared/i18n/core.cjs');
const { writeAtomic } = require('../../install/mi-forks.cjs');

const FILE = 'ef-vulkan-uid.ini';
const MAX_BYTES = 4096; // The runtime counts the entire UTF-8 file, including any BOM.
const fields = ['watermark', 'menu', 'card'];
const modes = ['inherit', 'hide', 'show'];
const fail = key => Error(i18n.t(`backend.efmiVulkan.${key}`));

// Keep an existing file's comments, spacing, line endings and key order.
// An unrecognised file is never replaced with a generated configuration.
function read(file) {
  const stat = fs.lstatSync(file, { throwIfNoEntry: false });
  if (!stat) return { values: { watermark: 'inherit', menu: 'inherit', card: 'inherit' } };
  if (!stat.isFile() || stat.size > MAX_BYTES) return null;
  const bytes = fs.readFileSync(file);
  if (bytes.length > MAX_BYTES || !isUtf8(bytes) || bytes.includes(0)) return null;
  const lines = bytes.toString('utf8').split('\n');
  const values = {}, positions = {};
  let section = false;
  for (const [index, raw] of lines.entries()) {
    const line = (index ? raw : raw.replace(/^\uFEFF/, '')).replace(/\r$/, '').replace(/^[ \t]+|[ \t]+$/g, '');
    if (!line || line.startsWith(';') || line.startsWith('#')) continue;
    if (!section && line === '[uid]') {
      section = true;
      continue;
    }
    const entry = /^(\w+)[ \t]*=[ \t]*(\w+)$/.exec(line);
    if (!section || !entry || !fields.includes(entry[1]) || !modes.includes(entry[2]) || Object.hasOwn(values, entry[1])) return null;
    values[entry[1]] = entry[2];
    positions[entry[1]] = index;
  }
  return fields.every(key => Object.hasOwn(values, key)) ? { values, lines, positions } : null;
}

function uidSettings(root) {
  try {
    return read(path.join(root, FILE))?.values || { readOnly: true };
  } catch {
    return { readOnly: true };
  }
}

function setUidSetting(root, change) {
  if (!change || !Object.hasOwn(change, 'field') || !Object.hasOwn(change, 'value') || Object.keys(change).length !== 2) {
    throw fail('invalidValue');
  }
  const { field, value } = change;
  if (field === 'all' ? value !== 'inherit' : !fields.includes(field) || !modes.includes(value)) throw fail('invalidValue');
  const file = path.join(root, FILE);
  let current;
  try { current = read(file); } catch { throw fail('uidProtected'); }
  if (!current) throw fail('uidProtected');
  const { values, lines, positions } = current;
  const targets = field === 'all' ? fields : [field];
  if (targets.every(key => values[key] === value)) return;
  for (const key of targets) {
    if (lines) {
      const index = positions[key];
      lines[index] = lines[index].replace(values[key], value);
    }
    values[key] = value;
  }
  const text = lines ? lines.join('\n') : ['[uid]', ...fields.map(key => `${key}=${values[key]}`), ''].join('\r\n');
  const bytes = Buffer.from(text, 'utf8');
  if (bytes.length > MAX_BYTES) throw fail('uidTooLarge');
  try { writeAtomic(file, bytes); } catch { throw fail('uidWriteFailed'); }
}

module.exports = { uidSettings, setUidSetting };
