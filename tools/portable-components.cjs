const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { buildTargets } = require('./build-components.cjs');
const { releaseNames } = require('./package-release.cjs');
const root = path.resolve(__dirname, '..');
const targets = buildTargets({ desktop: true });

// Only GitHub's API gets the read token. The release assets are public.
function githubFetch(url, options) {
  if (process.env.GITHUB_TOKEN && new URL(url).origin === 'https://api.github.com') {
    options = { ...options, headers: { ...options.headers, Authorization: 'Bearer ' + process.env.GITHUB_TOKEN } };
  }
  return fetch(url, options);
}

// Use the same digest, archive and package checks as the updater, in a fresh build-only store.
// A fork keeps only its latest release, which may already be ahead of this manager tag.
async function reuseRelease(entry, revision, { base = root, fetch = githubFetch, log = console.log } = {}) {
  const { createComponentUpdates } = require('../app/src/main/install/component-updates.cjs');
  const { PACKAGES } = require('../app/src/main/install/component-packages.cjs');
  const name = path.basename(entry.output);
  const pkg = PACKAGES[name];
  if (!entry.release || !pkg || pkg.repository !== entry.repository) {
    log(name + ': no matching release repository, building from source');
    return false;
  }
  const build = path.join(base, 'build');
  fs.mkdirSync(build, { recursive: true });
  const storeDir = fs.mkdtempSync(path.join(build, 'download-'));
  try {
    const updates = createComponentUpdates({ name, repository: entry.repository, storeDir, fetch, load: pkg.load, versionOf: pkg.version });
    const { available, error } = await updates.check({ force: true });
    if (!available || available.sourceCommit !== revision) {
      log(name + ': building ' + revision + ' from source (' + (error || 'latest release is ' + available?.sourceCommit) + ')');
      return false;
    }
    try {
      await updates.update();
    } catch (error) {
      log(name + ': release unavailable or invalid, building from source (' + error.message + ')');
      return false;
    }
    const directory = path.join(storeDir, revision);
    if (JSON.parse(fs.readFileSync(path.join(directory, 'component.json'), 'utf8')).sourceDirty) {
      log(name + ': release built with local changes, building from source');
      return false;
    }
    const destination = path.join(base, entry.output);
    fs.mkdirSync(path.dirname(destination), { recursive: true });
    fs.renameSync(directory, destination);
    log('Using ' + available.tag + ' from ' + revision);
    return true;
  } finally {
    fs.rmSync(storeDir, { recursive: true, force: true });
  }
}

function collect(base = root) {
  // Keep each artifact separate until it is placed at the path in the build manifest.
  for (const { target, output } of targets) {
    const destination = path.join(base, output);
    fs.mkdirSync(path.dirname(destination), { recursive: true });
    fs.renameSync(path.join(base, 'build/native', 'native-' + target), destination);
  }
}

async function main([command, target]) {
  const output = (key, value) => fs.appendFileSync(process.env.GITHUB_OUTPUT, key + '=' + value + '\n');
  if (command === 'plan') {
    const names = releaseNames(require('../app/package.json').version);
    if (process.env.GITHUB_REF_NAME !== names.tag) throw Error('Expected release tag ' + names.tag);
    for (const [key, value] of Object.entries(names)) output(key, value);
    output('matrix', JSON.stringify({ include: targets }));
  } else if (command === 'fetch') {
    const entry = targets.find(item => item.target === target && item.release);
    if (!entry) throw Error('No component release for ' + target);
    const revision = execFileSync('git', ['rev-parse', 'HEAD:' + entry.source], { cwd: root, encoding: 'utf8' }).trim();
    output('reused', await reuseRelease(entry, revision));
  } else if (command === 'collect') {
    collect();
  } else throw Error('Unknown portable component command: ' + command);
}

if (require.main === module) main(process.argv.slice(2)).catch(error => { console.error(error); process.exitCode = 1; });
module.exports = { reuseRelease, collect };
