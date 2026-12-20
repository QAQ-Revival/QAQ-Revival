const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const root = path.resolve(__dirname, '..');
const source = path.join(root, 'app/src');
const output = path.join(root, 'app/out');

async function buildApp() {
  // Keep Node modules unbundled so native dependencies and adjacent resources retain their paths.
  for (const name of ['main', 'preload', 'shared']) {
    const destination = path.join(output, name);
    fs.rmSync(destination, { recursive: true, force: true });
    fs.cpSync(path.join(source, name), destination, { recursive: true });
  }
  // Main and preload used to open a separate JSON file per locale and
  // feature. Resolve those static imports at build time.
  const resources = require(path.join(source, 'shared/i18n/resources.cjs'));
  fs.writeFileSync(path.join(output, 'shared/i18n/resources.cjs'),
    '"use strict";\nmodule.exports = JSON.parse(' + JSON.stringify(JSON.stringify(resources)) + ');\n');
  if (process.platform === 'win32' && process.arch === 'x64') {
    const dll = path.join(output, 'main/characters/character-index.dll');
    execFileSync('rustc', ['--edition=2021', '--crate-type=cdylib', '--crate-name=character_index',
      '-C', 'opt-level=3', '-C', 'strip=symbols', '-C', 'link-arg=/NOIMPLIB', '-C', 'link-arg=/Brepro',
      '--remap-path-prefix', root + '=/src', 'native/character-index/lib.rs', '-o', dll],
    { cwd: root, windowsHide: true, stdio: 'inherit' });
  }
  const { build } = await import('vite');
  await build({ configFile: path.join(root, 'vite.config.mjs') });
}

if (require.main === module) {
  buildApp().catch(error => {
    console.error(error);
    process.exitCode = 1;
  });
}

module.exports = { buildApp };
