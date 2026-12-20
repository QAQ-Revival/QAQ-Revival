'use strict';
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const { pipeline } = require('node:stream/promises');
const { execFile } = require('node:child_process');
const { promisify } = require('node:util');
const { RELEASE, MAX_BYTES, MAX_MANIFEST, validVersion, inspect, digest, checkSpace, checkName, fail } = require('./payload.cjs');

const REPO = 'https://github.com/QAQ-Revival/QAQ-Revival/releases/';
function portableAssets(release) {
  const version = release.tag_name?.slice(1);
  if (!validVersion(version) || release.tag_name !== 'v' + version || release.html_url !== REPO + 'tag/v' + version
    || release.draft || release.prerelease || !Array.isArray(release.assets)) return null;
  const name = 'QAQ-Revival-' + version + '-win-x64-portable.rar';
  function asset(filename, limit) {
    const matches = release.assets.filter(item => item?.name === filename);
    const item = matches[0], url = REPO + 'download/v' + version + '/' + filename;
    if (matches.length !== 1 || item.browser_download_url !== url || (item.state && item.state !== 'uploaded')
      || !Number.isSafeInteger(item.size) || item.size <= 0 || item.size > limit
      || (item.digest != null && !/^sha256:[a-f0-9]{64}$/i.test(item.digest))) return null;
    return { url, size: item.size, sha256: item.digest?.slice(7).toLowerCase() };
  }
  const archive = asset(name, 2 * 1024 ** 3), checksum = asset(name + '.sha256', 512);
  return archive && checksum ? { name, archive, checksum } : null;
}
async function downloadAsset(fetch, asset, file, signal, progress) {
  let url = asset.url;
  for (let redirects = 0; redirects <= 3; redirects++) {
    signal.throwIfAborted();
    const response = await fetch(url, { credentials: 'omit', redirect: 'manual', cache: 'no-store', signal });
    if ([301, 302, 303, 307, 308].includes(response.status)) {
      await response.body?.cancel();
      const next = new URL(response.headers.get('location'), url);
      if (!['https://release-assets.githubusercontent.com', 'https://objects.githubusercontent.com'].includes(next.origin)
        || next.username || next.password) fail('untrusted');
      url = next.href;
      continue;
    }
    if (response.status !== 200 || !response.body || response.redirected) fail('downloadFailed');
    let received = 0;
    const hash = crypto.createHash('sha256');
    await pipeline(response.body, async function* (stream) {
      for await (const chunk of stream) {
        received += chunk.length;
        if (received > asset.size) fail('checksum');
        hash.update(chunk);
        progress?.(received, asset.size);
        yield chunk;
      }
    }, fs.createWriteStream(file, { flags: 'wx' }), { signal });
    const actual = hash.digest('hex');
    if (received !== asset.size || (asset.sha256 && asset.sha256 !== actual)) fail('checksum');
    return actual;
  }
  fail('untrusted');
}

// The bundled Windows UnRAR prints localized technical listings. Only ordinary files and
// directories are produced by package-release.cjs. Refuse other entry types before extraction.
function checkListing(text) {
  const seen = new Set();
  let bytes = 0;
  for (const record of text.split(/^\s*(?:Name|名称): /m).slice(1)) {
    const [raw, type, size] = record.split(/\r?\n/, 3);
    const name = raw.replaceAll('\\', '/');
    checkName(name);
    if (seen.has(name.toLowerCase())) fail('unsafePath', name);
    seen.add(name.toLowerCase());
    if (/^\s*(?:Type|类型): (?:Directory|目录)\s*$/.test(type)) continue;
    const match = /^\s*(?:Size|大小): (\d+)\s*$/.exec(size);
    if (!/^\s*(?:Type|类型): (?:File|文件)\s*$/.test(type) || !match) fail('unsafePath', name);
    bytes += Number(match[1]);
    if (bytes > MAX_BYTES || (name === RELEASE && Number(match[1]) > MAX_MANIFEST)) fail('badManifest', name);
  }
  if (!seen.has(RELEASE)) fail('badManifest', RELEASE);
  return bytes;
}
async function unpack(executable, archive, target, signal) {
  const run = (command, ...args) => promisify(execFile)(executable, [command, '-cfg-', '-p-', '-scfr', '-c-', ...args],
    { signal, windowsHide: true, maxBuffer: 32 * 1024 ** 2, encoding: 'utf8' });
  const { stdout } = await run('lt', archive);
  checkSpace(path.dirname(target), checkListing(stdout));
  fs.mkdirSync(target);
  await run('x', '-idq', '-ol-', '-o-', archive, target + path.sep);
}
async function prepareDownload({ root, directory, fetch, assets, signal, progress, unrarHash, extract = unpack }) {
  const { archive, checksum, name } = assets;
  if (!inspect(root, 'resources/UnRAR.exe')) fail('unpack');
  const rar = path.join(directory, name), sidecar = rar + '.sha256';
  checkSpace(root, archive.size);
  const network = AbortSignal.any([signal, AbortSignal.timeout(30 * 60 * 1000)]);
  await downloadAsset(fetch, checksum, sidecar, network);
  const line = fs.readFileSync(sidecar, 'utf8').trimEnd();
  const expected = line.slice(0, 64).toLowerCase();
  if (!/^[a-f0-9]{64}$/.test(expected) || line.slice(64) !== '  ' + name
    || (archive.sha256 && archive.sha256 !== expected)) fail('checksum');
  if (await downloadAsset(fetch, archive, rar, network, progress) !== expected) fail('checksum');
  signal.throwIfAborted();
  progress(archive.size, archive.size, 'verifying');
  if (await digest(root, 'resources/UnRAR.exe', signal) !== unrarHash) fail('modifiedFile', 'resources/UnRAR.exe');
  const source = path.join(directory, 'payload');
  try { await extract(path.join(root, 'resources/UnRAR.exe'), rar, source, signal); }
  catch (error) {
    signal.throwIfAborted();
    if (error.file !== undefined) throw error;
    fail('unpack');
  }
  fs.unlinkSync(rar);
  fs.unlinkSync(sidecar);
  return digest(source, RELEASE, signal);
}
module.exports = { REPO, portableAssets, checkListing, prepareDownload, unpack };
