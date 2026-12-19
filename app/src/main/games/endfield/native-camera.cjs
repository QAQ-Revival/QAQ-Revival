'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { isUtf8 } = require('node:buffer');
const i18n = require('../../../shared/i18n/core.cjs');
const { writeAtomic } = require('../../install/mi-forks.cjs');
const { padDefaults, validPadValue, validPad } = require('../../../shared/efmr-camera-pad.mjs');

// efmr-camera.ini beside the EFMR runtime: the free camera and the global field of view, and from later runtimes the
// depth of field and keyframes. Without the file the runtime leaves all off. Keys this page does not show (movement
// keys, other speeds) and comments stay as written. The rules follow native/efmr/src/game/camera_settings.cpp.
const FILE = 'efmr-camera.ini', SECTION = '[camera]', MAX_BYTES = 4096;
// The keys offered for the switch and hold actions.
const KEYS = ['off', 'f6', 'f7', 'f8', 'f9'];
// Every key action of the runtime with its default. Two actions cannot share a key.
const ACTIONS = { forward: 'w', back: 's', left: 'a', right: 'd', up: 'space', down: 'control', roll_left: 'q', roll_right: 'e',
  fast: 'shift', reset: 'home', hold: 'f6', toggle: 'off' };
const DEFAULTS = { enabled: 'on', toggle: 'off', pad_toggle: 'on', hold: 'f6', follow: 'off', fov: 'off', move_speed: 3, mouse_turn: 0.1 };
// Groups a runtime reads only from a version on: a key it does not know makes the whole file invalid there. `actions`
// are its keys with their defaults, which take part in the shared-key rule only while `flag` is on.
const FEATURES = {
  dof: {
    since: [1, 1, 0, 254], flag: 'dof',
    values: { dof: 'off', dof_focus: 'auto', dof_near: 0, dof_far: 4, dof_band: 0.25 },
    actions: { focus_closer: 'prior', focus_farther: 'next', blur_less: 'subtract', blur_more: 'add' }
  },
  path: {
    since: [1, 1, 0, 255], flag: 'path',
    values: { path: 'off', path_segment: 3, path_loop: 'off', path_ease: 'on' },
    actions: { path_add: 'insert', path_play: 'end', path_clear: 'delete' }
  },
  pad: { since: [1, 1, 0, 261], values: padDefaults, actions: {} },
  dolly: {
    since: [1, 1, 0, 262],
    values: { path_mode: 'normal', path_subject_distance: 5, path_target_fov: 35 }, actions: {}
  }
};
const FEATURE_DEFAULTS = Object.assign({}, ...Object.values(FEATURES).map(feature => feature.values));
const featureOf = name => Object.keys(FEATURES).find(id => Object.hasOwn(FEATURES[id].values, name) || Object.hasOwn(FEATURES[id].actions, name));
const supports = (version, feature) => {
  const parts = String(version || '').split('.').map(Number);
  if (parts.length !== 4 || parts.some(part => !Number.isInteger(part))) return false;
  const since = FEATURES[feature].since;
  for (let i = 0; i < 4; i++) if (parts[i] !== since[i]) return parts[i] > since[i];
  return true;
};
// A missing file is off. Turning it on writes a switch key, without which only the gamepad could switch.
const ABSENT = { ...DEFAULTS, enabled: 'off', toggle: 'f7' };
const number = (low, high) => value => {
  const n = typeof value === 'number' ? value : /^(?:\d+(?:\.\d*)?|\.\d+)$/.test(value) ? Number(value) : NaN;
  return Number.isFinite(n) && n > low && n <= high ? n : undefined;
};
const flag = value => ['on', 'off'].includes(value) ? value : undefined;
const bounded = (min, max) => value => {
  const n = number(0, max)(value);
  return n >= min ? n : undefined;
};
// From 0, which counts, to 10.
const blur = value => value === '0' || value === 0 ? 0 : number(0, 10)(value);
// Key names depend on the keyboard layout, so a file's own name is taken as written and left to the runtime.
const key = value => /^\S+$/.test(value) ? value.replace(/^vk_/, '') : undefined;
const PARSE = {
  enabled: flag, toggle: key, pad_toggle: flag, hold: key, follow: flag,
  fov: value => value === 'off' ? value : number(10, 150)(value),
  move_speed: number(0, 1000),
  mouse_turn: number(0, 10),
  dof: flag,
  dof_focus: value => {
    if (value === 'auto') return value;
    return bounded(0.1, 1000)(value);
  },
  dof_near: blur,
  dof_far: blur,
  dof_band: number(0, 1),
  path: flag,
  path_segment: bounded(0.2, 60),
  path_loop: flag,
  path_ease: flag,
  path_mode: value => ['normal', 'dolly_zoom'].includes(value) ? value : undefined,
  path_subject_distance: bounded(0.1, 1000),
  path_target_fov: bounded(1, 150),
  ...Object.fromEntries(Object.keys(padDefaults).map(field => [field, value => validPadValue(field, value) ? value : undefined]))
};
// Every key action, the depth of field's and the keyframes' included.
const ALL_ACTIONS = { ...ACTIONS, ...FEATURES.dof.actions, ...FEATURES.path.actions };
// Key names the runtime takes for an action (native/efmr/src/script/virtual_key.cpp), F10 excepted because it reloads
// (camera_settings.cpp). The runtime also takes other characters of the current keyboard layout; those are left to
// hand edits.
const KEY_NAMES_ACCEPTED = new Set([
  ...'abcdefghijklmnopqrstuvwxyz0123456789'.split(''),
  ...Array.from({ length: 24 }, (_, i) => `f${i + 1}`).filter(name => name !== 'f10'),
  ...Array.from({ length: 10 }, (_, i) => `numpad${i}`),
  'add', 'subtract', 'multiply', 'divide', 'decimal', 'up', 'down', 'left', 'right', 'prior', 'next', 'home', 'end',
  'insert', 'delete', 'space', 'return', 'back', 'tab', 'escape', 'shift', 'control', 'alt', 'oem_2', 'oem_5',
  'lbutton', 'rbutton', 'mbutton', 'xbutton1', 'xbutton2'
]);
// Actions set with any accepted key name; the switch and hold keys keep to KEYS.
const freeKey = name => Object.hasOwn(ALL_ACTIONS, name) && !Object.hasOwn(PARSE, name);
const isKey = name => PARSE[name] === key || freeKey(name);
const format = value => typeof value === 'number' ? String(Math.round(value * 1000) / 1000) : value;
const fail = name => Error(i18n.t(`backend.efmr.${name}`));

// Keep an existing file's comments, spacing, line endings, key order and the keys this page does not show.
// A file whose shown keys or layout this manager cannot read back is never replaced.
function read(file) {
  const stat = fs.lstatSync(file, { throwIfNoEntry: false });
  if (!stat) return { values: { ...ABSENT, ...FEATURE_DEFAULTS }, bound: {}, exists: false };
  if (!stat.isFile() || stat.size > MAX_BYTES) return null;
  const bytes = fs.readFileSync(file);
  if (!bytes.length || bytes.length > MAX_BYTES || !isUtf8(bytes) || bytes.includes(0)) return null;
  const lines = bytes.toString('utf8').split('\n');
  const values = { ...DEFAULTS, ...FEATURE_DEFAULTS }, positions = {}, bound = {};
  let section = false;
  for (const [index, raw] of lines.entries()) {
    const line = (index ? raw : raw.replace(/^\uFEFF/, '')).replace(/^[ \t\r]+|[ \t\r]+$/g, '');
    if (!line || line.startsWith(';') || line.startsWith('#')) continue;
    if (!section && line === SECTION) {
      section = true;
      continue;
    }
    const entry = /^([^=]*?)[ \t]*=[ \t]*(.*)$/.exec(line);
    if (!section || !entry) return null;
    const [, name, value] = entry;
    if (Object.hasOwn(ALL_ACTIONS, name)) bound[name] = value.replace(/^vk_/, '');
    if (freeKey(name)) {
      // The runtime refuses a file that names an action twice.
      if (Object.hasOwn(positions, name)) return null;
      positions[name] = index;
    }
    if (!Object.hasOwn(PARSE, name)) {
      if (/^pad_/i.test(name)) return null;
      continue;
    }
    const parsed = PARSE[name](value);
    if (parsed === undefined || Object.hasOwn(positions, name)) return null;
    values[name] = parsed;
    positions[name] = index;
  }
  return section && validPad(values) ? { values, lines, positions, bound, exists: true } : null;
}

// The key of every action that is bound once `values` apply: a group's keys count only while it is on.
function bindings(values, bound) {
  const keys = { ...ACTIONS, ...bound, toggle: values.toggle, hold: values.hold };
  for (const feature of Object.values(FEATURES)) {
    for (const [action, key] of Object.entries(feature.actions)) {
      if (values[feature.flag] === 'on') keys[action] ??= key;
      else delete keys[action];
    }
  }
  return keys;
}
// The first key that turning `feature` on would give two actions: { action, key, other }, or null.
function featureConflict(feature, values, bound) {
  const keys = bindings({ ...values, [FEATURES[feature].flag]: 'on' }, bound);
  for (const action of Object.keys(FEATURES[feature].actions)) {
    const key = keys[action];
    const other = key !== 'off' && Object.keys(keys).find(name => name !== action && keys[name] === key);
    if (other) return { action, key, other };
  }
  return null;
}
const KEY_NAMES = { prior: 'Page Up', next: 'Page Down', subtract: 'Num -', add: 'Num +', insert: 'Insert', end: 'End', delete: 'Delete' };
const keyName = key => KEY_NAMES[key] || key.toUpperCase();
function conflictError(feature, { action, key, other }) {
  return Error(i18n.t('backend.efmr.cameraFeatureKeyTaken', {
    feature: i18n.t(`backend.efmr.cameraFeatures.${feature}`), key: keyName(key), action, other
  }));
}

// What the page shows, with `exists` false while the file is missing. The groups the installed runtime `version`
// reads come with their values, and `blocked` names a key clash that keeps a group from being turned on.
function cameraSettings(root, version) {
  try {
    const current = read(path.join(root, FILE));
    if (!current) return { readOnly: true };
    const shown = Object.fromEntries(Object.entries(current.values).filter(([name]) => !featureOf(name)));
    const features = {};
    for (const id of Object.keys(FEATURES).filter(id => supports(version, id))) {
      for (const name of Object.keys(FEATURES[id].values)) shown[name] = current.values[name];
      const conflict = FEATURES[id].flag && current.values[FEATURES[id].flag] === 'off' && featureConflict(id, current.values, current.bound);
      features[id] = { blocked: conflict ? conflictError(id, conflict).message : null };
    }
    return { ...shown, ...(Object.keys(features).length ? { features } : {}), exists: current.exists };
  } catch {
    return { readOnly: true };
  }
}

// The keys of every action as the runtime binds them: { exists, readOnly?, actions: { name: { key, active } }, ... }.
// `active` is false for a group that is off, whose keys the runtime leaves unbound.
function cameraKeys(root, version) {
  try {
    const current = read(path.join(root, FILE));
    if (!current) return { readOnly: true };
    const { values, bound, exists } = current;
    const actions = {};
    for (const [name, fallback] of Object.entries(ALL_ACTIONS)) {
      const feature = featureOf(name);
      if (feature && !supports(version, feature)) continue;
      const keyOf = name === 'toggle' || name === 'hold' ? values[name] : bound[name] ?? fallback;
      actions[name] = { key: keyOf, active: !feature || values[FEATURES[feature].flag] === 'on' };
    }
    const pad = supports(version, 'pad') && Object.fromEntries(Object.keys(padDefaults).map(field => [field, values[field]]));
    return { exists, enabled: values.enabled, pad_toggle: values.pad_toggle, actions, ...(pad && { pad }) };
  } catch {
    return { readOnly: true };
  }
}

function normalize(change, version) {
  if (!change || typeof change !== 'object' || Array.isArray(change) || !Object.keys(change).length) throw fail('invalidValue');
  const next = {};
  for (const [name, value] of Object.entries(change)) {
    // A runtime that does not know the key would drop the whole file.
    if (featureOf(name) && !supports(version, featureOf(name))) throw fail('invalidValue');
    if (freeKey(name)) {
      const named = typeof value === 'string' ? value.replace(/^vk_/, '') : '';
      if (named !== 'off' && !KEY_NAMES_ACCEPTED.has(named)) throw fail('invalidValue');
      next[name] = named;
      continue;
    }
    let parsed = Object.hasOwn(PARSE, name) && (typeof value === 'number' || typeof value === 'string') ? PARSE[name](value) : undefined;
    if (typeof parsed === 'number') parsed = PARSE[name](Number(format(parsed)));
    if (parsed === undefined || (PARSE[name] === key && !KEYS.includes(parsed))) throw fail('invalidValue');
    next[name] = parsed;
  }
  return next;
}

function setCamera(root, change, version) {
  const next = normalize(change, version);
  const file = path.join(root, FILE);
  let current;
  try { current = read(file); } catch { throw fail('cameraProtected'); }
  if (!current) throw fail('cameraProtected');
  const { values, lines, positions, bound, exists } = current;
  if (!exists && next.enabled !== 'on') {
    // Only turning the camera on creates the file; a missing file already means off.
    if (Object.keys(next).every(name => name === 'enabled')) return;
    throw fail('invalidValue');
  }
  const currentOf = name => freeKey(name) ? bound[name] ?? ALL_ACTIONS[name] : values[name];
  const changed = Object.keys(next).filter(name => currentOf(name) !== next[name]);
  if (!changed.length) return;
  if (!validPad({ ...values, ...next })) throw fail('cameraKeyTaken');
  const nextBound = { ...bound, ...Object.fromEntries(Object.entries(next).filter(([name]) => freeKey(name))) };
  const keys = bindings({ ...values, ...next }, nextBound);
  for (const name of changed) {
    // A key of a group that is off stays unbound, so it shares nothing.
    if (isKey(name) && next[name] !== 'off' && Object.hasOwn(keys, name) &&
        Object.entries(keys).some(([action, bind]) => action !== name && bind === next[name])) {
      throw fail('cameraKeyTaken');
    }
    // Turning a group on binds its keys, which must not take another action's.
    const feature = Object.keys(FEATURES).find(id => FEATURES[id].flag === name);
    const conflict = feature && next[name] === 'on' && featureConflict(feature, { ...values, ...next }, nextBound);
    if (conflict) throw conflictError(feature, conflict);
  }
  for (const name of changed) {
    if (lines) {
      const index = positions[name];
      if (index === undefined) {
        const text = name + '=' + format(next[name]);
        const cr = lines[0].endsWith('\r') ? '\r' : '';
        if (lines.at(-1) === '') lines.splice(-1, 0, text + cr);
        else lines.push(text);
      } else {
        lines[index] = lines[index].replace(/(=[ \t]*)\S+/, (_, prefix) => prefix + format(next[name]));
      }
    }
    if (freeKey(name)) bound[name] = next[name];
    else values[name] = next[name];
  }
  const initial = [...new Set([...Object.keys(DEFAULTS), ...changed])];
  const text = lines ? lines.join('\n') : [SECTION, ...initial.map(name => name + '=' + format(currentOf(name))), ''].join('\r\n');
  const bytes = Buffer.from(text, 'utf8');
  if (bytes.length > MAX_BYTES) throw fail('cameraTooLarge');
  try { writeAtomic(file, bytes); } catch { throw fail('cameraWriteFailed'); }
}

module.exports = { cameraSettings, cameraKeys, setCamera, ACTIONS: ALL_ACTIONS };
