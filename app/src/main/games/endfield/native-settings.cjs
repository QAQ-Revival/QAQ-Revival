'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { isUtf8 } = require('node:buffer');
const i18n = require('../../../shared/i18n/core.cjs');
const { shortcutDefaults, validShortcut, shortcutTaken } = require('../../../shared/efmr-shortcuts.mjs');
const { writeAtomic } = require('../../install/mi-forks.cjs');

const MAX_BYTES = 4096; // The runtime counts the entire UTF-8 file, including any BOM.
const ids = { file: 'efmr-uid.ini', section: '[uid]', fields: ['watermark', 'menu', 'card'], error: 'uid' };
const names = { file: 'efmr-names.ini', section: '[names]', fields: ['menu', 'card'], error: 'names' };
const nicknameFields = new Map([['menuName', 'menu'], ['cardName', 'card'], ['allNames', 'all']]);
const modes = ['inherit', 'hide', 'show'];
const defaults = { ...shortcutDefaults, texture_max_size: 'off', glow: 'on', rain: 'on', translucency: 'on', menu: 'on', menu_only: 'off', proportions: 'on', no_fade: 'on', radial_blur: 'on', lod0: 'on', block_log_upload: 'on',
  outline: 'off', outline_color: 'FFFFFF', outline_width: '0.06',
  squad_rain: 'off', squad_wet: 'off', squad_wet_global: 'off', squad_snow: 'off' };
const optionChoices = {
  texture_max_size: ['off', '1024', '2048', '4096']
};
const decimal = value => /^(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/.test(value);
// `off` leaves the channel to the game. Zero is an explicit override for that channel alone.
const strength = value => value === 'off' || (decimal(value) && Number(value) >= 0 && Number(value) <= 1);
// Values checked as native/efmr/src/script/options.cpp reads them rather than picked from a list.
const optionValues = {
  squad_rain: strength, squad_wet: strength, squad_wet_global: strength, squad_snow: strength,
  outline_color: value => /^[0-9a-fA-F]{6}$/.test(value),
  outline_width: value => decimal(value) && Number(value) > 0 && Number(value) <= 1
};
// Options a runtime reads only from a version on: one that does not know a key rejects the whole file.
const since = {
  reload_key: [1, 1, 0, 260], capture_key: [1, 1, 0, 260], skip_key: [1, 1, 0, 260],
  outline: [1, 1, 0, 256], outline_key: [1, 1, 0, 256], outline_color: [1, 1, 0, 256], outline_width: [1, 1, 0, 256],
  // From here outline_key flips the outline option and saves it, so the key acts with the outline off too.
  outline_saved: [1, 1, 0, 278],
  squad_rain: [1, 1, 0, 257], squad_wet: [1, 1, 0, 257], squad_wet_global: [1, 1, 0, 263], squad_snow: [1, 1, 0, 257]
};
// Each position inherits colour and width separately. Leave that link intact when the global style changes.
for (const slot of [1, 2, 3, 4]) {
  for (const base of ['outline_color', 'outline_width']) {
    const field = base + '_' + slot;
    defaults[field] = 'inherit';
    optionValues[field] = value => value === 'inherit' || optionValues[base](value);
    since[field] = [1, 1, 0, 262];
  }
}
const options = { file: 'efmr-options.ini', section: '[native]', error: 'options', fields: Object.keys(defaults), defaults };
function supports(version, field) {
  if (!since[field]) return true;
  const parts = String(version || '').split('.').map(Number);
  if (parts.length !== 4 || parts.some(part => !Number.isInteger(part))) return false;
  for (let i = 0; i < 4; i++) if (parts[i] !== since[field][i]) return parts[i] > since[field][i];
  return true;
}
const fail = key => Error(i18n.t(`backend.efmr.${key}`));

function accepts(group, key, value, extended) {
  if (!group.defaults) return modes.includes(value);
  if (Object.hasOwn(shortcutDefaults, key)) return validShortcut(key, value, extended);
  if (optionValues[key]) return optionValues[key](value);
  return (optionChoices[key] || ['on', 'off']).includes(value);
}

// Keep an existing file's comments, spacing, line endings and key order.
// An unrecognised file is never replaced with a generated configuration.
function read(file, group, extended) {
  const { fields } = group;
  const stat = fs.lstatSync(file, { throwIfNoEntry: false });
  if (!stat) return { values: group.defaults ? { ...group.defaults } : Object.fromEntries(fields.map(key => [key, 'inherit'])) };
  if (!stat.isFile() || stat.size > MAX_BYTES) return null;
  const bytes = fs.readFileSync(file);
  if (bytes.length > MAX_BYTES || !isUtf8(bytes) || bytes.includes(0)) return null;
  const lines = bytes.toString('utf8').split('\n');
  const values = {}, positions = {};
  let section = false;
  for (const [index, raw] of lines.entries()) {
    const line = (index ? raw : raw.replace(/^\uFEFF/, '')).replace(/\r$/, '').replace(/^[ \t]+|[ \t]+$/g, '');
    if (!line || line.startsWith(';') || line.startsWith('#')) continue;
    if (!section && line === group.section) {
      section = true;
      continue;
    }
    const entry = /^(\w+)[ \t]*=[ \t]*(.+)$/.exec(line);
    if (!section || !entry || !fields.includes(entry[1]) || !accepts(group, entry[1], entry[2], extended) || Object.hasOwn(values, entry[1])) return null;
    values[entry[1]] = entry[2];
    positions[entry[1]] = index;
  }
  if (group.defaults) return Object.keys(values).length ? { values: { ...group.defaults, ...values }, lines, positions } : null;
  return fields.every(key => Object.hasOwn(values, key)) ? { values, lines, positions } : null;
}

function settings(root, group, extended) {
  try {
    return read(path.join(root, group.file), group, extended)?.values || { readOnly: true };
  } catch {
    return { readOnly: true };
  }
}
// The options the runtime `version` reads; a newer option already in the file stays there unseen.
function nativeOptions(root, version) {
  const values = settings(root, options, supports(version, 'reload_key'));
  if (values.readOnly) return values;
  const known = Object.fromEntries(Object.entries(values).filter(([field]) => supports(version, field)));
  return supports(version, 'outline_saved') ? { ...known, outline_saved: true } : known;
}

const uidSettings = (root, nicknames = false) => settings(root, nicknames ? names : ids);

function checked(change) {
  return change && Object.hasOwn(change, 'field') && Object.hasOwn(change, 'value') && Object.keys(change).length === 2;
}

// One option, or `values` for several that only make sense together, in a single replacement of the file.
function setNativeOption(root, change, version) {
  const group = options;
  const extended = supports(version, 'reload_key');
  if (change?.values) {
    const entries = Object.entries(change.values);
    if (Object.keys(change).length !== 1 || !entries.length || entries.some(([field, value]) => !group.fields.includes(field) ||
        Object.hasOwn(shortcutDefaults, field) || typeof value !== 'string' || !accepts(group, field, value, extended) || !supports(version, field)))
      throw fail('invalidValue');
    return write(root, group, change.values, extended);
  }
  if (!checked(change) || !group.fields.includes(change.field) || typeof change.value !== 'string' ||
      !accepts(group, change.field, change.value, extended) || !supports(version, change.field)) {
    throw fail('invalidValue');
  }
  if (Object.hasOwn(shortcutDefaults, change.field) && shortcutTaken(nativeOptions(root, version), change.field, change.value))
    throw fail('optionsKeyTaken');
  write(root, group, { [change.field]: change.value }, extended);
}

function setUidSetting(root, change) {
  if (!checked(change)) throw fail('invalidValue');
  const { value } = change;
  const isName = nicknameFields.has(change.field);
  const group = isName ? names : ids;
  const { fields } = group;
  const field = isName ? nicknameFields.get(change.field) : change.field;
  if (field === 'all' ? value !== 'inherit' : !fields.includes(field) || !modes.includes(value)) throw fail('invalidValue');
  write(root, group, Object.fromEntries((field === 'all' ? fields : [field]).map(key => [key, value])));
}

function write(root, group, changes, extended) {
  const { fields } = group;
  const file = path.join(root, group.file);
  let current;
  try { current = read(file, group, extended); } catch { throw fail(group.error + 'Protected'); }
  if (!current) throw fail(group.error + 'Protected');
  const { values, lines, positions } = current;
  const targets = Object.keys(changes);
  if (targets.every(key => values[key] === changes[key])) return;
  for (const [key, value] of Object.entries(changes)) {
    if (lines) {
      const index = positions[key];
      if (index === undefined) {
        const cr = lines[0].endsWith('\r') ? '\r' : '';
        if (lines.at(-1) === '') lines.splice(-1, 0, key + '=' + value + cr);
        else lines.push(key + '=' + value);
      } else {
        lines[index] = lines[index].replace(/(=[ \t]*)\S.*?(?=[ \t]*\r?$)/, (_, prefix) => prefix + value);
      }
    }
    values[key] = value;
  }
  // A new file holds no option of a later runtime unless it is the one being set.
  const written = fields.filter(key => !since[key] || targets.includes(key));
  const text = lines ? lines.join('\n') : [group.section, ...written.map(key => `${key}=${values[key]}`), ''].join('\r\n');
  const bytes = Buffer.from(text, 'utf8');
  if (bytes.length > MAX_BYTES) throw fail(group.error + 'TooLarge');
  try { writeAtomic(file, bytes); } catch { throw fail(group.error + 'WriteFailed'); }
}

// Only for the managed key fallback. There is no version lookup on the overlay's regular status path.
const savedShortcuts = root => settings(root, options, true);
// Numeric keypad operators need their Win32 names in the existing keyboard helper.
function helperToken(key) {
  return (/^(add|subtract|multiply|divide|decimal)$/.test(key) ? 'VK_' : '') + key.toUpperCase();
}
module.exports = { uidSettings, setUidSetting, nativeOptions, setNativeOption, savedShortcuts, helperToken };
