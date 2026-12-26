'use strict';

// Builds the OptiScaler package from the submodule: the upstream branch with QAQR's own commits on top. NVIDIA's files
// are not part of it: a game brings its DLSS runtime, and the DLSS 5 model is the user's to supply.
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const { spawnSync } = require('node:child_process');
const root = path.resolve(__dirname, '..');
const source = path.join(root, 'native/optiscaler');
const REPOSITORY = 'https://github.com/QAQ-Revival/OptiScaler', UPSTREAM = 'https://github.com/Dagherbou/OptiScaler_DLSSNR';

function run(file, args, options = {}) {
  const result = spawnSync(file, args, { cwd: source, windowsHide: true, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024, ...options });
  if (result.error || result.status) throw Error(result.error?.message || [result.stdout, result.stderr].filter(Boolean).join('\n').slice(-12000) || `${path.basename(file)} failed (${result.status})`);
  return (result.stdout || '').trim();
}
// Upstream's version, then how many commits of QAQR's are on top of it.
function version(own) {
  const notes = fs.readFileSync(path.join(source, 'OptiScaler/resource.h'), 'utf8');
  const part = name => new RegExp(`#define VER_${name}\\s+(\\d+)`).exec(notes)?.[1];
  const numbers = ['MAJOR_VERSION', 'MINOR_VERSION', 'HOTFIX_VERSION'].map(part);
  if (numbers.some(item => item === undefined)) throw Error('OptiScaler version not found');
  return [...numbers, own].join('.');
}
function build({ output = path.join(root, 'local-components/optiscaler') } = {}) {
  const vswhere = path.join(process.env['ProgramFiles(x86)'], 'Microsoft Visual Studio/Installer/vswhere.exe');
  const msbuild = run(vswhere, ['-latest', '-products', '*', '-requires', 'Microsoft.VisualStudio.Component.VC.Tools.x86.x64', '-find', 'MSBuild\\Current\\Bin\\MSBuild.exe']).split(/\r?\n/)[0];
  if (!msbuild) throw Error('MSBuild is missing');
  run(msbuild, ['OptiScaler.sln', '-t:Build', '-p:Configuration=Release', '-p:Platform=x64', '-m', '-nr:false', '-nologo', '-v:quiet', '-clp:ErrorsOnly']);
  const built = path.join(source, 'x64/Release/a'), external = path.join(source, 'external');
  const entries = {
    'OptiScaler.dll': path.join(built, 'OptiScaler.dll'),
    'nvngx.dll_dlssnr.dll': path.join(built, 'nvngx.dll_dlssnr.dll'),
    'libraries/libxess.dll': path.join(external, 'xess/bin/libxess.dll'),
    'licenses/OptiScaler.txt': path.join(source, 'LICENSE'),
    'licenses/RenoDX.txt': path.join(source, 'Licenses/RenoDX_ATTRIBUTION.txt'),
    'licenses/XeSS.txt': path.join(external, 'xess/LICENSE.txt'),
    'licenses/FidelityFX.md': path.join(external, 'FidelityFX-SDK/docs/license.md'),
    'licenses/DirectX.txt': path.join(external, 'directx_agility_sdk/LICENSE.txt')
  };
  const sourceCommit = run('git', ['rev-parse', 'HEAD']);
  const log = run('git', ['log', '--format=%H %an']).split(/\r?\n/).map(line => [line.slice(0, 40), line.slice(41)]);
  const own = log.findIndex(([, author]) => !['qaq-revival-publisher[bot]', 'mira-publisher[bot]'].includes(author));
  if (own < 0) throw Error('Fetch the upstream commit OptiScaler builds on before packaging');
  const base = log[own][0];
  fs.rmSync(output, { recursive: true, force: true });
  const files = {};
  const pack = (relative, bytes) => {
    const file = path.join(output, relative);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, bytes);
    files[relative] = crypto.createHash('sha256').update(bytes).digest('hex');
  };
  for (const [relative, file] of Object.entries(entries)) pack(relative, fs.readFileSync(file));
  pack('licenses/SOURCES.txt', Buffer.from(`OptiScaler with DLSS Neural Rendering, GPL-3.0\nBuilt from ${REPOSITORY}/tree/${sourceCommit}\n${own} commit(s) on top of ${UPSTREAM}/tree/${base}\nIts submodules, at the commits that tree records, are part of the corresponding source.\n`));
  const manifest = { source: REPOSITORY, sourceCommit, version: version(own), base, sourceDirty: !!run('git', ['status', '--porcelain', '--ignore-submodules=all']), files };
  fs.writeFileSync(path.join(output, 'component.json'), JSON.stringify(manifest, null, 2) + '\n');
  console.log(`Built OptiScaler ${manifest.version} (${sourceCommit.slice(0, 12)})`);
  return manifest;
}
if (require.main === module) build();
module.exports = { build };
