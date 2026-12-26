'use strict';

// Check the portable file list before creating either release archive.
const fs = require('node:fs');
const path = require('node:path');
const RELEASE = 'release-manifest.json';
const EXE = 'QAQ-Revival.exe';
const PACKAGE = 'resources/app/package.json';
const MAX_BYTES = 4 * 1024 ** 3;
const MAX_MANIFEST = 16 * 1024 ** 2;
const HASH = /^[a-f0-9]{64}$/;
const ROOT_FILES = new Set([EXE, 'Mira.exe', 'LICENSE', 'README.txt']);
function fail(code, name = '') {
  throw Object.assign(Error(code + (name ? ' ' + name : '')), { code, file: name });
}
function validVersion(version) {
  return typeof version === 'string' && /^(?:0|[1-9]\d*)(?:\.(?:0|[1-9]\d*)){2}$/.test(version)
    && version.split('.').every(n => Number(n) <= 65535);
}
function checkName(name) {
  if (name.toLowerCase() === 'local-components/d3d11-xxmi.dll') fail('obsoleteRuntime', name);
  const parts = name.split('/');
  for (const part of parts) {
    if (!part || /[\\:*?"<>|\x00-\x1f]|[. ]$|~\d/i.test(part)
      || /^(?:com[0-9¹²³]|lpt[0-9¹²³]|con|prn|aux|nul|conin\$|conout\$)(?:\.|$)/i.test(part)
      || /^(?:appdata|user-data|QAQ[MR]_DownloadCache|downloads?|saves?|cache|config\.json|\.git|\.env)$/i.test(part))
      fail('unsafePath', name);
  }
  if (ROOT_FILES.has(name) || name === RELEASE || /^(?:local-components|resources)$/.test(name)
    || /^local-components\/.+/.test(name)
    || /^resources\/(?:app(?:\/(?:out|resources)(?:\/.+)?|\/package(?:-lock)?\.json)?|(?:games|fix|dx12|autoinstall)(?:\/.+)?|(?:elevate|UnRAR|QaqrKeyHelper|texconv)\.exe|press_(?:f10|hotkey)\.(?:py|ps1)|README\.md|LICENSE-DirectXTex\.txt)$/.test(name)) {
    if (parts.some(part => /^data$/i.test(part))) fail('unsafePath', name);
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
function validateApp(root, version) {
  const app = readJson(root, PACKAGE);
  if (app.productName !== 'QAQ-Revival' || app.version !== version || !validVersion(version)
    || app.main !== './out/main/index.js' || !inspect(root, EXE)) fail('wrongVersion');
}
function inventory(root, manifest, version, data = readJson(root, manifest)) {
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
module.exports = { RELEASE, validateApp, inventory };
