'use strict';

// Only validated counts, version identifiers and known status values cross into the UI.
const { validShortcut } = require('../../../shared/efmr-shortcuts.mjs');
const PREFIXES = ['EFMR ready ', 'F10 reloaded ', 'F10 preparing ', 'Control reload preparing ', 'Reload shortcut key=',
  'UID controls ', 'UID scripts verified=', 'HUD ', 'scripts=', 'HDR output ']
  .map(text => Buffer.from(text));
const VERSION = /^(?:\d{1,5}\.){3}\d{1,5}$/;
const COMMIT = /^(?:[a-f\d]{12}|[a-f\d]{40})$/i;
const HEADER = /^EFMR ready ((?:\d{1,5}\.){3}\d{1,5}) (local|[a-f\d]{12})$/i;
const SCRIPTS = /^(?:scripts=\d+(?: (?:instructions|selectors|callbacks|compute_family)=\d+){0,4}(?: privatePasses=\d+ privateGraphics=[01])?|F10 reloaded \d+ scripts) nativeEntries=(\d{1,9}) fallbackPacks=(\d{1,9})(?: shaderPredicates=\d+ unsupportedRegex=\d+)?(?: shaderOverrides=\d+ shaderConflicts=\d+)?(?: unprovided=\d+)?$/;
const REQUEST = /^UID controls requested=(\d{1,2}) hidden=(\d{1,2})$/;
const LEGACY = /^UID scripts verified=(\d{1,9}) unrecognised=(\d{1,9})$/;
const SAMPLE = /^UID controls (?:off|waiting for Unity|starting|unavailable|external controller|waiting for canvas|active) confirmed=(\d{1,2})(?: seen=(\d{1,2}) hiddenReadback=(\d{1,2}) restored=(\d{1,2}))?$/;
const TARGET_BITS = 5, TARGET_MASK = (1 << TARGET_BITS) - 1;
const SHORTCUT = /^HUD shortcut (hold|toggle|conflict) key=(\w+)$/;
const RELOAD = /^Reload shortcut key=(\w+)$/;
const OPACITY = /^HUD opacity (idle|hidden|unavailable|restored|pending)$/;
// The last swapchain of the session decides. Reasons map to known codes only.
const HDR_ON = /^HDR output on layer=[^\s:]+ displayPeak=(\d{1,5}(?:\.\d+)?)(?: \(default 1000\))? windowsHdr=(on|off)(?: |$)/;
const HDR_OFF = /^HDR output off layer=[^\s:]+: (.+)$/;
const HDR_FAILED = /^HDR output failed layer=/;
const HDR_REASONS = new Map([
  ['disabled in efmr-hdr.ini', 'disabled'],
  ['display offers no A2B10G10R10/HDR10_ST2084', 'display'],
  ['an earlier HDR swapchain failed in this session', 'failed']
]);

function identity(version, commit) {
  if (typeof version !== 'string' || !VERSION.test(version) || version.split('.').some(n => Number(n) > 65535)) return null;
  const build = typeof commit === 'string' && COMMIT.test(commit) ? commit.slice(0, 12).toLowerCase() : null;
  return { version, build };
}

function blank() {
  return { loaded: null, scripts: null, request: null, legacy: null, sample: null, hdr: null, next: {},
    reloadKey: 'f10', pendingReloadKey: null };
}

function consume(state, line) {
  if (line.startsWith('EFMR ready ')) {
    const header = HEADER.exec(line);
    Object.assign(state, blank(), { loaded: header && identity(header[1], header[2]) });
    return;
  }
  if (!state.loaded) return;
  let match;
  if (line.startsWith('HDR output ')) {
    if ((match = HDR_ON.exec(line))) {
      const peak = Math.round(Number(match[1]));
      state.hdr = { state: 'on', peak: peak > 0 ? peak : null, windowsHdr: match[2] === 'on' };
    } else if ((match = HDR_OFF.exec(line))) {
      state.hdr = { state: 'off', reason: HDR_REASONS.get(match[1]) || 'other' };
    } else if (HDR_FAILED.test(line)) {
      state.hdr = { state: 'off', reason: 'failed' };
    }
  } else if (/^(?:F10|Control reload) preparing scripts in background$/.test(line)) {
    // Only a successful reload commits the new key. The default F10 has no log line of its own.
    state.pendingReloadKey = 'f10';
  } else if ((match = RELOAD.exec(line)) && validShortcut('reload_key', match[1], true)) {
    if (state.pendingReloadKey === null) state.reloadKey = match[1];
    else state.pendingReloadKey = match[1];
  } else if ((match = SHORTCUT.exec(line)) && match[2] !== 'off' && validShortcut('hud_key', match[2], true)) {
    state.next.hud = { state: match[1], key: match[2] };
  } else if ((match = OPACITY.exec(line))) {
    if (state.hud && state.hud.state !== 'conflict') state.hud = { ...state.hud, state: match[1] };
  } else if ((match = REQUEST.exec(line))) {
    const requested = Number(match[1]), hidden = Number(match[2]);
    if (requested > TARGET_MASK) return;
    // The same targets can switch from hide to show on F10.
    state.next.request = (hidden & ~requested) ? null : requested | (hidden << TARGET_BITS);
  } else if ((match = LEGACY.exec(line))) {
    state.next.legacy = { verified: Number(match[1]), review: Number(match[2]) > 0 };
  } else if ((match = SCRIPTS.exec(line))) {
    if (line.startsWith('F10 reloaded ')) state.reloadKey = state.pendingReloadKey ?? 'f10';
    state.pendingReloadKey = null;
    // These two optional lines precede the initial script summary and every
    // F10 summary. An omitted record must not inherit an older conflict.
    const next = state.next.request ?? null;
    if (next === null || next !== state.request) state.sample = null;
    state.request = next;
    state.legacy = state.next.legacy ?? null;
    state.hud = state.next.hud ?? null;
    state.scripts = { nativeEntries: Number(match[1]), fallbackPacks: Number(match[2]) };
    state.next = {};
  } else if ((match = SAMPLE.exec(line))) {
    const confirmed = Number(match[1]);
    const [seen, hiddenReadback, restored] = match.slice(2).map(value => value === undefined ? null : Number(value));
    if ((confirmed | seen | hiddenReadback | restored) > TARGET_MASK) return;
    if (seen !== null && ((confirmed & ~seen) || (hiddenReadback & ~seen))) return;
    if (state.request !== null && (((seen ?? confirmed) & ~(state.request & TARGET_MASK)) ||
        (hiddenReadback !== null && (hiddenReadback & ~(state.request >> TARGET_BITS))))) return;
    // A release to inherit can restore a field outside the new request mask.
    state.sample = { confirmed, seen, hiddenReadback, restored };
  }
}

// The final line may still be in flight. Re-read from its start on append.
// The returned cursor holds no bytes from the input.
function scan(bytes, previous = null) {
  const state = previous ? { ...previous.state, next: { ...previous.state.next } } : blank();
  let skip = previous?.skip || false, start = 0;
  while (start < bytes.length) {
    const end = bytes.indexOf(10, start);
    if (end < 0) {
      if (skip || bytes.length - start > 512) {
        skip = true;
        start = bytes.length;
      }
      break;
    }
    if (!skip && end - start <= 512 && PREFIXES.some(prefix =>
      bytes[start] === prefix[0] && end - start >= prefix.length &&
      bytes.compare(prefix, 0, prefix.length, start, start + prefix.length) === 0)) {
      const finish = bytes[end - 1] === 13 ? end - 1 : end;
      consume(state, bytes.toString('latin1', start, finish));
    }
    skip = false;
    start = end + 1;
  }
  return { state, skip, offset: (previous?.offset || 0) + start };
}

// Input is readLocal(...) plus the manifest already used to check the DLL
// digest. Never infer the installed commit from an unrelated downloaded build.
function snapshot(local, manifest, cursor, partial = false) {
  const same = local.nativeOutdated === false && local.nativeVersion === manifest?.version;
  const installed = identity(local.nativeVersion, same ? manifest?.sourceCommit : null);
  const state = cursor?.state;
  const loaded = state?.loaded ?? null;
  let comparison = 'unknown';
  if (installed && loaded) {
    if (installed.version !== loaded.version) comparison = 'versionMismatch';
    else if (!installed.build || !loaded.build) comparison = 'versionOnly';
    else comparison = installed.build === loaded.build ? 'match' : 'buildMismatch';
  }
  const result = { installed, loaded, comparison, partial, scripts: null, uid: null };
  if (!loaded || partial) return result;
  if (state.hdr) result.hdr = state.hdr;
  // Do not mix a half-written reload with the preceding script summary.
  if (Object.keys(state.next).length) return { ...result, partial: true };
  result.scripts = state.scripts;
  if (state.scripts) result.reloadKey = state.reloadKey;
  if (state.hud) result.hud = state.hud;
  if (state.legacy || state.request !== null || state.sample) {
    result.uid = {
      requested: state.request === null ? null : state.request & TARGET_MASK,
      verified: state.legacy?.verified ?? null,
      review: state.legacy?.review ?? null,
      confirmed: state.sample?.confirmed ?? null,
      seen: state.sample?.seen ?? null,
      hiddenReadback: state.sample?.hiddenReadback ?? null,
      restored: state.sample?.restored ?? null,
    };
  }
  return result;
}

module.exports = { scan, snapshot };
