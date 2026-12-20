'use strict';

// Run after deploying a reviewed local build, with the original manifest digest from an
// independent release archive. Without --write this only reports coverage and discrepancies.
// The build and the release digest are trusted operator inputs. Never inventory the installation.
const fs = require('node:fs');
const path = require('node:path');
const { parseArgs } = require('node:util');
const { TEXCONV } = require('../app/src/main/textures/texconv.cjs');
const receipt = require('../app/src/main/runtime/software-update/receipt.cjs');
const { RELEASE, INSTALLED, PACKAGE, HASH, EXE, checkName, inspect, readJson, digest, fail, validateApp,
  validVersion, inventory, manifestBytes, installedFiles } = require('../app/src/main/runtime/software-update/payload.cjs');
const { readState, writeRecord } = require('../app/src/main/runtime/software-update/transaction.cjs');
const components = require('./component-repositories.json');

function outside(parent, child) {
  const relative = path.relative(parent, child);
  return relative === '..' || relative.startsWith('..' + path.sep) || path.isAbsolute(relative);
}
function buildPaths(build, old) {
  const names = new Set([...old.keys(), ...receipt.DIRECTX]);
  function visit(folder) {
    if (!inspect(build, folder, true)) return;
    for (const item of fs.readdirSync(path.join(build, folder), { withFileTypes: true })) {
      const name = folder + '/' + item.name;
      if (item.isSymbolicLink()) fail('unsafePath', name);
      if (item.isDirectory()) visit(name);
      else if (item.isFile()) names.add(name);
      else fail('unsafePath', name);
    }
  }
  visit('resources/app/out');
  const folders = new Set(['local-components/efmi-vulkan', 'local-components/wwmi-dx12']);
  for (const entry of Object.values(components)) {
    for (const { output } of Object.values(entry.targets || {})) {
      if (/^local-components\/[\w-]+$/.test(output)) folders.add(output);
    }
  }
  for (const folder of folders) visit(folder);
  return [...names].sort();
}

async function deploymentReceipt({ root, build, baseSha256, write = false }) {
  if (!root || !build || typeof baseSha256 !== 'string' || !HASH.test(baseSha256.toLowerCase()))
    throw Error('Usage: software-update-receipt.cjs --root <installation> --build <reviewed-portable-build> --base-sha256 <original-manifest-sha256> [--write]');
  root = path.resolve(root);
  build = path.resolve(build);
  if (!inspect(root, '', true) || !inspect(build, '', true)) fail('unsafePath');
  const a = fs.realpathSync.native(root), b = fs.realpathSync.native(build);
  if (!outside(a, b) || !outside(b, a)) fail('unsafePath');
  if (readState(root).pending) fail('interrupted');
  const base = manifestBytes(root, RELEASE);
  if (base.hash !== baseSha256.toLowerCase()) fail('checksum', RELEASE);
  if (inspect(root, INSTALLED) && await digest(root, INSTALLED) !== base.hash) fail('collision', INSTALLED);
  const original = base.data?.version, version = readJson(build, PACKAGE)?.version;
  if (!validVersion(original) || !validVersion(version) || version.localeCompare(original, 'en', { numeric: true }) <= 0)
    fail('wrongVersion');
  validateApp(root, version);
  validateApp(build, version);
  const old = inventory(root, RELEASE, original, base.data).files;
  const files = [], unverified = [], matches = new Set();
  let unchanged = 0;
  for (const name of buildPaths(build, old)) {
    if (!receipt.eligible(name, old)) continue;
    checkName(name);
    const source = inspect(build, name);
    if (!source) continue;
    const installed = inspect(root, name);
    if (!installed) continue;
    const actual = await digest(root, name);
    if (actual === old.get(name)?.sha256) {
      unchanged++;
      matches.add(name);
      continue;
    }
    const expected = source.size === installed.size && await digest(build, name);
    if (expected !== actual) {
      unverified.push(name);
      continue;
    }
    if (name === receipt.DIRECTX[0] && expected !== TEXCONV.sha256) fail('checksum', name);
    if (name === receipt.DIRECTX[1] && expected !== await digest(path.resolve(__dirname, '../runtime-resources'), 'LICENSE-DirectXTex.txt'))
      fail('checksum', name);
    files.push({ name, size: source.size, sha256: expected });
    matches.add(name);
  }
  const required = [PACKAGE, EXE, 'resources/UnRAR.exe', 'resources/app/out/main/index.js',
    'resources/app/out/preload/index.js', 'resources/app/out/renderer/index.html'];
  const missing = required.filter(name => !matches.has(name));
  const data = { format: receipt.FORMAT, location: receipt.location(root), original, base: base.hash, version, files };
  const report = { original, version, unchanged, verified: files.length,
    components: [...new Set(files.filter(f => f.name.startsWith('local-components/')).map(f => f.name.split('/')[1]))],
    missing, unverified, written: false };
  if (!write) return report;
  if (missing.length) fail('collision', missing[0]);
  if (!files.some(file => file.name === PACKAGE)) fail('badManifest', PACKAGE);
  const existing = inspect(root, receipt.RECEIPT) && await digest(root, receipt.RECEIPT);
  if (existing) await installedFiles(root, version);
  const seal = await receipt.protect(receipt.fingerprint(data));
  if (!seal || await receipt.protect(seal, true) !== receipt.fingerprint(data)) fail('receiptInvalid');
  if (readState(root).pending || await digest(root, RELEASE) !== base.hash || await digest(root, receipt.RECEIPT) !== existing)
    fail('previewChanged');
  writeRecord(path.join(root, receipt.RECEIPT), { data, seal });
  return { ...report, written: true };
}

if (require.main === module) {
  const { values } = parseArgs({ options: {
    root: { type: 'string' }, build: { type: 'string' }, 'base-sha256': { type: 'string' }, write: { type: 'boolean' }
  } });
  deploymentReceipt({ ...values, baseSha256: values['base-sha256'] })
    .then(result => console.log(JSON.stringify(result, null, 2)))
    .catch(error => { console.error(error.message); process.exitCode = 1; });
}
module.exports = { deploymentReceipt };
