const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { getModScripts, readScript } = require('../app/src/main/mods/ini-files.cjs');

function write(root, files) {
  for (const [name, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(root, name)), { recursive: true });
    fs.writeFileSync(path.join(root, name), text);
  }
}

test('a native package is read through its .efvk entries and parts; INI files are the fallback', t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'qaqm-scripts-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  write(root, {
    'ef-vulkan.mod': 'version = 1\nrequires = base-textures, entry-parts\nentry = Core/Menu.ini ; native menu\npart = Core/Menu.parts/001-key.efpart\nentry = Gone.ini\n',
    'Core/Menu.efvk': '\uFEFFnamespace = Pack\\Menu\n[Present]\n',
    'Core/Menu.parts/001-key.efpart': '[KeyNative]\nkey = F6\n',
    'Core/Menu.ini': '[KeyLegacy]\nkey = F5\n',
    'Gone.efvk': '[Constants]\n',
    'Shared.ini': '[CommandListShared]\n'
  });
  const scripts = getModScripts(root);
  assert.deepEqual(scripts.map(s => path.relative(root, s.file).replaceAll('\\', '/')), ['Core/Menu.efvk', 'Gone.efvk', 'Shared.ini']);
  assert.equal(readScript(scripts[0]), 'namespace = Pack\\Menu\n[Present]\n\n[KeyNative]\nkey = F6\n');
  assert.equal(path.relative(root, scripts[0].logical), path.join('Core', 'Menu.ini'));

  // A manifest the runtime rejects (here: a missing entry) leaves the INI files in charge.
  fs.rmSync(path.join(root, 'Gone.efvk'));
  assert.deepEqual(getModScripts(root).map(s => path.basename(s.file)), ['Menu.ini', 'Shared.ini']);
});
