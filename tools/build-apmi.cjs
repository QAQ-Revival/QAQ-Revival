'use strict';

// Packs APMI, the 3DMigoto scripts for Azur Promilia, from the pinned upstream submodule. The files are the ones of
// upstream's release, byte for byte; the runtime DLL comes from the xxmi-runtime component.
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const { spawnSync } = require('node:child_process');
const root = path.resolve(__dirname, '..');
const source = path.join(root, 'native/apmi-package');
const REPOSITORY = 'https://github.com/myparsleycat/APMI-Package';
// Upstream gives a release its number while packaging, so the commit does not carry it. Change both together.
const RELEASE = { version: '0.5.0', commit: 'bdd7c92faf29c17b545cf96c7925a665f0fbf108' };
const MAIN = 'Core/APMI/main.ini';

function git(...args) {
  const result = spawnSync('git', args, { cwd: source, windowsHide: true, maxBuffer: 64 * 1024 * 1024 });
  if (result.error || result.status) throw Error(result.error?.message || String(result.stderr).trim() || `git ${args[0]} failed (${result.status})`);
  return result.stdout;
}
// The two lines upstream's scripts/package_release.py writes. Mods compare the number: 0.5.0 is 0.50.
function numbered(text, version) {
  const [major, minor, patch] = version.split('.');
  for (const [pattern, line] of [[/^global \$version = [^\r\n]*/gm, `global $version = ${major}.${minor}${patch}`],
    [/^data = "APMI [^"\r\n]* \(F12: GUIDE\)"/gm, `data = "APMI ${version} (F12: GUIDE)"`]]) {
    if (text.match(pattern)?.length !== 1) throw Error(`${MAIN} no longer has exactly one line like: ${line}`);
    text = text.replace(pattern, () => line);
  }
  return text;
}
function build({ output = path.join(root, 'local-components/apmi-core') } = {}) {
  const sourceCommit = String(git('rev-parse', 'HEAD')).trim();
  if (sourceCommit !== RELEASE.commit) throw Error(`native/apmi-package is at ${sourceCommit.slice(0, 12)}; set RELEASE in tools/build-apmi.cjs to the release this commit was published as`);
  const names = String(git('ls-files', '-z', '--', 'Core', 'd3dx.ini')).split('\0').filter(Boolean);
  if (!names.includes('d3dx.ini') || !names.includes(MAIN)) throw Error('APMI-Package has another layout; review it first');
  fs.rmSync(output, { recursive: true, force: true });
  const files = {};
  const pack = (relative, bytes) => {
    const file = path.join(output, relative);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, bytes);
    files[relative] = crypto.createHash('sha256').update(bytes).digest('hex');
  };
  // From the commit rather than the working tree, whose line endings depend on the machine's git settings.
  const committed = name => git('cat-file', 'blob', `HEAD:${name}`);
  for (const name of names) pack(name, name === MAIN ? Buffer.from(numbered(committed(name).toString('utf8'), RELEASE.version)) : committed(name));
  pack('licenses/APMI-Package.txt', committed('LICENSE'));
  pack('licenses/SOURCES.txt', Buffer.from(`APMI-Package ${RELEASE.version}, GPL-3.0\n${REPOSITORY}/tree/${sourceCommit}\nUnmodified. The release number in ${MAIN} is written while packaging, as upstream's scripts/package_release.py does.\n`));
  const manifest = { source: REPOSITORY, sourceCommit, version: RELEASE.version, files };
  fs.writeFileSync(path.join(output, 'component.json'), JSON.stringify(manifest, null, 2) + '\n');
  console.log(`Packed APMI ${manifest.version} (${sourceCommit.slice(0, 12)})`);
  return manifest;
}
if (require.main === module) build();
module.exports = { build };
