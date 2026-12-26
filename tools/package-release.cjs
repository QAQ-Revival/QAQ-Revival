const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const { inventory, hash } = require('./package-files.cjs');
const root = path.resolve(__dirname, '..');
const { version } = require('../app/package.json');
const { isDeepStrictEqual } = require('node:util');
const updater = require('../app/src/main/runtime/software-update/payload.cjs');
function releaseNames(version) {
  if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version) || version.split('.').some(n => Number(n) > 65535)) {
    throw Error('app/package.json version must be a Windows-compatible major.minor.patch version');
  }
  const suffix = `-${version}-win-x64-portable.rar`;
  return { version, tag: `v${version}`, title: `Mira v${version}`, archive: 'Mira' + suffix, legacyArchive: 'QAQ-Revival' + suffix };
}
async function main() {
  const legacy = process.argv.includes('--legacy');
  const names = releaseNames(version);
  const archive = legacy ? names.legacyArchive : names.archive;
  const stage = path.resolve(process.env.QAQR_BUILD_DIR || path.join(root, 'build/Mira-portable')) + (legacy ? '-legacy' : '');
  const output = path.join(path.resolve(process.env.QAQR_RELEASE_DIR || path.join(root, 'release')), archive);
  const rar = process.env.QAQR_RAR_EXE || path.join(root, '.cache/release-tools/winrar/Rar.exe');
  if (fs.existsSync(output)) throw Error('Release archive already exists: ' + archive);
  // The compatibility package must pass the old root-file allowlist.
  updater.validateApp(stage, version);
  const { entries, files: listed } = updater.inventory(stage, updater.RELEASE, version);
  if (legacy === listed.has('Mira.exe')) throw Error('The portable folder does not match the requested archive');
  for (const executable of legacy ? ['QAQ-Revival.exe'] : ['Mira.exe', 'QAQ-Revival.exe']) {
    const elevationCheck = spawnSync('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', path.join(root, 'tools/stamp-manifest.ps1'), '-Executable', path.join(stage, executable), '-CheckOnly'], { encoding: 'utf8', windowsHide: true });
    if (elevationCheck.error) throw elevationCheck.error;
    if (elevationCheck.status !== 0) throw Error(executable + ' must request administrator privileges: ' + elevationCheck.stderr);
  }
  const required = [
    'LICENSE', 'README.txt', 'resources/app/resources/7za.exe', 'resources/app/resources/LICENSES.txt',
    'resources/app/resources/mega-worker/QAQRMegaWorker.exe', 'resources/app/resources/steam-bridge/steam-bridge.exe',
    'resources/app/resources/steam-bridge/LICENSE'
  ];
  for (const { targets } of Object.values(require('./component-repositories.json'))) {
    for (const { output } of Object.values(targets)) {
      if (output.startsWith('local-components/')) required.push(output + '/component.json');
    }
  }
  for (const name of required) {
    if (!listed.get(name)?.size) throw Error('Required portable file missing or empty: ' + name);
  }
  const files = await inventory(stage);
  for (const name of Object.keys(files)) {
    if (/^data(?:\/|$)/i.test(name) || /(^|\/)(user-data|QAQ[MR]_DownloadCache|AppData|test-results|\.git|\.env)(\/|$)|(^|\/)smoke-entry\.cjs$|\.smoke\.exe$|\.log$/i.test(name)) {
      throw Error('Release contains personal data or test files: ' + name);
    }
  }
  delete files[updater.RELEASE];
  if (!isDeepStrictEqual(files, entries)) throw Error('Portable files differ from release-manifest.json');
  fs.mkdirSync(path.dirname(output), { recursive: true });
  const commands = [['a', '-ma5', '-m5', '-r', '-idq', output, '.\\*']];
  if (process.env.GITHUB_ACTIONS !== 'true') commands.push(['t', '-idq', output]);
  for (const args of commands) {
    const result = spawnSync(rar, args, { cwd: stage, stdio: 'inherit', windowsHide: true });
    if (result.error) throw result.error;
    if (result.status !== 0) throw Error('RAR packaging/validation failed: ' + result.status);
  }
  const digest = await hash(output);
  fs.writeFileSync(output + '.sha256', digest + '  ' + archive + '\n');
  console.log(JSON.stringify({ release: archive, sha256: digest, bytes: fs.statSync(output).size }));
}
if (require.main === module) main().catch(error => { console.error(error); process.exitCode = 1; });
module.exports = { releaseNames };
