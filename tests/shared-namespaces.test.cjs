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

test('EFMR resolves manifest parts from the entry, keeps the whole declared provider and follows shader includes', t => {
  const manifest = 'version=1\nrequires=base-textures,entry-parts\nentry=control.ini\npart=parts/one.efpart\n';
  const c = collection(t, {
    'A/ef-vulkan.mod': manifest, 'A/control.efvk': '[Present]',
    'A/parts/one.efpart': 'run = CommandList\\Wardrobe\\Show',
    'A/control.ini': '[Present]\nrun=CommandList\\Legacy\\Run',
    'A/parts/orphan.efpart': 'run=CommandList\\Unused\\Run',
    'A/old.efvk': 'run=CommandList\\Unused\\Run',
    'Panel/ef-vulkan.mod': manifest + 'entry=skin.ini\n',
    'Panel/control.efvk': 'namespace=Wardrobe\n[CommandListShow]',
    'Panel/parts/one.efpart': 'run=CommandList\\Keys\\Use\n[ResourceThumb]\nfilename=assets/icon.dds',
    'Panel/skin.efvk': '[CustomShaderRead]\ncs = shaders/skin.hlsl',
    'Panel/shaders/skin.hlsl': '#include "base.hlsli"\n',
    'Panel/shaders/base.hlsli': 'float a;',
    'Panel/assets/icon.dds': 'needed', 'Panel/assets/other.dds': 'other',
    'Panel/parts/assets/icon.dds': 'wrong root',
    'Panel/old.efvk': 'namespace=Wardrobe\n[Constants]',
    'keys.vkini': 'namespace=Keys\n[CommandListUse]\n',
    'keys.ini': 'namespace=Fallback\n[Constants]',
    'unused.ini': 'namespace=Unused\n[Present]',
    'legacy.ini': 'namespace=Legacy\n[Present]'
  });
  const result = findSharedNamespaceFiles(c.root, c.dirs(['A']), { loader: 'efmr' });
  assert.deepEqual(result.users, [0]);
  assert.deepEqual(result.files.map(name => name.split(path.sep).join('/')).sort(), [
    'Panel/assets/icon.dds', 'Panel/control.efvk', 'Panel/ef-vulkan.mod', 'Panel/parts/one.efpart',
    'Panel/shaders/base.hlsli', 'Panel/shaders/skin.hlsl', 'Panel/skin.efvk', 'keys.vkini'
  ]);
  assert.deepEqual(findSharedNamespaceFiles(c.root, c.dirs(['A']), { loader: 'efmi' }).files, ['legacy.ini']);
});

test('a broken native package falls back to VKINI without collecting unused parts or path coincidences', t => {
  const c = collection(t, {
    'A/ef-vulkan.mod': 'version=1\nrequires=base-textures,entry-parts\nentry=a.ini\npart=missing.efpart',
    'A/a.efvk': '[Present]\nrun=CommandList\\Invalid\\Cmd',
    'A/a.vkini': '[Present]\nrun=CommandList\\Active\\Cmd ; $\\Invalid\\x\n[Resource]\nfilename = Assets\\Invalid\\Other.dds',
    'A/a.ini': '[Present]\nrun=CommandList\\Invalid\\Cmd', 'a.vkini': 'namespace=Active\n[Present]',
    'a.ini': 'namespace=Invalid\n[Present]', 'bad.ini': 'namespace=Invalid\n[Present]'
  });
  assert.deepEqual(findSharedNamespaceFiles(c.root, c.dirs(['A']), { loader:'efmr' }), { files: ['a.vkini'], users: [0] });
});
