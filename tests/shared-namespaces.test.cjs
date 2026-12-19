const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { findSharedNamespaceFiles } = require('../app/src/main/imports/shared-namespaces.cjs');

function collection(t, files) {
  const base = fs.realpathSync(os.tmpdir());
  const root = path.join(fs.mkdtempSync(path.join(base, 'qaqr-namespaces-')), 'Outfits');
  t.after(() => fs.rmSync(path.dirname(root), { recursive: true, force: true }));
  for (const [name, content] of Object.entries(files)) {
    const file = path.join(root, name);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, content);
  }
  return { root, dirs: names => names.map(name => path.join(root, name)) };
}
const controller = 'namespace = Outfits\\Menu\n[Constants]\nglobal persist $outfit = 0\n[ResourceMenu]\nfilename = Textures\\menu.dds\n';

test('a parent-folder controller and the files it loads are kept once for the Mods that use it', t => {
  const c = collection(t, {
    'Controller.ini': controller,
    'Textures/menu.dds': 'dds',
    'readme.txt': 'notes',
    'A/a.ini': '[TextureOverrideA]\nhash = 1\nif $\\Outfits\\Menu\\outfit == 0\nendif\n',
    'B/b.ini': '[TextureOverrideB]\nhash = 2\n; $\\Outfits\\Menu\\outfit only mentioned in a comment\n'
  });
  assert.deepEqual(findSharedNamespaceFiles(c.root, c.dirs(['A', 'B'])), { files: ['Controller.ini', path.join('Textures', 'menu.dds')], users: [0] });
  // Importing the whole collection as one Mod leaves nothing outside it.
  assert.deepEqual(findSharedNamespaceFiles(c.root, [c.root]), { files: [], users: [] });
});

test('a controller in a folder that is not imported is found, along with the namespaces it uses in turn', t => {
  const c = collection(t, {
    'Shared/Controller.ini': controller.replace('filename = Textures\\menu.dds\n', 'run = CommandList\\Outfits\\Keys\\Apply\n'),
    'Shared/Keys.ini': 'namespace = Outfits\\Keys\n[CommandListApply]\n',
    'Shared/DISABLED_Controller.ini': controller,
    'Unused/Other.ini': 'namespace = Unrelated\n[Constants]\n',
    'Unused/Base.ini': 'namespace = Outfits\n[Constants]\nglobal $shown = 1\n',
    'Chars/A/a.ini': '[TextureOverrideA]\nrun = CommandList\\OUTFITS\\menu\\Toggle\n',
    'Chars/B/b.ini': 'namespace = Outfits\\B\n[TextureOverrideB]\nhash = 2\n',
    'Chars/C/c.ini': '[TextureOverrideC]\nif $\\Outfits\\B\\shown\nendif\n'
  });
  const result = findSharedNamespaceFiles(c.root, c.dirs(['Chars/A', 'Chars/B', 'Chars/C']));
  // The namespace declared inside an imported Mod (Outfits\B) is already installed with it.
  assert.deepEqual(result, { files: [path.join('Shared', 'Controller.ini'), path.join('Shared', 'Keys.ini')], users: [0] });
});

test('a namespace that nothing refers to is left out', t => {
  const c = collection(t, {
    'Controller.ini': controller,
    'A/a.ini': '[TextureOverrideA]\nhash = 1\n',
    'B/b.ini': '[TextureOverrideB]\nhash = 2\n'
  });
  assert.deepEqual(findSharedNamespaceFiles(c.root, c.dirs(['A', 'B'])), { files: [], users: [] });
});
