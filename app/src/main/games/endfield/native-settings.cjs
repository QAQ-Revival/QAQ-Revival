'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { isUtf8 } = require('node:buffer');
const i18n = require('../../../shared/i18n/core.cjs');
const { writeAtomic } = require('../../install/mi-forks.cjs');

const MAX_BYTES = 4096; // The runtime counts the entire UTF-8 file, including any BOM.
const ids = { file: 'ef-vulkan-uid.ini', section: '[uid]', fields: ['watermark', 'menu', 'card'], error: 'uid' };
const names = { file: 'ef-vulkan-names.ini', section: '[names]', fields: ['menu', 'card'], error: 'names' };
const nicknameFields = new Map([['menuName', 'menu'], ['cardName', 'card'], ['allNames', 'all']]);
const modes = ['inherit', 'hide', 'show'];
const defaults = { hud_key: 'off', glow: 'on', rain: 'on', translucency: 'on', menu: 'on' };
// Later runtimes add switches that default to on. An earlier runtime rejects
// a file naming one, so only the switches the active runtime reads are offered.
const later = ['proportions', 'no_fade', 'radial_blur', 'lod0'];
const options = (extra = []) => {
  const added = later.filter(key => extra.includes(key));
  return {
    file: 'ef-vulkan-options.ini', section: '[native]', error: 'options',
    fields: [...Object.keys(defaults), ...added],
    defaults: { ...defaults, ...Object.fromEntries(added.map(key => [key, 'on'])) }
  };
};
const fail = key => Error(i18n.t(`backend.efmiVulkan.${key}`));

function choices(group, key) {
  if (!group.defaults) return modes;
  return key === 'hud_key' ? ['off', 'f6', 'f7', 'f8', 'f9'] : ['on', 'off'];
}

// Keep an existing file's comments, spacing, line endings and key order.
// An unrecognised file is never replaced with a generated configuration.
function read(file, group) {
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
    const entry = /^(\w+)[ \t]*=[ \t]*(\w+)$/.exec(line);
    if (!section || !entry || !fields.includes(entry[1]) || !choices(group, entry[1]).includes(entry[2]) || Object.hasOwn(values, entry[1])) return null;
    values[entry[1]] = entry[2];
    positions[entry[1]] = index;
  }
  if (group.defaults) return Object.keys(values).length ? { values: { ...group.defaults, ...values }, lines, positions } : null;
  return fields.every(key => Object.hasOwn(values, key)) ? { values, lines, positions } : null;
}

function settings(root, group) {
  try {
    return read(path.join(root, group.file), group)?.values || { readOnly: true };
  } catch {
    return { readOnly: true };
  }
}

const uidSettings = (root, nicknames = false) => settings(root, nicknames ? names : ids);
const nativeOptions = (root, extra) => settings(root, options(extra));

function checked(change) {
  return change && Object.hasOwn(change, 'field') && Object.hasOwn(change, 'value') && Object.keys(change).length === 2;
}

function setNativeOption(root, change, extra) {
  const group = options(extra);
  if (!checked(change) || !group.fields.includes(change.field) || !choices(group, change.field).includes(change.value)) {
    throw fail('invalidValue');
  }
  write(root, group, change.field, change.value);
}

function setUidSetting(root, change, namesEnabled = false) {
  if (!checked(change)) throw fail('invalidValue');
  const { value } = change;
  const isName = nicknameFields.has(change.field);
  if (isName && !namesEnabled) throw fail('namesUnavailable');
  const group = isName ? names : ids;
  const { fields } = group;
  const field = isName ? nicknameFields.get(change.field) : change.field;
  if (field === 'all' ? value !== 'inherit' : !fields.includes(field) || !modes.includes(value)) throw fail('invalidValue');
  write(root, group, field, value);
}

function write(root, group, field, value) {
  const { fields } = group;
  const file = path.join(root, group.file);
  let current;
  try { current = read(file, group); } catch { throw fail(group.error + 'Protected'); }
  if (!current) throw fail(group.error + 'Protected');
  const { values, lines, positions } = current;
  const targets = field === 'all' ? fields : [field];
  if (targets.every(key => values[key] === value)) return;
  for (const key of targets) {
    if (lines) {
      const index = positions[key];
      if (index === undefined) {
        const cr = lines[0].endsWith('\r') ? '\r' : '';
        if (lines.at(-1) === '') lines.splice(-1, 0, key + '=' + value + cr);
        else lines.push(key + '=' + value);
      } else {
        lines[index] = lines[index].replace(/(=[ \t]*)\w+/, '$1' + value);
      }
    }
    values[key] = value;
  }
  // Avoid writing a later switch into an older runtime's file when the
  // user edits a different field and still uses that switch's default.
  const keys = fields.filter(key => !later.includes(key) || values[key] !== 'on');
  const text = lines ? lines.join('\n') : [group.section, ...keys.map(key => `${key}=${values[key]}`), ''].join('\r\n');
  const bytes = Buffer.from(text, 'utf8');
  if (bytes.length > MAX_BYTES) throw fail(group.error + 'TooLarge');
  try { writeAtomic(file, bytes); } catch { throw fail(group.error + 'WriteFailed'); }
}

module.exports = { uidSettings, setUidSetting, nativeOptions, setNativeOption };
