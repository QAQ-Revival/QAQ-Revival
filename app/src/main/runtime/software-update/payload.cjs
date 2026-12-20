'use strict';

// Shared with the detached updater. Keep this module independent of the installed application.
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');

const RELEASE = 'release-manifest.json';
const INSTALLED = 'installed-payload-manifest.json';
const EXE = 'QAQ-Revival.exe';
const PACKAGE = 'resources/app/package.json';
const MAX_BYTES = 4 * 1024 ** 3;
const MAX_MANIFEST = 16 * 1024 ** 2;
const HASH = /^[a-f0-9]{64}$/;
const ROOT_FILES = new Set([
  EXE, 'Start.cmd', 'Start.ps1', 'LICENSE', 'LICENSE.electron.txt', 'LICENSES.chromium.html',
  'README.txt', 'version', 'chrome_100_percent.pak', 'chrome_200_percent.pak', 'resources.pak',
  'd3dcompiler_47.dll', 'dxcompiler.dll', 'dxil.dll', 'ffmpeg.dll', 'icudtl.dat', 'libEGL.dll',
  'libGLESv2.dll', 'snapshot_blob.bin', 'v8_context_snapshot.bin', 'vk_swiftshader_icd.json',
  'vk_swiftshader.dll', 'vulkan-1.dll'
]);
function fail(code, name = '') {
  throw Object.assign(Error(code + (name ? ' ' + name : '')), { code, file: name });
}
function validVersion(version) {
  return typeof version === 'string' && /^(?:0|[1-9]\d*)(?:\.(?:0|[1-9]\d*)){2}$/.test(version)
    && version.split('.').every(n => Number(n) <= 65535);
}
function checkName(name) {
  const parts = name.split('/');
  for (const part of parts) {
    if (!part || /[\\:*?"<>|\x00-\x1f]|[. ]$|~\d/i.test(part)
      || /^(?:com[0-9¹²³]|lpt[0-9¹²³]|con|prn|aux|nul|conin\$|conout\$)(?:\.|$)/i.test(part)
      || /^(?:appdata|user-data|QAQ[MR]_DownloadCache|downloads?|saves?|cache|config\.json|\.git|\.env)$/i.test(part))
      fail('unsafePath', name);
  }
  if (ROOT_FILES.has(name) || name === RELEASE || /^(?:locales|local-components|resources)$/.test(name)
    || /^locales\/[\w-]+\.pak$/.test(name) || /^local-components\/.+/.test(name)
    || /^resources\/(?:app(?:\/(?:out|resources|node_modules)(?:\/.+)?|\/package(?:-lock)?\.json)?|(?:games|fix|dx12|autoinstall)(?:\/.+)?|(?:elevate|UnRAR|QaqrKeyHelper|texconv)\.exe|press_(?:f10|hotkey)\.(?:py|ps1)|README\.md|LICENSE-DirectXTex\.txt)$/.test(name)) {
    if (parts.some(part => /^data$/i.test(part)) && !name.startsWith('resources/app/node_modules/')) fail('unsafePath', name);
    return;
  }
  fail('unsafePath', name);
}

// Don't follow junctions, symlinks or hard links, even on the destination side.
function inspect(root, name, directory = false) {
  let file = root;
  const parts = name ? name.split('/') : [];
  for (let i = -1; i < parts.length; i++) {
    if (i >= 0) file = path.join(file, parts[i]);
    const stat = fs.lstatSync(file, { throwIfNoEntry: false });
    if (!stat) return null;
    if (stat.isSymbolicLink() || (i < parts.length - 1 || directory
      ? !stat.isDirectory() : !stat.isFile() || stat.nlink !== 1)) fail('unsafePath', name);
    if (i === parts.length - 1) return stat;
  }
}
function readJson(root, name) {
  const stat = inspect(root, name);
  if (!stat || stat.size > MAX_MANIFEST) fail('badManifest', name);
  try { return JSON.parse(fs.readFileSync(path.join(root, name), 'utf8')); }
  catch { fail('badManifest', name); }
}
async function digest(root, name, signal) {
  if (!inspect(root, name)) return null;
  const hash = crypto.createHash('sha256');
  for await (const chunk of fs.createReadStream(path.join(root, name), { signal })) hash.update(chunk);
  return hash.digest('hex');
}
function checkSpace(root, bytes) {
  const { bavail, bsize } = fs.statfsSync(root);
  if (bavail * bsize < bytes + 16 * 1024 ** 2) fail('space');
}
function validateApp(root, version) {
  const app = readJson(root, PACKAGE);
  if (app.productName !== 'QAQ-Revival' || app.version !== version || !validVersion(version)
    || app.main !== './out/main/index.js' || !inspect(root, EXE)) fail('wrongVersion');
}
function inventory(root, manifest, version, installed = false) {
  const data = readJson(root, manifest);
  if (installed && data?.product === 'QAQ-Revival' && data.version !== version) fail('localOverride');
  if (data?.product !== 'QAQ-Revival' || data.architecture !== 'x64' || data.version !== version
    || !data.files || typeof data.files !== 'object' || Array.isArray(data.files)) fail('badManifest', manifest);
  const names = new Set(), files = new Map();
  let total = 0;
  for (const [name, entry] of Object.entries(data.files)) {
    checkName(name);
    if (names.has(name.toLowerCase()) || name === RELEASE || !entry || typeof entry !== 'object') fail('badManifest', name);
    names.add(name.toLowerCase());
    if (entry.directory === true) continue;
    total += entry.size;
    if (!Number.isSafeInteger(entry.size) || entry.size < 0 || total > MAX_BYTES
      || typeof entry.sha256 !== 'string' || !HASH.test(entry.sha256)) fail('badManifest', name);
    files.set(name, entry);
  }
  for (const name of [EXE, PACKAGE, 'resources/app/out/main/index.js', 'resources/app/out/renderer/index.html',
    'resources/app/out/preload/index.js', 'resources/UnRAR.exe']) {
    if (!files.has(name)) fail('badManifest', name);
  }
  return { files, entries: data.files };
}
async function verifyPayload(root, version, pin, signal) {
  validateApp(root, version);
  if (!pin || await digest(root, RELEASE, signal) !== pin) fail('checksum', RELEASE);
  const { files, entries } = inventory(root, RELEASE, version);
  function walk(dir) {
    for (const item of fs.readdirSync(path.join(root, dir), { withFileTypes: true })) {
      const name = dir + item.name;
      if (name === RELEASE) continue;
      if (!Object.hasOwn(entries, name) || item.isSymbolicLink() || item.isDirectory() !== (entries[name].directory === true))
        fail('badManifest', name);
      if (item.isDirectory()) walk(name + '/');
    }
  }
  walk('');
  for (const [name, file] of files) {
    signal?.throwIfAborted();
    if (inspect(root, name)?.size !== file.size || await digest(root, name, signal) !== file.sha256) fail('checksum', name);
  }
  return files;
}

// A first portable install has only release-manifest.json. Never turn a scan of the user's
// directory into an ownership list, or take over an installation overlaid by a local build.
function installedFiles(root, from) {
  validateApp(root, from);
  const previous = inspect(root, INSTALLED) ? INSTALLED : RELEASE;
  if (!inspect(root, previous)) fail('noManifest');
  if (previous === INSTALLED && inspect(root, RELEASE) && readJson(root, RELEASE)?.version !== from) fail('localOverride');
  return inventory(root, previous, from, true).files;
}
function checkWritable(root, name, exists) {
  let dir = path.dirname(path.join(root, name));
  while (dir !== root && !fs.existsSync(dir)) dir = path.dirname(dir);
  fs.accessSync(dir, fs.constants.W_OK);
  if (exists) fs.accessSync(path.join(root, name), fs.constants.W_OK);
}
// Dry run and post-exit install use the very same checks.
async function planUpdate(root, source, { from, to, pin }, signal) {
  const old = installedFiles(root, from);
  if (!validVersion(to) || to.localeCompare(from, 'en', { numeric: true }) <= 0) fail('wrongVersion');
  const next = await verifyPayload(source, to, pin, signal);
  const installed = await digest(root, INSTALLED, signal), release = await digest(root, RELEASE, signal);
  if (installed && release && installed !== release) fail('collision', RELEASE);
  const changes = [], unchanged = [], summary = { added: 0, changed: 0, removed: 0, preserved: 0 };
  let bytes = 0;
  for (const name of new Set([...old.keys(), ...next.keys()])) {
    signal?.throwIfAborted();
    const stat = inspect(root, name), after = next.get(name)?.sha256 || null;
    if (stat && !old.has(name)) fail('collision', name);
    const before = stat ? await digest(root, name, signal) : null;
    if (before && before !== old.get(name).sha256) {
      if (after) fail('collision', name);
      summary.preserved++;
      continue;
    }
    if (before === after) {
      if (after) unchanged.push(name);
      continue;
    }
    checkWritable(root, name, before);
    bytes += stat?.size || 0;
    summary[!before ? 'added' : !after ? 'removed' : 'changed']++;
    changes.push({ name, before, after });
  }
  checkWritable(root, RELEASE, release);
  checkWritable(root, INSTALLED, installed);
  changes.push({ name: RELEASE, before: release, after: pin }, { name: INSTALLED, before: installed, after: pin });
  checkSpace(root, bytes + MAX_MANIFEST * 2);
  return { changes, unchanged, summary, backupBytes: bytes + MAX_MANIFEST * 2 };
}
module.exports = { RELEASE, INSTALLED, EXE, MAX_BYTES, MAX_MANIFEST, HASH, fail, validVersion, checkName,
  inspect, readJson, digest, checkSpace, validateApp, installedFiles, planUpdate };
