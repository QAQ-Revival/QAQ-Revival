'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const formats = require('../app/src/main/textures/formats.cjs');
const references = require('../app/src/main/textures/references.cjs');
const { scanLibrary } = require('../app/src/main/textures/scan.cjs');
const { createOptimizer, hashFile } = require('../app/src/main/textures/optimize.cjs');

const results = path.resolve(__dirname, '../test-results');
function scratch(t, name) {
  fs.mkdirSync(results, { recursive: true });
  const root = fs.mkdtempSync(path.join(results, name));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  return root;
}
function write(file, content) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, content);
  return file;
}

const DXGI = { BC7_UNORM: 98, BC7_UNORM_SRGB: 99, BC5_UNORM: 83, BC4_UNORM: 80, R8G8B8A8_UNORM: 28, R8G8B8A8_UNORM_SRGB: 29, R16G16B16A16_FLOAT: 10, R8G8_UNORM: 49 };
// A DDS file: DX10 header when `format` is given, else the legacy pixel format fields.
function dds({ width, height, mips = 1, format, fourCC, rgb, caps2 = 0, arraySize = 1, cube = false, data = true, extra = 0 }) {
  const header = Buffer.alloc(format ? 148 : 128);
  header.write('DDS ', 0, 'latin1');
  header.writeUInt32LE(124, 4);
  header.writeUInt32LE(0x1007 | (mips > 1 ? 0x20000 : 0), 8);
  header.writeUInt32LE(height, 12);
  header.writeUInt32LE(width, 16);
  header.writeUInt32LE(mips, 28);
  header.writeUInt32LE(32, 76);
  header.writeUInt32LE(caps2, 112);
  if (format) {
    header.writeUInt32LE(0x4, 80);
    header.write('DX10', 84, 'latin1');
    header.writeUInt32LE(DXGI[format], 128);
    header.writeUInt32LE(3, 132);
    header.writeUInt32LE(cube ? 0x4 : 0, 136);
    header.writeUInt32LE(arraySize, 140);
  } else if (fourCC) {
    header.writeUInt32LE(0x4, 80);
    header.write(fourCC, 84, 'latin1');
  } else if (rgb) {
    header.writeUInt32LE(rgb.flags, 80);
    header.writeUInt32LE(rgb.bits, 88);
    rgb.masks.forEach((mask, index) => header.writeUInt32LE(mask >>> 0, 92 + index * 4));
  }
  const info = formats.parseDds(Buffer.concat([header, Buffer.alloc(0)]), Number.MAX_SAFE_INTEGER);
  const size = data && info.format ? formats.textureBytes(info) + extra : 0;
  return Buffer.concat([header, Buffer.alloc(Math.max(0, size))]);
}

test('DDS headers give size, format, mip levels and layout for DX10, FourCC and mask formats', () => {
  const bc7 = formats.parseDds(dds({ width: 4096, height: 2048, mips: 13, format: 'BC7_UNORM_SRGB' }));
  assert.deepEqual([bc7.width, bc7.height, bc7.mips, bc7.format, bc7.cube, bc7.error], [4096, 2048, 13, 'BC7_UNORM_SRGB', false, undefined]);
  assert.equal(formats.parseDds(dds({ width: 256, height: 256, fourCC: 'DXT1' })).format, 'BC1_UNORM');
  assert.equal(formats.parseDds(dds({ width: 256, height: 256, fourCC: 'DXT5' })).format, 'BC3_UNORM');
  assert.equal(formats.parseDds(dds({ width: 256, height: 256, fourCC: 'ATI2' })).format, 'BC5_UNORM');
  const rgba = formats.parseDds(dds({ width: 64, height: 32, rgb: { flags: 0x41, bits: 32, masks: [0xff, 0xff00, 0xff0000, 0xff000000] } }));
  assert.deepEqual([rgba.format, rgba.mips], ['R8G8B8A8_UNORM', 1]);
  assert.equal(formats.parseDds(dds({ width: 64, height: 64, rgb: { flags: 0x41, bits: 32, masks: [0xff0000, 0xff00, 0xff, 0xff000000] } })).format, 'B8G8R8A8_UNORM');
  assert.equal(formats.parseDds(dds({ width: 64, height: 64, rgb: { flags: 0x20000, bits: 8, masks: [0xff, 0, 0, 0] } })).format, 'R8_UNORM');
  const legacyCube = formats.parseDds(dds({ width: 128, height: 128, fourCC: 'DXT1', caps2: 0x200 | 0xfc00 }));
  assert.deepEqual([legacyCube.faces, legacyCube.cube], [6, true]);
  const array = formats.parseDds(dds({ width: 128, height: 128, format: 'BC7_UNORM', arraySize: 4 }));
  assert.equal(array.arraySize, 4);
  const dx10Cube = formats.parseDds(dds({ width: 64, height: 64, format: 'R8G8B8A8_UNORM', cube: true }));
  assert.equal(dx10Cube.faces, 6);
});

test('malformed or partial DDS files are reported instead of guessed', () => {
  const good = dds({ width: 256, height: 256, mips: 9, format: 'BC7_UNORM' });
  const broken = (offset, value) => {
    const copy = Buffer.from(good);
    copy.writeUInt32LE(value, offset);
    return formats.parseDds(copy).error;
  };
  assert.equal(broken(0, 0x12345678), 'notDds');
  assert.equal(broken(4, 100), 'malformed');
  assert.equal(broken(16, 0), 'malformed');
  assert.equal(broken(28, 12), 'malformed', 'more levels than a 256 texture has');
  assert.equal(broken(140, 0), 'malformed', 'an empty array');
  assert.equal(broken(128, 9999), 'unsupportedFormat');
  assert.equal(formats.parseDds(good.subarray(0, 100)).error, 'notDds');
  assert.equal(formats.parseDds(good.subarray(0, 140)).error, 'malformed', 'DX10 extension cut off');
  assert.equal(formats.parseDds(good.subarray(0, 148), good.length - 1).error, 'truncated');
  assert.equal(formats.parseDds(dds({ width: 64, height: 64, fourCC: 'XYZW' })).error, 'unsupportedFormat');
});

test('PNG and JPEG sizes come from their headers, past large metadata blocks', async t => {
  const png = Buffer.alloc(33);
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]).copy(png);
  png.writeUInt32BE(13, 8);
  png.write('IHDR', 12, 'latin1');
  png.writeUInt32BE(2048, 16);
  png.writeUInt32BE(1024, 20);
  assert.deepEqual(formats.parsePng(png), { kind: 'png', width: 2048, height: 1024 });
  assert.equal(formats.parsePng(png.subarray(0, 20)).error, 'malformed');
  const app1 = Buffer.alloc(4 + 65000);
  app1.writeUInt16BE(0xffe1, 0);
  app1.writeUInt16BE(65002 > 65535 ? 0 : 65002, 2);
  const sof = Buffer.from([0xff, 0xc0, 0x00, 0x11, 0x08, 0x02, 0x00, 0x04, 0x00, 0x03]);
  const jpeg = Buffer.concat([Buffer.from([0xff, 0xd8]), app1.subarray(0, 65004), sof, Buffer.alloc(16)]);
  const root = scratch(t, 'textures-headers-');
  const file = write(path.join(root, 'photo.jpg'), Buffer.concat([jpeg, jpeg.subarray(0, 0)]));
  assert.deepEqual(await formats.readHeader(file, jpeg.length), { kind: 'jpg', width: 1024, height: 512 });
  const cut = write(path.join(root, 'cut.jpg'), jpeg.subarray(0, 1000));
  assert.equal((await formats.readHeader(cut, 1000)).error, 'malformed');
  assert.equal(formats.parseJpeg(Buffer.from([0x00, 0x01, 0x02, 0x03])).error, 'malformed');
});

test('memory estimates count every level, face and slice, rounding compressed levels up to whole blocks', () => {
  assert.equal(formats.textureBytes({ format: 'R8G8B8A8_UNORM', width: 1024, height: 1024 }), 4 * 1024 * 1024);
  assert.equal(formats.textureBytes({ format: 'BC7_UNORM', width: 4096, height: 4096 }), 16 * 1024 * 1024);
  assert.equal(formats.textureBytes({ format: 'BC1_UNORM', width: 4, height: 4, mips: 3 }), 8 * 3, 'levels below 4x4 still take a block');
  const chain = formats.textureBytes({ format: 'BC7_UNORM', width: 2048, height: 2048, mips: 12 });
  assert(chain > 2048 * 2048 * 4 / 3 - 1 && chain < 2048 * 2048 * 1.34);
  assert.equal(formats.textureBytes({ format: 'BC7_UNORM', width: 64, height: 64, faces: 6, arraySize: 2 }), 64 * 64 * 12);
  assert.equal(formats.fullChain(8192, 4096), 14);
});

function judge(files) {
  return references.judgeTextures(Object.entries(files).map(([file, text]) => ({ ...references.parseConfig(text, file), active: true })));
}
const verdict = (verdicts, file) => verdicts.get(path.resolve(file).toLowerCase());

test('a texture is convertible only when every use reaches a normal texture slot', () => {
  const dir = path.resolve('fixture-mod');
  const ini = path.join(dir, 'mod.ini');
  const verdicts = judge({
    [ini]: [
      '[TextureOverrideBody]', 'hash = 1234', 'this = ResourceBody', 'ps-t1 = ResourceNormal',
      '[TextureOverrideHair]', 'hash = 5678', 'Resource\\RabbitFX\\Diffuse = ref ResourceHair', 'run = CommandList\\RabbitFX\\Run',
      '[CommandListComposite]', 'cs-t0 = ResourceSkin', 'run = CustomShaderBlend',
      '[CustomShaderTint]', 'ps-t0 = ResourceTint', 'draw = 6, 0',
      '[CommandListPreset]', 'ResourcePreset = ref ResourceOutfit',
      '[CommandListUse]', 'cs-t3 = ResourcePreset',
      '[CommandListLayout]', 'ResourceOut = copy_desc ResourceLayout',
      '[TextureOverrideFixed]', 'this = ResourceFixed',
      '[ResourceBody]', 'filename = Body.dds',
      '[ResourceNormal]', 'filename = Textures/Body_N.dds',
      '[ResourceHair]', 'filename = Hair.dds',
      '[ResourceSkin]', 'filename = Skin.dds',
      '[ResourceTint]', 'filename = Tint.dds',
      '[ResourceOutfit]', 'filename = Outfit.dds',
      '[ResourceLayout]', 'filename = Layout.dds',
      '[ResourceFixed]', 'filename = Fixed.dds', 'format = R8G8B8A8_UNORM',
      '[ResourceIdle]', 'filename = Idle.dds',
      '[ResourceMask]', 'filename = BodyMask.dds',
      '[TextureOverrideMask]', 'this = ResourceMask'
    ].join('\n')
  });
  const reason = name => verdict(verdicts, path.join(dir, name))?.reason ?? null;
  assert.equal(reason('Body.dds'), null);
  assert.equal(reason('Textures/Body_N.dds'), null);
  assert.equal(reason('Hair.dds'), null, 'a framework material slot samples it');
  assert.equal(reason('Skin.dds'), 'dataUse', 'compute shaders read it');
  assert.equal(reason('Tint.dds'), 'dataUse', 'a custom shader may read pixels directly');
  assert.equal(reason('Outfit.dds'), 'dataUse', 'followed through an alias into a compute slot');
  assert.equal(reason('Layout.dds'), 'dataUse', 'its description sizes another resource');
  assert.equal(reason('Fixed.dds'), 'pinned');
  assert.equal(reason('Idle.dds'), 'unused');
  assert.equal(reason('BodyMask.dds'), 'dataName');
});

test('namespaced resources are judged by their uses in every file, and EFF textures are never rewritten', () => {
  const library = path.resolve('fixture-library');
  const shared = path.join(library, 'Shared', 'lib.ini');
  const user = path.join(library, 'Outfit', 'mod.ini');
  const verdicts = judge({
    [shared]: ['namespace = Local\\Shared', '[ResourcePattern]', 'filename = Pattern.dds', '[ResourceSafe]', 'filename = Safe.dds'].join('\n'),
    [user]: ['[TextureOverrideA]', 'this = Resource\\Local\\Shared\\Pattern', 'ps-t0 = Resource\\Local\\Shared\\Safe', '[CommandListB]', 'cs-t2 = Resource\\Local\\Shared\\Pattern'].join('\n'),
    [path.join(library, 'Eff', 'mod.ini')]: ['[Mod]', 'format=3', '[TextureT_1]', 'dds=textures/T_1.dds'].join('\n'),
    [path.join(library, 'Loose', 'mod.ini')]: ['[ResourceDecal]', 'filename = Decal.dds', '[CommandListX]', 'vs-t0 = Resource\\Unknown\\Space\\Decal'].join('\n')
  });
  assert.equal(verdict(verdicts, path.join(library, 'Shared', 'Pattern.dds')).reason, 'dataUse');
  assert.equal(verdict(verdicts, path.join(library, 'Shared', 'Safe.dds')).eligible, true);
  assert.equal(verdict(verdicts, path.join(library, 'Eff', 'textures', 'T_1.dds')).reason, 'replacementPackage');
  assert.equal(verdict(verdicts, path.join(library, 'Loose', 'Decal.dds')).reason, 'dataUse', 'an unresolved qualified name still counts against a resource of that name');
});

test('indirect custom shader and framework data reads veto an otherwise sampled texture', () => {
  const dir = path.resolve('fixture-shared-commands');
  const result = judge({
    [path.join(dir, 'provider.ini')]: [
      'namespace=Materials', '[ResourceA]', 'filename=a.dds', '[ResourceB]', 'filename=b.dds',
      '[CommandListBind]', 'ps-t0=ResourceA', '[TextureOverrideBody]', 'Resource\\RabbitFX\\Diffuse=ref ResourceB'
    ].join('\n'),
    [path.join(dir, 'consumer.ini')]: '[CustomShaderX]\nrun=CommandListLocal\n[CommandListLocal]\nrun=CommandList\\Materials\\Bind',
    [path.join(dir, 'framework.ini')]: 'namespace=RabbitFX\n[CommandListBlend]\ncs-t0=ResourceDiffuse'
  });
  for (const name of ['a.dds', 'b.dds']) assert.equal(verdict(result, path.join(dir, name)).reason, 'dataUse');
});

test('the scan counts referenced textures, marks those worth converting and plans each change', async t => {
  const root = scratch(t, 'textures-scan-');
  const mod = path.join(root, 'Alice', 'Dress');
  write(path.join(mod, 'mod.ini'), [
    '[TextureOverrideA]', 'this = ResourceHuge', 'ps-t1 = ResourceFlat', 'ps-t2 = ResourceNormal', 'ps-t3 = ResourceSmall', 'ps-t4 = ResourcePng', 'ps-t5 = ResourceWide',
    '[CommandListC]', 'cs-t0 = ResourceData',
    '[ResourceHuge]', 'filename = huge_d.dds',
    '[ResourceFlat]', 'filename = flat_d.dds',
    '[ResourceNormal]', 'filename = body_n.dds',
    '[ResourceSmall]', 'filename = small.dds',
    '[ResourcePng]', 'filename = big.png',
    '[ResourceWide]', 'filename = wide.dds',
    '[ResourceData]', 'filename = data_d.dds'
  ].join('\n'));
  write(path.join(mod, 'huge_d.dds'), dds({ width: 8192, height: 8192, mips: 14, format: 'BC7_UNORM_SRGB' }));
  write(path.join(mod, 'flat_d.dds'), dds({ width: 2048, height: 2048, format: 'R8G8B8A8_UNORM_SRGB' }));
  write(path.join(mod, 'body_n.dds'), dds({ width: 4096, height: 4096, mips: 13, format: 'BC5_UNORM' }));
  write(path.join(mod, 'small.dds'), dds({ width: 256, height: 256, mips: 9, format: 'BC7_UNORM' }));
  write(path.join(mod, 'wide.dds'), dds({ width: 2048, height: 2048, mips: 12, format: 'R16G16B16A16_FLOAT' }));
  write(path.join(mod, 'data_d.dds'), dds({ width: 2048, height: 2048, format: 'R8G8B8A8_UNORM' }));
  const png = Buffer.alloc(33);
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]).copy(png);
  png.write('IHDR', 12, 'latin1');
  png.writeUInt32BE(2048, 16);
  png.writeUInt32BE(2048, 20);
  write(path.join(mod, 'big.png'), png);
  write(path.join(mod, 'unused.dds'), dds({ width: 64, height: 64, format: 'BC7_UNORM' }));
  write(path.join(mod, 'broken.dds'), Buffer.from('not a texture'));
  const loose = path.join(root, 'Bob', 'Skins');
  write(path.join(loose, 'preview.png'), png);
  write(path.join(loose, 'skin.png'), png);
  const off = path.join(root, 'Alice', 'DISABLED_Old');
  write(path.join(off, 'mod.ini'), '[TextureOverrideX]\nthis = ResourceOld\n[ResourceOld]\nfilename = old.dds\n');
  write(path.join(off, 'old.dds'), dds({ width: 1024, height: 1024, mips: 11, format: 'BC7_UNORM' }));
  const mods = [
    { loader: 'xx', loaderLabel: 'XX', character: 'Alice', name: 'Dress', dir: mod, enabled: true },
    { loader: 'xx', loaderLabel: 'XX', character: 'Bob', name: 'Skins', dir: loose, enabled: true },
    { loader: 'xx', loaderLabel: 'XX', character: 'Alice', name: 'DISABLED_Old', dir: off, enabled: false }
  ];
  const result = await scanLibrary({ mods: mods.map(item => ({ ...item })), scope: 'enabled' });
  const byName = Object.fromEntries(result.textures.map(texture => [path.basename(texture.path), texture]));
  assert.equal(byName['old.dds'], undefined, 'a Mod that is off is outside the enabled scope');
  assert.equal(result.problems.malformed, 1);
  assert.deepEqual(byName['huge_d.dds'].flags, ['huge']);
  assert.deepEqual(byName['huge_d.dds'].plan, { format: 'BC7_UNORM_SRGB', width: 4096, height: 4096, mips: 13 });
  assert(byName['huge_d.dds'].saving > 60 * 1024 * 1024);
  assert.deepEqual(byName['flat_d.dds'].flags, ['noMips', 'uncompressed']);
  assert.deepEqual(byName['flat_d.dds'].plan, { format: 'BC7_UNORM_SRGB', width: 2048, height: 2048, mips: 12 });
  assert.deepEqual(byName['body_n.dds'].flags, ['oversized']);
  assert.deepEqual(byName['body_n.dds'].plan, { format: 'BC5_UNORM', width: 2048, height: 2048, mips: 12 });
  assert.deepEqual(byName['small.dds'].flags, []);
  assert.equal(byName['small.dds'].plan, null);
  assert.equal(byName['wide.dds'].reason, 'precision');
  assert.equal(byName['data_d.dds'].reason, 'dataUse');
  assert.equal(byName['big.png'].reason, 'notDds');
  assert.equal(byName['big.png'].vram, 2048 * 2048 * 4);
  assert.equal(byName['unused.dds'].counted, false, 'a file no configuration names is not loaded');
  assert.equal(byName['skin.png'].counted, true, 'a Mod without configuration counts its images');
  assert.equal(byName['preview.png'].counted, false);
  assert.equal(result.byCharacter[0].character, 'Alice');
  const all = await scanLibrary({ mods: mods.map(item => ({ ...item })), scope: 'all' });
  assert.equal(all.textures.find(texture => texture.path.endsWith('old.dds')).counted, true);
});

test('EFMR selects a whole manifest, assembles parts at their entry and falls back per package', async t => {
  const root = scratch(t, 'textures-native-');
  const file = (name, text) => write(path.join(root, name), text);
  const texture = dds({ width: 64, height: 64, format: 'R8G8B8A8_UNORM' });
  const script = name => '[ResourceA]\nfilename=' + name + '.dds\n[TextureOverrideA]\nps-t1=ResourceA';
  for (const name of ['entry/native.dds', 'pieces/native.dds', 'entry/ini.dds', 'entry/vk.dds',
    'stray.dds', 'off.dds', 'child/vk.dds', 'child/native.dds']) file(name, texture);
  const manifest = 'version=1\nrequires=base-textures,entry-parts\nentry=entry/main.ini\npart=pieces/body.efpart\npart=pieces/use.efpart';
  file('ef-vulkan.mod', manifest);
  file('entry/main.ini', script('ini'));
  file('entry/MAIN.vkini', script('vk'));
  file('entry/main.efvk', 'namespace=Shared\n[ResourceA]');
  file('pieces/body.efpart', '\ufefffilename="native.dds" ; path relative to main.efvk');
  file('pieces/use.efpart', '[CommandListUse]\nmaterial.diffuse=ref ResourceA');
  file('stray.efpart', script('stray'));
  file('loose.efvk', script('stray'));
  file('disabled-old.ini', '[CommandListUnsafe]\ncs-t0=Resource\\Shared\\A');
  file('off.ini', 'condition=0\n' + script('off'));
  file('DISABLED_saved/script.ini', '[CommandListUnsafe]\ncs-t0=Resource\\Shared\\A');
  file('child/ef-vulkan.mod', 'version=1\nrequires=base-textures\nentry=c.ini\nentry=missing.ini');
  file('child/c.efvk', script('native'));
  file('child/c.vkini', script('vk'));
  const mods = [{ dir: root, enabled: true, loader: 'efmr', name: 'Mod' }];
  const result = async () => (await scanLibrary({ mods })).textures;
  const counted = rows => rows.filter(row => row.counted).map(row => row.relative.replaceAll('\\', '/')).sort();
  const selected = await result();
  assert.deepEqual(counted(selected), ['child/vk.dds', 'entry/native.dds']);
  assert.deepEqual(counted(selected.filter(row => row.plan)), counted(selected));
  assert.ok(selected.filter(row => !row.counted).every(row => !row.plan));
  file('ef-vulkan.mod', manifest + '\nentry=child/c.ini');
  assert.deepEqual(counted(await result()), ['child/vk.dds', 'entry/vk.dds'], 'the nearer package owns c.efvk');
  file('ef-vulkan.mod', manifest + '\npart=missing.efpart');
  assert.deepEqual(counted(await result()), ['child/vk.dds', 'entry/vk.dds']);
});

test('EFMI backend picks one sibling and a disabled script cannot authorize conversion', async t => {
  const root = scratch(t, 'textures-bridge-');
  const file = (name, text) => write(path.join(root, name), text);
  for (const name of ['legacy', 'bridge', 'idle']) file(name + '.dds', dds({ width: 64, height: 64, format: 'R8G8B8A8_UNORM' }));
  const script = name => '[ResourceTex]\nfilename=' + name + '.dds\n[TextureOverrideDraw]\nthis=ResourceTex';
  file('a.ini', script('legacy'));
  file('a.vkini', Buffer.from('\ufeff' + script('bridge'), 'utf16le'));
  file('idle.ini', 'namespace=Store\n[ResourceIdle]\nfilename=idle.dds');
  file('DISABLED_old.ini', '[TextureOverrideX]\nthis=Resource\\Store\\Idle');
  const scan = backend => scanLibrary({ mods: [{ loader: 'efmi', backend, dir: root, enabled: true }] });
  for (const [backend, expected] of [['dx11', 'legacy.dds'], ['vulkan', 'bridge.dds']]) {
    const { textures } = await scan(backend);
    assert.deepEqual(textures.filter(row => row.plan).map(row => row.relative), [expected]);
    assert.equal(textures.find(row => row.relative === 'idle.dds').reason, 'unused');
  }
  assert.equal((await scan(null)).totals.optimizable, 0);
});

test('shared names, competing resource declarations and unknown consumers cannot prove a safe binding', async t => {
  const root = scratch(t, 'textures-shared-');
  const file = (name, text) => write(path.join(root, name), text);
  const img = dds({ width: 64, height: 64, format: 'R8G8B8A8_UNORM' });
  file('library/color.dds', img);
  file('library/res.ini', 'namespace=Store\n[ResourceTex]\nfilename=color.dds');
  file('draw/use.ini', '[TextureOverrideA]\nps-t0=Resource\\Store\\Tex');
  file('extra/script.ini', '[CommandListX]\ncs-t1=Resource\\Store\\Tex');
  const mods = ['library', 'draw', 'extra'].map(name => ({ dir: path.join(root, name), name, enabled: true, loader: 'efmr' }));
  const scan = async () => (await scanLibrary({ mods })).textures[0];
  assert.equal((await scan()).reason, 'dataUse');
  mods[2].loader = 'efmi';
  assert.ok((await scan()).plan, 'other loaders cannot consume the shared resource');
  file('draw/use.ini', '[TextureOverrideA]\nps-t0=Resource\\Unknown\\Tex');
  assert.equal((await scan()).reason, 'uncertain');
  file('draw/use.ini', '[TextureOverrideA]\nps-t0=Resource\\Store\\Tex\n[ResourceB]\nfilename=../library/color.dds\n[CommandListY]\ncs-t2=ResourceB');
  assert.equal((await scan()).reason, 'dataUse');
  file('draw/use.ini', 'namespace=Store\n[ResourceTex]\nfilename=../library/color.dds\n[TextureOverrideA]\nps-t0=ResourceTex');
  assert.equal((await scan()).reason, 'uncertain');
});

// A backend that writes a DDS of exactly the requested shape, or misbehaves on request.
function fakeBackend(options = {}) {
  const calls = [];
  return {
    id: 'fake', label: 'Fake', calls,
    probe: async () => ({ available: options.available !== false, reason: options.available === false ? 'missing' : undefined }),
    async convert(job) {
      calls.push(job);
      assert.notEqual(job.input, job.output);
      if (options.failAt === calls.length) throw Error('encoder crashed');
      const shape = options.wrongShape ? { ...job, width: job.width * 2 } : job;
      fs.writeFileSync(job.output, dds({ width: shape.width, height: shape.height, mips: shape.mips, format: shape.format }));
    }
  };
}
async function library(t) {
  const root = scratch(t, 'textures-optimize-');
  const mods = path.join(root, 'Mods');
  const items = [];
  for (const name of ['a', 'b', 'c']) {
    const file = write(path.join(mods, 'Alice', 'Dress', `${name}.dds`), dds({ width: 256, height: 256, format: 'R8G8B8A8_UNORM' }));
    const stat = fs.statSync(file);
    items.push({ path: file, size: stat.size, mtimeMs: stat.mtimeMs, plan: { format: 'BC7_UNORM', width: 256, height: 256, mips: 9 } });
  }
  const before = await Promise.all(items.map(item => hashFile(item.path)));
  return { root, mods, items, before, backups: path.join(root, 'backups') };
}

test('a run backs up each original before replacing it, and restoring puts the bytes back', async t => {
  const { mods, items, before, backups } = await library(t);
  const backend = fakeBackend();
  const optimizer = createOptimizer({ backupRoot: backups, backend });
  const progress = [];
  const result = await optimizer.run({ items, roots: [mods], onProgress: value => progress.push(value.done) });
  assert.equal(result.replaced, 3);
  assert.deepEqual(progress, [0, 1, 2, 3]);
  for (const item of items) assert.equal(formats.parseDds(fs.readFileSync(item.path)).format, 'BC7_UNORM');
  assert.deepEqual(fs.readdirSync(path.dirname(items[0].path)).sort(), ['a.dds', 'b.dds', 'c.dds'], 'no temporary files stay beside the Mod');
  const [run] = await optimizer.listRuns();
  assert.equal(run.runId, result.runId);
  assert(run.sizeAfter < run.sizeBefore);
  const restored = await optimizer.restore(run.runId);
  assert.deepEqual([restored.restored, restored.failed, restored.conflicts], [3, 0, []]);
  assert.deepEqual(await Promise.all(items.map(item => hashFile(item.path))), before);
  assert.deepEqual(await optimizer.listRuns(), []);
});

test('a failure or a wrong output midway puts every file of the run back', async t => {
  for (const options of [{ failAt: 3 }, { wrongShape: true }]) {
    const { mods, items, before, backups } = await library(t);
    const optimizer = createOptimizer({ backupRoot: backups, backend: fakeBackend(options) });
    await assert.rejects(optimizer.run({ items, roots: [mods] }), error => error.rolledBack === true);
    assert.deepEqual(await Promise.all(items.map(item => hashFile(item.path))), before);
    assert.deepEqual(await optimizer.listRuns(), []);
    assert.equal(optimizer.busy(), false);
  }
});

test('cancelling stops before the next file and rolls back the ones already done', async t => {
  const { mods, items, before, backups } = await library(t);
  const backend = fakeBackend();
  const optimizer = createOptimizer({ backupRoot: backups, backend });
  const running = optimizer.run({ items, roots: [mods], onProgress: value => { if (value.done === 2) optimizer.cancel(); } });
  await assert.rejects(running, error => error.canceled === true);
  assert.equal(backend.calls.length, 2);
  assert.deepEqual(await Promise.all(items.map(item => hashFile(item.path))), before);
});

test('files outside the Mod folders, changed since the scan, or not DDS are skipped untouched', async t => {
  const { root, mods, items, backups } = await library(t);
  const outside = write(path.join(root, 'elsewhere', 'x.dds'), dds({ width: 64, height: 64, format: 'R8G8B8A8_UNORM' }));
  fs.appendFileSync(items[1].path, 'x');
  const optimizer = createOptimizer({ backupRoot: backups, backend: fakeBackend() });
  const stat = fs.statSync(outside);
  const result = await optimizer.run({ items: [{ ...items[0], path: outside, size: stat.size, mtimeMs: stat.mtimeMs }, items[1]], roots: [mods] });
  assert.deepEqual([result.runId, result.replaced, result.skipped], [null, 0, 2]);
  assert.equal(formats.parseDds(fs.readFileSync(outside)).format, 'R8G8B8A8_UNORM');
  assert.deepEqual(fs.existsSync(backups) ? fs.readdirSync(backups) : [], []);
});

test('without a usable backend nothing runs, and restore leaves files changed after the run alone', async t => {
  const { mods, items, before, backups } = await library(t);
  assert.deepEqual(await createOptimizer({ backupRoot: backups }).status(), { available: false, reason: 'noBackend' });
  const missing = createOptimizer({ backupRoot: backups, backend: fakeBackend({ available: false }) });
  assert.equal((await missing.status()).reason, 'missing');
  await assert.rejects(missing.run({ items, roots: [mods] }), /missing/);
  const optimizer = createOptimizer({ backupRoot: backups, backend: fakeBackend() });
  const { runId } = await optimizer.run({ items, roots: [mods] });
  fs.writeFileSync(items[0].path, 'edited by the user');
  const restored = await optimizer.restore(runId);
  assert.deepEqual([restored.restored, restored.conflicts], [2, [items[0].path]]);
  assert.equal(fs.readFileSync(items[0].path, 'utf8'), 'edited by the user');
  assert.deepEqual(await Promise.all(items.slice(1).map(item => hashFile(item.path))), before.slice(1));
  assert.equal((await optimizer.listRuns())[0].status, 'partlyRestored');
  await optimizer.discard(runId);
  assert.deepEqual(await optimizer.listRuns(), []);
  await assert.rejects(optimizer.restore('../escape'), /Invalid run/);
});

// The bundled converter, run for real. The pinned checksum is checked before anything runs.
const { TEXCONV, createTexconvBackend } = require('../app/src/main/textures/texconv.cjs');
const texconvExe = path.resolve(__dirname, '../runtime-resources/texconv.exe');

test('the bundled texconv is the pinned release', async () => {
  assert.equal(await hashFile(texconvExe), TEXCONV.sha256);
});

test('texconv turns uncompressed textures into the requested block format, size and mip chain', async t => {
  const root = scratch(t, 'textures-texconv-');
  const backend = createTexconvBackend({ executable: texconvExe });
  assert.deepEqual(await backend.probe(), { available: true });
  const cases = [
    { source: { width: 256, height: 256, format: 'R8G8B8A8_UNORM_SRGB' }, plan: { format: 'BC7_UNORM_SRGB', width: 256, height: 256, mips: 9 } },
    { source: { width: 512, height: 256, format: 'R8G8B8A8_UNORM' }, plan: { format: 'BC7_UNORM', width: 256, height: 128, mips: 9 } },
    { source: { width: 128, height: 128, format: 'R8G8_UNORM' }, plan: { format: 'BC5_UNORM', width: 128, height: 128, mips: 8 } }
  ];
  for (const [index, { source, plan }] of cases.entries()) {
    const input = write(path.join(root, '输入 目录', `源 ${index}.dds`), dds(source));
    const before = await hashFile(input);
    const output = path.join(root, `输出 目录 ${index}`, `${index}.dds`);
    fs.mkdirSync(path.dirname(output), { recursive: true });
    await backend.convert({ input, output, ...plan });
    const info = formats.parseDds(fs.readFileSync(output), fs.statSync(output).size);
    assert.deepEqual([info.format, info.width, info.height, info.mips, info.error], [plan.format, plan.width, plan.height, plan.mips, undefined]);
    assert.equal(await hashFile(input), before, 'the input is only read');
    assert.deepEqual(fs.readdirSync(path.dirname(output)), [`${index}.dds`], 'nothing else is left beside the output');
  }
});

test('texconv is not run when it is missing or its checksum differs', async t => {
  const root = scratch(t, 'textures-texconv-check-');
  let started = 0;
  const wrong = createTexconvBackend({ executable: texconvExe, expected: { ...TEXCONV, sha256: '0'.repeat(64) }, onChild: () => { started += 1; } });
  assert.deepEqual(await wrong.probe(), { available: false, reason: 'checksum' });
  const input = write(path.join(root, 'a.dds'), dds({ width: 64, height: 64, format: 'R8G8B8A8_UNORM' }));
  await assert.rejects(wrong.convert({ input, output: path.join(root, 'b.dds'), format: 'BC7_UNORM', width: 64, height: 64, mips: 7 }), /checksum/);
  assert.equal(started, 0);
  assert.deepEqual(await createTexconvBackend({ executable: path.join(root, 'none.exe') }).probe(), { available: false, reason: 'missing' });
});

test('cancelling a conversion ends the texconv process', async t => {
  const root = scratch(t, 'textures-texconv-cancel-');
  const controller = new AbortController();
  let child = null;
  const backend = createTexconvBackend({ executable: texconvExe, onChild: process => { child = process; setTimeout(() => controller.abort(), 30); } });
  const input = write(path.join(root, 'big.dds'), dds({ width: 4096, height: 4096, format: 'R8G8B8A8_UNORM' }));
  const output = path.join(root, 'out.dds');
  await assert.rejects(backend.convert({ input, output, format: 'BC7_UNORM', width: 4096, height: 4096, mips: 13, signal: controller.signal }), error => error.canceled === true);
  assert.ok(child.exitCode !== null || child.signalCode !== null, 'the process has ended');
  assert.equal(fs.existsSync(output), false);
  assert.deepEqual(fs.readdirSync(root), ['big.dds']);
});
test('each processing switch removes its own step from the plan and from the estimate', () => {
  const { planTexture, planFor } = require('../app/src/main/textures/scan.cjs');
  const info = { kind: 'dds', width: 8192, height: 8192, mips: 1, format: 'R8G8B8A8_UNORM_SRGB', arraySize: 1, depth: 1 };
  const steps = key => ({ compress: key[0] === '1', downscale: key[1] === '1', mips: key[2] === '1' });
  const expected = {
    111: { format: 'BC7_UNORM_SRGB', width: 4096, height: 4096, mips: 13 },
    110: { format: 'BC7_UNORM_SRGB', width: 4096, height: 4096, mips: 1 },
    101: { format: 'BC7_UNORM_SRGB', width: 8192, height: 8192, mips: 14 },
    100: { format: 'BC7_UNORM_SRGB', width: 8192, height: 8192, mips: 1 },
    '011': { format: 'R8G8B8A8_UNORM_SRGB', width: 4096, height: 4096, mips: 13 },
    '010': { format: 'R8G8B8A8_UNORM_SRGB', width: 4096, height: 4096, mips: 1 },
    '001': { format: 'R8G8B8A8_UNORM_SRGB', width: 8192, height: 8192, mips: 14 }
  };
  for (const [key, plan] of Object.entries(expected)) assert.deepEqual(planTexture(info, 'color', steps(key)), plan, key);
  assert.deepEqual(planTexture(info, 'color', steps('000')), { reason: 'nothingToDo' });
  assert.deepEqual(planTexture(info, 'color'), expected[111], 'every step is on by default');
  const texture = { ...info, role: 'color', flags: ['huge', 'noMips', 'uncompressed'], vram: formats.textureBytes(info), blocked: null };
  assert.ok(planFor(texture, steps('100')).saving > 0);
  assert.ok(planFor(texture, steps('001')).saving < 0, 'a mip chain alone costs memory');
  assert.equal(planFor({ ...texture, blocked: 'dataUse' }, steps('111')).plan, null);
});

test('the scan sends a plan for every switch combination, and a run recomputes plans instead of trusting the request', async t => {
  const { selectForRun } = require('../app/src/main/textures/scan.cjs');
  const root = scratch(t, 'textures-steps-');
  const mod = path.join(root, 'Alice', 'Dress');
  write(path.join(mod, 'mod.ini'), ['[TextureOverrideA]', 'this = ResourceFlat', 'ps-t1 = ResourceHuge', '[CommandListC]', 'cs-t0 = ResourceData',
    '[ResourceFlat]', 'filename = flat.dds', '[ResourceHuge]', 'filename = huge.dds', '[ResourceData]', 'filename = data.dds'].join('\n'));
  write(path.join(mod, 'flat.dds'), dds({ width: 2048, height: 2048, format: 'R8G8B8A8_UNORM' }));
  write(path.join(mod, 'huge.dds'), dds({ width: 8192, height: 8192, mips: 14, format: 'BC7_UNORM' }));
  write(path.join(mod, 'data.dds'), dds({ width: 2048, height: 2048, format: 'R8G8B8A8_UNORM' }));
  const result = await scanLibrary({ mods: [{ loader: 'xx', loaderLabel: 'XX', character: 'Alice', name: 'Dress', dir: mod, enabled: true }] });
  const byPath = new Map(result.textures.map(texture => [texture.path, texture]));
  const file = name => path.join(mod, name);
  const flat = byPath.get(file('flat.dds')), huge = byPath.get(file('huge.dds'));
  assert.equal(Object.keys(flat.plans).length, 8);
  for (const texture of byPath.values()) assert.equal(texture.plans['000'].plan, null, 'all switches off leaves nothing to do');
  assert.equal(huge.plans['101'].plan, null, 'an 8K BC7 texture with mips needs only shrinking');
  assert.equal(huge.plans['101'].reason, 'nothingToDo');
  assert.deepEqual(flat.plans['100'].plan, { format: 'BC7_UNORM', width: 2048, height: 2048, mips: 1 });
  assert.ok(flat.plans['100'].saving > 0 && flat.plans['001'].saving < 0);
  flat.plan = { format: 'R32G32B32A32_FLOAT', width: 1, height: 1, mips: 1 };
  const paths = [file('flat.dds'), file('huge.dds'), file('data.dds'), file('missing.dds'), file('flat.dds')];
  const run = selectForRun(byPath, paths, { compress: true, downscale: false, mips: false });
  assert.deepEqual(run.map(item => [path.basename(item.path), item.plan]), [['flat.dds', { format: 'BC7_UNORM', width: 2048, height: 2048, mips: 1 }]]);
  assert.deepEqual(selectForRun(byPath, paths, { compress: false, downscale: false, mips: false }), []);
  assert.deepEqual(selectForRun(byPath, paths).map(item => path.basename(item.path)).sort(), ['flat.dds', 'huge.dds'], 'missing steps count as on');
});
