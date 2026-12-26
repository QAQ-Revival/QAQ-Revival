const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { createModPreview } = require('../app/src/main/games/arknights/preview.cjs');
const { previewKey } = require('../app/src/main/games/arknights/bundle-selection.cjs');

test('Liskarm battle skeletons use the original outfit key even with different internal spelling', () => {
  const bundle = 'chararts/char_107_liskam.ab';
  for (const role of ['front', 'back']) {
    assert.equal(previewKey({ kind: 'spine', name: 'char_107_liskarm', role }, bundle),
      bundle + '::battle::char_107_liskam');
  }
  assert.equal(previewKey({ kind: 'spine', name: 'build_char_107_liskam', role: 'build' }, bundle),
    bundle + '::base::char_107_liskam');
});

const spine = () => import('../app/src/renderer/features/arknights/preview/spine.js');
const near = (actual, expected, message) => assert.ok(Math.abs(actual - expected) < 1e-3, `${message}: ${actual} != ${expected}`);
const atlas = { pages: [{ name: 'page.png', width: 8, height: 8 }], regions: [{ name: 'a', page: 0, x: 0, y: 0, width: 2, height: 4, originalWidth: 2, originalHeight: 4, offsetX: 0, offsetY: 0, rotate: 90, index: -1 }] };
const skeletonJson = () => ({
  skeleton: { spine: '3.8.99' },
  bones: [{ name: 'root' }, { name: 'arm', parent: 'root', x: 10, rotation: 90, length: 10 }, { name: 'hand', parent: 'arm', x: 10, length: 10 }, { name: 'target', parent: 'root', x: 15, y: 5 }],
  slots: [{ name: 'back', bone: 'root', attachment: 'mesh' }, { name: 'front', bone: 'root' }],
  ik: [],
  skins: [{ name: 'default', attachments: { back: { mesh: { type: 'mesh', path: 'a', uvs: [0, 0, 1, 0, 0, 1], triangles: [0, 1, 2], vertices: [0, 0, 1, 0, 0, 1], hull: 3 } } } }],
  animations: {
    turn: { bones: { arm: { rotate: [{ time: 0, angle: 0 }, { time: 1, angle: 90 }] } } },
    bend: {
      deform: { default: { back: { mesh: [{ time: 0, offset: 2, vertices: [5, 5] }] } } },
      drawOrder: [{ time: 0, offsets: [{ slot: 'back', offset: 1 }] }]
    }
  }
});

test('bones follow their parents and rotate timelines turn them from the setup pose', async () => {
  const { SkeletonData, Skeleton, createAtlas } = await spine();
  const skeleton = new Skeleton(new SkeletonData(skeletonJson(), createAtlas(atlas)));
  const hand = () => skeleton.bones[2];
  skeleton.pose(null, 0);
  near(hand().worldX, 10, 'setup x');
  near(hand().worldY, 10, 'setup y');
  const turn = skeleton.data.animations.find(item => item.name === 'turn');
  assert.equal(turn.duration, 1);
  skeleton.pose(turn, 1);
  near(hand().worldX, 0, 'turned x');
  near(hand().worldY, 0, 'turned y');
  skeleton.pose(turn, 0.5);
  near(hand().worldX, 10 + 10 * Math.cos(135 * Math.PI / 180), 'halfway x');
});

// A pose like Default lasts no time: its keys all sit at 0, often one per timeline, and all apply at 0.
test('an animation of zero length applies its single keys at time 0', async () => {
  const { SkeletonData, Skeleton, createAtlas } = await spine();
  const json = skeletonJson();
  json.ik = [{ name: 'reach', bones: ['arm', 'hand'], target: 'target', mix: 0 }];
  json.animations.Default = { bones: { arm: { rotate: [{ angle: 90 }] }, target: { translate: [{ x: 1, y: 2 }] } }, ik: { reach: [{ mix: 1, bendPositive: false }] } };
  const skeleton = new Skeleton(new SkeletonData(json, createAtlas(atlas)));
  const pose = skeleton.data.animations.find(item => item.name === 'Default');
  assert.equal(pose.duration, 0);
  skeleton.pose(pose, 0);
  const hand = skeleton.bones[2];
  near(skeleton.bones[3].worldX, 16, 'target moved');
  near(hand.worldX + hand.a * 10, 16, 'chain reaches the moved target');
  near(hand.worldY + hand.c * 10, 7, 'chain reaches the moved target');
});

test('switching off two-bone IK keeps the forearm and hand moving with the animated upper arm', async () => {
  const { SkeletonData, Skeleton, createAtlas } = await spine();
  const json = skeletonJson();
  json.bones.push({ name: 'fingers', parent: 'hand', x: 5 });
  json.ik = [{ name: 'reach', bones: ['arm', 'hand'], target: 'target' }];
  json.animations.turn.ik = { reach: [{ time: 0, mix: 0 }] };
  const skeleton = new Skeleton(new SkeletonData(json, createAtlas(atlas)));
  const turn = skeleton.data.animations.find(item => item.name === 'turn');
  const hand = skeleton.bones[2], fingers = skeleton.bones[4];
  // The previous animation reached for a target. The next one supplies rotations directly.
  skeleton.pose(null, 0);
  for (const time of [0, 0.5, 1, 0.25]) {
    skeleton.pose(turn, time);
    const angle = (1 + time) * Math.PI / 2;
    near(hand.worldX, 10 + 10 * Math.cos(angle), 'elbow x');
    near(hand.worldY, 10 * Math.sin(angle), 'elbow y');
    near(fingers.worldX, 10 + 15 * Math.cos(angle), 'hand x');
    near(fingers.worldY, 15 * Math.sin(angle), 'hand y');
  }
  skeleton.pose(null, 0);
  near(hand.worldX + hand.a * 10, 15, 'IK enabled again');
});

test('a Spine 3.8 bezier timeline interpolates between the ten sampled segments', async () => {
  const { SkeletonData, Skeleton, createAtlas } = await spine();
  const json = skeletonJson();
  // x = t³, y = 1 - (1 - t)³. Halfway from sample 0.1 to 0.2 on the time axis.
  json.animations.ease = { bones: { arm: { translate: [
    { time: 0, curve: [0, 1, 0, 1] }, { time: 1, x: 10 }
  ] } } };
  const rig = new Skeleton(new SkeletonData(json, createAtlas(atlas)));
  rig.pose(rig.data.animations.find(item => item.name === 'ease'), 0.0045);
  near(rig.bones[1].worldX, 10 + 10 * (0.271 + 0.488) / 2, 'eased x');
});

test('two-bone IK brings the chain end to a target within reach', async () => {
  const { SkeletonData, Skeleton, createAtlas } = await spine();
  const json = skeletonJson();
  json.ik = [{ name: 'reach', bones: ['arm', 'hand'], target: 'target' }];
  const skeleton = new Skeleton(new SkeletonData(json, createAtlas(atlas)));
  skeleton.pose(null, 0);
  const hand = skeleton.bones[2];
  near(hand.worldX + hand.a * 10, 15, 'end x');
  near(hand.worldY + hand.c * 10, 5, 'end y');
});

test('a chainScale arm at 100% path spacing reaches the end even when its length rounds down', async () => {
  const { SkeletonData, Skeleton, createAtlas } = await spine();
  const json = skeletonJson();
  json.path = [{ name: 'sleeve', bones: ['arm'], target: 'front', spacingMode: 'percent', spacing: 1, rotateMode: 'chainScale' }];
  json.slots[1].attachment = 'line';
  // The first and last points are unused on an open path. For this line
  // the cumulative length sqrt(18) rounds down in a Float32Array.
  json.skins[0].attachments.front = { line: { type: 'path', vertexCount: 6, constantSpeed: true,
    vertices: [-1, -1, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4] } };
  const skeleton = new Skeleton(new SkeletonData(json, createAtlas(atlas)));
  skeleton.pose(null, 0);
  near(skeleton.bones[2].worldX, 3, 'hand x');
  near(skeleton.bones[2].worldY, 3, 'hand y');
});

test('negative chain spacing follows the tangent instead of reversing a limb', async () => {
  const { SkeletonData, Skeleton, createAtlas } = await spine();
  const json = skeletonJson();
  json.path = [{ name: 'fold', bones: ['arm'], target: 'front', positionMode: 'percent', position: 0.5,
    spacingMode: 'length', spacing: -12, rotateMode: 'chainScale' }];
  json.slots[1].attachment = 'line';
  json.skins[0].attachments.front = { line: { type: 'path', vertexCount: 6, constantSpeed: true,
    vertices: [-4, 0, 0, 0, 4, 0, 8, 0, 12, 0, 16, 0] } };
  const rig = new Skeleton(new SkeletonData(json, createAtlas(atlas)));
  rig.pose(null, 0);
  near(rig.bones[1].worldX, 6, 'path midpoint');
  near(rig.bones[2].worldX, 8, 'forward tangent at the folded segment');
});

test('Spine rescales tiny axes and keeps collapsed IK poses finite', async () => {
  const { SkeletonData, Skeleton, createAtlas } = await spine();
  const json = skeletonJson();
  json.bones[1].scaleX = 1e-7;
  json.transform = [{ name: 'follow', bones: ['arm'], target: 'target', rotateMix: 0, translateMix: 0, scaleMix: 1, shearMix: 0 }];
  const skeleton = new Skeleton(new SkeletonData(json, createAtlas(atlas)));
  skeleton.pose(null, 0);
  near(skeleton.bones[2].worldY, 10, 'tiny arm expands with target');

  json.bones[0].scaleX = 0;
  json.bones[1].scaleX = 1;
  json.transform = [];
  json.ik = [{ name: 'reach', bones: ['arm', 'hand'], target: 'target' }];
  const collapsed = new Skeleton(new SkeletonData(json, createAtlas(atlas)));
  collapsed.pose(null, 0);
  for (const b of collapsed.bones) assert.ok([b.a, b.b, b.c, b.d, b.worldX, b.worldY].every(Number.isFinite));
});

test('meshes take their deform keys and rotated atlas regions, and draw order keys move slots', async () => {
  const { SkeletonData, Skeleton, createAtlas } = await spine();
  const skeleton = new Skeleton(new SkeletonData(skeletonJson(), createAtlas(atlas)));
  const mesh = skeleton.slots[0].attachment;
  // A region packed rotated: its left edge runs along the page's top, its top along the page's left.
  assert.deepEqual([...mesh.uvs].map(value => Math.round(value * 1000) / 1000), [0, 0.25, 0, 0, 0.5, 0.25]);
  skeleton.pose(skeleton.data.animations.find(item => item.name === 'bend'), 0);
  const vertices = skeleton.attachmentVertices(skeleton.slots[0]);
  assert.equal(vertices.length, 6);
  [0, 0, 6, 5, 0, 1].forEach((value, i) => near(vertices[i], value, 'deformed vertex ' + i));
  assert.deepEqual(skeleton.drawOrder.map(slot => slot.data.name), ['front', 'back']);
  skeleton.pose(null, 0);
  assert.deepEqual(skeleton.drawOrder.map(slot => slot.data.name), ['back', 'front']);
});

// A packer stores a region turned counter-clockwise by 0, 90, 180 or 270 degrees. Without any other
// runtime to compare with: pack a picture of distinct texels turned each way, draw the region (as a region
// attachment and as a unit mesh), and every texel of the picture must come back where it was.
test('regions turned by any quarter are drawn the way they were before packing', async () => {
  const { SkeletonData, Skeleton, createAtlas } = await spine();
  const w = 3, h = 2, pageSize = 8, at = 1;
  const original = (i, j) => j * w + i + 1;
  const packed = { 0: (i, j) => [i, j], 90: (i, j) => [j, w - 1 - i], 180: (i, j) => [w - 1 - i, h - 1 - j], 270: (i, j) => [h - 1 - j, i] };
  for (const rotate of [0, 90, 180, 270]) {
    const page = new Map();
    for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) { const [x, y] = packed[rotate](i, j); page.set(`${at + x},${at + y}`, original(i, j)); }
    const description = { pages: [{ name: 'page.png', width: pageSize, height: pageSize }], regions: [{ name: 'r', page: 0, x: at, y: at, width: w, height: h, originalWidth: w, originalHeight: h, offsetX: 0, offsetY: 0, rotate, index: -1 }] };
    const json = { skeleton: { spine: '3.8.99' }, bones: [{ name: 'root' }], slots: [{ name: 'region', bone: 'root', attachment: 'r' }, { name: 'mesh', bone: 'root', attachment: 'm' }], skins: [{ name: 'default', attachments: {
      region: { r: { width: w, height: h } },
      mesh: { m: { type: 'mesh', path: 'r', uvs: [0, 1, 0, 0, 1, 0, 1, 1], triangles: [0, 1, 2, 0, 2, 3], vertices: [-w / 2, -h / 2, -w / 2, h / 2, w / 2, h / 2, w / 2, -h / 2], hull: 4 } }
    } }], animations: {} };
    const skeleton = new Skeleton(new SkeletonData(json, createAtlas(description)));
    for (const slot of skeleton.slots) {
      // Corners in the order bottom left, upper left, upper right, bottom right.
      const uvs = slot.attachment.uvs;
      const corner = index => [uvs[index * 2], uvs[index * 2 + 1]];
      const [bl, ul, , br] = [0, 1, 2, 3].map(corner);
      for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) {
        const s = (i + 0.5) / w, t = 1 - (j + 0.5) / h;
        const u = bl[0] + s * (br[0] - bl[0]) + t * (ul[0] - bl[0]), v = bl[1] + s * (br[1] - bl[1]) + t * (ul[1] - bl[1]);
        assert.equal(page.get(`${Math.floor(u * pageSize)},${Math.floor(v * pageSize)}`), original(i, j), `${slot.data.name} turned ${rotate}: texel ${i},${j}`);
      }
    }
  }
});

test('contents are listed by kind with the pictures that identify a Mod first', async () => {
  const { sections } = await import('../app/src/renderer/features/arknights/preview/sections.js');
  const groups = sections([
    { id: '1', kind: 'image', name: 'effect', category: 'effect' },
    { id: '2', kind: 'spine', name: 'front', category: 'chibi' },
    { id: '3', kind: 'spine', name: 'dyn', category: 'dynamic' },
    { id: '4', kind: 'image', name: 'illust', category: 'illustration' },
    { id: '5', kind: 'image', name: 'sprite', type: 'Sprite', bundleObject: true, source: 'a/b.ab' },
    { id: '6', kind: 'image', name: 'texture', type: 'Texture2D', bundleObject: true, source: 'a/b.ab' },
    { id: '7', kind: 'audio', name: 'clip', type: 'AudioClip', bundleObject: true, source: 'a/b.ab' }
  ]);
  assert.deepEqual(groups.map(group => [group.id, group.items.map(item => item.id)]), [['models', ['3', '2']], ['images', ['4', '5', '1']], ['audio', ['7']], ['bundle:a/b.ab', ['6']]]);
  assert.match(groups.at(-1).label, /b\.ab/);
});

test('the game browser extracts merged data and a subsequent switch restores the original', async t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'qaqr-effective-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const library = path.join(root, 'Mods'), mod = path.join(library, 'Demo', 'Art');
  const gamePath = path.join(root, 'game', 'Arknights.exe');
  fs.mkdirSync(path.dirname(gamePath), { recursive: true });
  fs.writeFileSync(gamePath, '');
  fs.mkdirSync(mod, { recursive: true });
  fs.writeFileSync(path.join(mod, 'illust_char_001_demo_1.png'), 'override');
  const bundle = 'chararts/char_001_demo.ab', id = 'a'.repeat(16), mergedId = 'b'.repeat(16);
  const item = { id, source: bundle, name: 'char_001_demo_1', kind: 'image', type: 'Sprite' };
  const active = { entry: { path: mod, name: 'Demo/Art' }, characterName: 'Demo', modName: 'Art',
    bundles: [bundle], groups: [{ bundle, key: bundle + '::illustration::char_001_demo_1' }] };
  let enabled = true, builds = 0;
  const preview = createModPreview({
    paths: () => ({ root, library, gamePath }), supported: () => true, gameVersion: () => '1',
    characterIds: () => ['char_001_demo'], sections: () => [], enabledBundles: () => enabled ? [active] : [],
    ask: async request => {
      const merged = request.source != null;
      if (request.action === 'preview-index') return { items: [{ ...item, id: merged ? mergedId : id }], bundles: [bundle] };
      assert.deepEqual(request.items, [merged ? mergedId : id]);
      return { results: { [request.items[0]]: { image: merged ? 'merged.png' : 'original.png' } } };
    },
    runWorker: async payload => {
      builds++;
      assert.deepEqual(payload.affectedBundles, [bundle]);
      const replacement = 'bundles/' + bundle;
      const file = path.join(payload.output, replacement);
      fs.mkdirSync(path.dirname(file), { recursive: true });
      fs.writeFileSync(file, 'merged');
      return { bundles: [{ logical: bundle, replacement }] };
    }
  });
  const source = { kind: 'game', characterName: 'Demo', effective: true };
  const show = async src => {
    const { key } = await preview.open(src);
    return (await preview.extract({ source: src, key, ids: [id] })).results[id].image;
  };
  assert.equal(await show({ ...source, effective: false, partsOnly: true }), 'original.png');
  assert.equal(await show(source), 'merged.png');
  assert.equal(await show(source), 'merged.png');
  enabled = false;
  assert.equal(await show(source), 'original.png');
  assert.equal(builds, 1);
});

test('a preview is read once per state of the Mod and its items are written once', async t => {
  const fixture = fs.mkdtempSync(path.join(os.tmpdir(), 'qaqr-arknights-preview-'));
  t.after(() => {
    assert.equal(path.dirname(path.resolve(fixture)), path.resolve(os.tmpdir()));
    fs.rmSync(fixture, { recursive: true });
  });
  const library = path.join(fixture, 'Mods'), mod = path.join(library, 'Demo', 'DISABLED_Mod');
  fs.mkdirSync(mod, { recursive: true });
  fs.writeFileSync(path.join(mod, 'illust_char_001_demo.png'), 'picture');
  const calls = [];
  const ask = async (payload, priority) => {
    calls.push(payload);
    assert.equal(priority, 'user');
    if (payload.action === 'preview-index') return { success: true, items: [{ id: 'a'.repeat(16), kind: 'image' }, { id: 'b'.repeat(16), kind: 'spine', role: 'front', subject: 'char_001_demo_summer#1' }, { id: 'c'.repeat(16), kind: 'image', subject: 'char_001_demo_2' }], bundles: [], warnings: [] };
    for (const id of payload.items) {
      fs.mkdirSync(path.join(payload.output, id), { recursive: true });
      fs.writeFileSync(path.join(payload.output, id, 'result.json'), JSON.stringify({ image: 'image.png' }));
    }
    return { success: true };
  };
  let supported = false;
  const preview = createModPreview({ paths: () => ({ root: path.join(fixture, 'data'), library, gamePath: '' }), resolveMod: () => mod, ask, gameVersion: () => '', characterIds: () => ['char_001_demo'], sections: () => [{ nameZh: 'Summer', aliases: ['char_001_demo@summer#1'] }], supported: () => supported });
  // Earlier tools would take the request for a conversion analysis.
  await assert.rejects(preview.open({ kind: 'mod', characterName: 'Demo', modName: 'Mod' }));
  assert.equal(calls.length, 0);
  supported = true;
  const opened = await preview.open({ kind: 'mod', characterName: 'Demo', modName: 'Mod' });
  assert.deepEqual(opened.items.map(item => item.id), ['a', 'b', 'c'].map(value => value.repeat(16)));
  // Models and pictures carry the outfit they belong to.
  assert.deepEqual(opened.items.slice(1).map(item => [item.skin, item.base]), [['Summer', undefined], ['', true]]);
  assert.equal((await preview.open({ kind: 'mod', characterName: 'Demo', modName: 'Mod' })).key, opened.key);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].source, mod);
  await assert.rejects(preview.extract({ source: { kind: 'mod', characterName: 'Demo', modName: 'Mod' }, key: opened.key, ids: ['../outside'] }));
  const request = { source: { kind: 'mod', characterName: 'Demo', modName: 'Mod' }, key: opened.key, ids: ['a'.repeat(16)] };
  const extracted = await preview.extract(request);
  assert.equal(extracted.results['a'.repeat(16)].image, 'image.png');
  assert.ok(extracted.results['a'.repeat(16)].base.startsWith('file:///'));
  await preview.extract(request);
  assert.deepEqual(calls.map(call => call.action), ['preview-index', 'preview-extract']);
  // Turning the Mod on renames its folder only; editing a file is another state of the Mod.
  const enabled = path.join(library, 'Demo', 'Mod');
  fs.renameSync(mod, enabled);
  const renamed = createModPreview({ paths: () => ({ root: path.join(fixture, 'data'), library, gamePath: '' }), resolveMod: () => enabled, ask, gameVersion: () => '', characterIds: () => ['char_001_demo'], sections: () => [{ nameZh: 'Summer', aliases: ['char_001_demo@summer#1'] }], supported: () => true });
  assert.equal((await renamed.open({ kind: 'mod', characterName: 'Demo', modName: 'Mod' })).key, opened.key);
  fs.writeFileSync(path.join(enabled, 'illust_char_001_demo.png'), 'another picture');
  await assert.rejects(renamed.extract(request), /changed|更改|变化/);
  assert.notEqual((await renamed.open({ kind: 'mod', characterName: 'Demo', modName: 'Mod' })).key, opened.key);
});

test('the same requested pages share an extraction regardless of order or repeated ids', async t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'qaqr-preview-pages-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const library = path.join(root, 'Mods'), mod = path.join(library, 'Demo', 'Art');
  fs.mkdirSync(mod, { recursive: true });
  fs.writeFileSync(path.join(mod, 'art.png'), 'unchanged');
  const source = { kind: 'mod', characterName: 'Demo', modName: 'Art' };
  const first = 'a'.repeat(16), second = 'b'.repeat(16);
  let release, calls = 0;
  const wait = new Promise(resolve => { release = resolve; });
  const preview = createModPreview({
    paths: () => ({ root, library, gamePath: '' }), resolveMod: () => mod,
    supported: () => true, characterIds: () => [], sections: () => [],
    ask: async request => {
      if (request.action === 'preview-index') return { items: [] };
      calls++;
      assert.deepEqual(request.items, [first, second]);
      await wait;
      return { results: { [first]: { model: 'a.json' }, [second]: { image: 'b.png' } } };
    }
  });
  const { key } = await preview.open(source);
  const extract = ids => preview.extract({ source, key, ids, repair: true, enhance: true });
  const results = Promise.all([extract([second, first, second]), extract([first, second])]);
  await new Promise(resolve => setImmediate(resolve));
  release();
  const [a, b] = await results;
  assert.equal(calls, 1);
  assert.deepEqual(a.results, b.results);
  assert.deepEqual(Object.keys(a.results), [second, first]);
});

test('a stopped preview worker cannot start queued work or corrupt a new answer', async () => {
  const { EventEmitter } = require('node:events');
  const { createPreviewWorker } = require('../app/src/main/games/arknights/preview-worker.cjs');
  const children = [];
  const worker = createPreviewWorker({
    executable: () => 'ArknightsTools.exe',
    spawnProcess: () => {
      const child = Object.assign(new EventEmitter(), {
        stdout: new EventEmitter(), stderr: new EventEmitter(), stdin: new EventEmitter(), kill() {}
      });
      child.stdin.write = line => { child.id = JSON.parse(line).id; };
      children.push(child);
      return child;
    }
  });
  const pending = Promise.allSettled([worker.request({}), worker.request({}, 'background')]);
  worker.stop();
  children[0].emit('exit', 1);
  assert.equal(children.length, 1);
  assert.deepEqual((await pending).map(p => p.status), ['rejected', 'rejected']);
  const next = worker.request({});
  children[0].stdout.emit('data', Buffer.from('partial'));
  children[1].stdout.emit('data', Buffer.from(JSON.stringify({ id: children[1].id, result: { success: true } }) + '\n'));
  assert.deepEqual(await next, { success: true });
  worker.stop();
});

test('a preview recovers an old missing-file marker and a rename while extraction is queued', async t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'qaqr-preview-toggle-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const library = path.join(root, 'Mods');
  const off = path.join(library, 'Demo', 'DISABLED_Art'), on = path.join(library, 'Demo', 'Art');
  fs.mkdirSync(off, { recursive: true });
  fs.writeFileSync(path.join(off, 'art.png'), 'unchanged');
  const source = { kind: 'mod', characterName: 'Demo', modName: 'Art' };
  const first = 'a'.repeat(16), second = 'b'.repeat(16);
  const calls = [];
  const preview = createModPreview({
    paths: () => ({ root, library, gamePath: '' }), resolveMod: () => fs.existsSync(on) ? on : off,
    supported: () => true, characterIds: () => [], sections: () => [],
    ask: async payload => {
      if (payload.action === 'preview-index') return { items: [first, second].map(id => ({ id, kind: 'image' })) };
      calls.push(payload.source);
      assert.deepEqual(payload.items, [second]);
      assert.equal(fs.existsSync(path.join(payload.output, second, 'result.json')), false);
      if (payload.source === off) { fs.renameSync(off, on); throw Error('Source moved'); }
      return { results: { [second]: { image: 'image.png' } } };
    }
  });
  const { key } = await preview.open(source);
  for (const id of [first, second]) {
    const dir = path.join(root, 'Preview', key, id);
    fs.mkdirSync(dir);
    fs.writeFileSync(path.join(dir, 'result.json'), JSON.stringify(id === first ?
      { image: 'kept.png' } : { error: '[Errno 2] No such file or directory' }));
  }
  const { results } = await preview.extract({ source, key, ids: [first, second] });
  assert.deepEqual(calls, [off, on]);
  assert.equal(results[first].image, 'kept.png');
  assert.equal(results[second].image, 'image.png');
});

test('card sweeps and hover prefetch cannot evict open previews or an extraction in progress', async t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'qaqr-preview-readers-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const library = path.join(root, 'Mods');
  const cache = path.join(root, 'Preview');
  const id = 'a'.repeat(16);
  const waiting = Promise.withResolvers();
  const source = name => {
    fs.mkdirSync(path.join(library, name), { recursive: true });
    return { kind: 'mod', characterName: 'Demo', modName: name };
  };
  const preview = createModPreview({
    paths: () => ({ root, library, gamePath: __filename }), supported: () => true,
    gameVersion: () => '', characterIds: () => ['char_001_demo'], sections: () => [],
    resolveMod: (_, name) => path.join(library, name),
    ask: async payload => {
      if (payload.action === 'preview-index') return { items: [{ id, kind: 'image' }], bundles: [] };
      const directory = path.join(payload.output, id);
      fs.mkdirSync(directory, { recursive: true });
      if (payload.source === path.join(library, 'pending')) await waiting.promise;
      fs.writeFileSync(path.join(directory, 'image.png'), 'picture');
      fs.writeFileSync(path.join(directory, 'result.json'), JSON.stringify({ image: 'image.png' }));
    }
  });
  const pending = source('pending');
  const inFlight = await preview.open(pending);
  const writing = preview.extract({ source: pending, key: inFlight.key, ids: [id] });
  const shown = source('shown');
  const visible = [shown, { kind: 'game', characterName: 'Demo' }, { kind: 'file', token: preview.remember(__filename) }];
  const files = [];
  for (const input of visible) {
    const { key } = await preview.open(input);
    const { results } = await preview.extract({ source: input, key, ids: [id] });
    files.push(path.join(results[id].directory, results[id].image));
    fs.utimesSync(path.join(cache, key, 'index.json'), 1, 1);
  }
  for (let i = 0; i < 80; i++) await preview.open(source('other-' + i), { priority: i % 2 ? 'background' : 'prefetch' });
  waiting.resolve();
  await writing;
  assert.equal(fs.readdirSync(cache).length, 64);
  for (const file of files) assert.equal(fs.readFileSync(file, 'utf8'), 'picture');
  // The versions of one part are on screen together: the Mods opened last stay too.
  for (let i = 0; i < 8; i++) await preview.open(source('version-' + i));
  await preview.open(source('card'), { priority: 'background' });
  assert.equal(fs.readFileSync(files[0], 'utf8'), 'picture');
  for (let i = 8; i < 16; i++) await preview.open(source('version-' + i));
  await preview.open(source('next-card'), { priority: 'background' });
  assert.equal(fs.existsSync(files[0]), false, 'a Mod opened long ago can be evicted again');
  assert.ok(files.slice(1).every(file => fs.existsSync(file)), 'the game and file views are independent');
});

test("a part's small picture outlives the files it was drawn from and is drawn anew for a changed Mod", async t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'qaqr-preview-stills-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const library = path.join(root, 'Mods');
  const mod = path.join(library, 'art');
  fs.mkdirSync(mod, { recursive: true });
  fs.writeFileSync(path.join(mod, 'illust_char_001_demo_1.png'), 'one');
  const asked = [];
  const preview = createModPreview({
    paths: () => ({ root, library, gamePath: __filename }), supported: () => true,
    gameVersion: () => '', characterIds: () => ['char_001_demo'], sections: () => [],
    resolveMod: (_, name) => path.join(library, name),
    ask: async (payload, priority) => { asked.push(priority); return { items: [{ id: 'a'.repeat(16), kind: 'image' }], bundles: [] }; }
  });
  const source = { kind: 'mod', characterName: 'Demo', modName: 'art' };
  const part = 'chararts/char_001_demo.ab::illustration::char_001_demo_1';
  const frame = 'data:image/webp;base64,' + Buffer.from('small').toString('base64');
  const first = await preview.still({ source, part });
  assert.equal(first.url, undefined);
  assert.equal(first.index.items.length, 1, 'not drawn yet: the window gets the listing to draw it from');
  assert.deepEqual(asked, ['prefetch'], 'behind what the user is looking at');
  const kept = await preview.still({ source, part, frame });
  assert.match(kept.url, /\/Preview\/stills\/[0-9a-f]{24}\/[0-9a-f]{24}\.webp\?v=\d+$/);
  fs.rmSync(path.join(root, 'Preview', first.index.key), { recursive: true, force: true });
  assert.equal((await preview.still({ source, part })).url, kept.url, 'kept apart from the listing and its files');
  assert.deepEqual(asked, ['prefetch'], 'and read without the tools');
  assert.equal((await preview.still({ source, part: part.replace(/1$/, '2') })).url, undefined, 'each part has its own');
  assert.equal((await preview.still({ source, part, prefer: 'main_1' })).url, undefined, 'and each story its own of an album');
  await assert.rejects(preview.still({ source, part, frame: 'data:text/html;base64,AAAA' }));
  await assert.rejects(preview.still({ source, part: '' }));
  fs.writeFileSync(path.join(mod, 'illust_char_001_demo_1.png'), 'another');
  await assert.rejects(preview.still({ source, part, frame, key: first.index.key }), 'a late frame cannot replace a changed Mod');
  assert.equal((await preview.still({ source, part })).url, undefined, 'a changed Mod is drawn anew');
});

test('a home theme opens on the game banner with the numbers and shadows behind one pager', async () => {
  const { buildTree, resolvePath } = await import('../app/src/renderer/features/arknights/preview/sections.js');
  const bundle = 'arts/ui/hometheme/[uc]tm_hunter_1.ab';
  const image = (name, category = 'other') => ({ id: name + category, kind: 'image', name, category, bundle });
  const assets = Array.from({ length: 30 }, (_, i) => image(String(i))).concat(image('shadow'), image('btn_battle'));
  const banner = image('tm_hunter_1', 'themePreview');
  const tree = buildTree([...assets, image('tm_hunter_1', 'themeIcon'), banner]);
  assert.equal(resolvePath(tree, []).item, banner);
  assert.deepEqual(tree.children.map(node => node.id), ['themePreview', 'themeIcon', 'themeAssets']);
  assert.equal(tree.children.at(-1).children.length, assets.length);
  assert.ok(tree.children.at(-1).children.every(node => node.picture));
  assert.equal(resolvePath(buildTree(assets), []).item.name, 'btn_battle');
});

test('chibis list Default first but open on their battle or base animation', async () => {
  const { animationChoices } = await import('../app/src/renderer/features/arknights/preview/spineView.js');
  const animations = ['Attack', 'Default', 'Idle', 'Relax'].map(name => ({ name, duration: name === 'Default' ? 0 : 3 }));
  for (const role of ['battle', 'front', 'back', 'build']) {
    const { ordered, initial } = animationChoices(animations, role);
    assert.deepEqual(ordered.map(item => item.name), ['Default', 'Attack', 'Idle', 'Relax']);
    assert.equal(initial.name, role === 'build' ? 'Relax' : 'Idle');
    assert.equal(animationChoices(animations.filter(item => item !== initial), role).initial.name, 'Default');
  }
  assert.equal(animationChoices(animations, 'dynamic').initial.name, 'Idle');
  assert.equal(animationChoices([{ name: 'default' }, { name: 'RELAX' }], 'build').initial.name, 'RELAX');
  assert.equal(animationChoices([{ name: 'Idle', duration: 0 }, { name: 'Default', duration: 1 }], 'front').initial.name, 'Default');
  assert.equal(animationChoices([{ name: 'Default', duration: 0 }, { name: 'Loop', duration: 2 }], 'dynamic').initial.name, 'Loop');
  assert.deepEqual(animations.map(item => item.name), ['Attack', 'Default', 'Idle', 'Relax']);
});

test('a battle model without a front or back stays with the illustration of its outfit', async () => {
  const { buildTree } = await import('../app/src/renderer/features/arknights/preview/sections.js');
  const art = { id: 'art', kind: 'image', name: 'char_1012_skadi2_boc#4', category: 'illustration', skin: '升华' };
  const battle = { ...art, id: 'battle', kind: 'spine', role: 'battle', category: 'chibi' };
  const tree = buildTree([battle, art, { ...battle, id: 'base', role: 'build' }]);
  assert.deepEqual(tree.children.map(node => node.label), ['升华']);
  assert.deepEqual(tree.children[0].children.map(node => node.label), ['立绘', '战斗小人', '基建']);
});

test('a music intro and loop of the same name are paired, from either clip', async () => {
  const { musicPair } = await import('../app/src/renderer/features/arknights/preview/sections.js');
  const items = [{ id: 'i', kind: 'audio', name: 'm_bat_demo_intro' }, { id: 'l', kind: 'audio', name: 'm_bat_demo_loop' }, { id: 'v', kind: 'audio', name: 'CN_001' }, { id: 'x', kind: 'audio', name: 'm_bat_other_loop.ogg' }];
  assert.deepEqual(Object.values(musicPair(items[1], items)).map(item => item.id), ['i', 'l']);
  assert.deepEqual(Object.values(musicPair(items[0], items)).map(item => item.id), ['i', 'l']);
  assert.equal(musicPair(items[2], items), null);
  assert.equal(musicPair(items[3], items), null);
});

test('rows of tabs: outfits first, elite stages, the forms of Amiya, voices by language, distinct labels', async () => {
  const { buildTree, resolvePath, voiceNumber } = await import('../app/src/renderer/features/arknights/preview/sections.js');
  const labels = node => node.children.map(child => child.label);
  const items = [
    { id: '1', kind: 'audio', name: 'CN_001', title: '任命助理', source: 'audio/sound_beta_2/voice/char_001_demo.ab' },
    { id: '1c', kind: 'audio', name: 'CN_001', source: 'audio/sound_beta_2/voice_cn/char_001_demo.ab' },
    { id: '2', kind: 'spine', name: 'front_char_001_demo', role: 'front', base: true, skin: '' },
    { id: '3', kind: 'spine', name: 'dyn_illust_char_001_demo_summer#1', role: 'dynamic', skin: 'Summer' },
    { id: '4', kind: 'image', name: 'char_001_demo_2', category: 'illustration', stage: '2', base: true, skin: '' },
    { id: '6', kind: 'image', name: 'char_001_demo_1', category: 'illustration', stage: '1', base: true, skin: '' },
    { id: '7', kind: 'image', name: 'illust_char_001_demo_summer#1.png', category: 'illustration', skin: 'Summer' },
    { id: '8', kind: 'image', name: 'illust_char_001_demo_summer#1b.png', category: 'illustration', skin: 'Summer' },
    { id: '5', kind: 'audio', name: 'm_bat_demo_loop', source: 'music/m_bat_demo.ab' }
  ];
  const tree = buildTree(items);
  assert.deepEqual(labels(tree), ['原皮', 'Summer', '日语', '中文', '音乐']);
  // The original outfit in one row: art by elite stage, in stage order, then chibis.
  assert.deepEqual(labels(tree.children[0]), ['立绘 · 默认', '立绘 · 精二', '战斗·正面']);
  // Two pictures of one kind are told apart by how their names end.
  assert.deepEqual(labels(tree.children[1]), ['立绘 · #1', '立绘 · #1b', '动态立绘']);
  assert.deepEqual(resolvePath(tree, ['outfit:Summer', 'stale']).item.id, '7');
  assert.equal(voiceNumber('CN_001'), '#001');
  // An operator with forms gets one more row outside the outfits.
  const amiya = buildTree([{ ...items[2], form: 'caster' }, { ...items[4], id: 'g', form: 'warrior' }]);
  assert.deepEqual(labels(amiya), ['术士', '近卫']);
});

test('same-language recordings stay with their own outfit, form and replacement status', async t => {
  const { buildTree, replacementStatus, treeItems } = await import('../app/src/renderer/features/arknights/preview/sections.js');
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'qaqr-voice-tabs-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const clip = (id, stem, folder = 'voice') => ({ id, kind: 'audio', name: 'CN_001', source: `audio/sound_beta_2/${folder}/${stem}.ab` });
  const clips = [
    clip('c', 'char_002_amiya'), clip('g', 'char_1001_amiya2'),
    clip('s', 'char_1001_amiya2_sale#16'), clip('m', 'char_1037_amiya3')
  ];
  let scans = 0;
  const preview = createModPreview({
    paths: () => ({ root, gamePath: __filename }), gameVersion: () => '', supported: () => true,
    characterIds: () => ['char_002_amiya'], sections: () => [{ nameZh: '于万千宇宙之中', aliases: ['char_1001_amiya2@sale#16'] }],
    ask: async () => ({ items: clips, bundles: clips.map(item => item.source) }),
    enabledBundles: () => { scans++; return [{ characterName: '阿米娅', modName: 'Skin voice', bundles: [clips[2].source] }]; }
  });
  const source = { kind: 'game', characterName: '阿米娅' };
  await preview.open({ ...source, partsOnly: true });
  await preview.still({ source, part: clips[0].source });
  assert.equal(scans, 0, 'parts and thumbnail reads never enumerate the library for replacement badges');
  const { items, replacements } = await preview.open({ kind: 'game', characterName: '阿米娅' });
  assert.equal(scans, 1);
  const tree = buildTree(items);
  const names = children => children.map(node => node.label);
  assert.deepEqual(names(tree.children), ['术士', '近卫', '医疗']);
  assert.deepEqual(names(tree.children.flatMap(form => form.children)), ['术士 日语', '近卫 日语', '近卫 日语 · 于万千宇宙之中', '医疗 日语']);
  const guard = tree.children[1];
  assert.deepEqual(guard.children.map(node => treeItems(node).map(item => item.id)), [['g'], ['s']]);
  assert.equal(replacementStatus(guard, replacements), 'modded');
  assert.equal(replacementStatus(guard.children[0], replacements), null);
  assert.equal(replacementStatus(guard.children[1], replacements), 'modded');
  replacements[clips[1].source] = [{ modName: 'Guard voice' }];
  assert.equal(replacementStatus(guard, replacements), 'modded');
  replacements.s = [];
  assert.equal(replacementStatus(guard.children[1], replacements), null, 'an explicitly untouched group takes precedence over its bundle');
  replacements.s = [{ modName: 'Only this skin' }];
  assert.equal(replacementStatus(guard.children[1], replacements), 'modded');
  const normal = buildTree([clip('a', 'char_1041_angel2'), { ...clip('b', 'char_1041_angel2_iteration#6'), skin: '寻翼之歌' },
    clip('d', 'char_1041_angel2_topolect', 'voice_cn'), clip('e', 'char_1041_angel2', 'voice_en')]);
  assert.deepEqual(names(normal.children), ['日语', '日语 · 寻翼之歌', '方言', '英语']);
});

test('the preferred item opens directly and story portraits, CGs and backgrounds have their own tabs', async () => {
  const { buildTree, initialPath, resolvePath } = await import('../app/src/renderer/features/arknights/preview/sections.js');
  const tree = buildTree([
    { id: 'p', kind: 'portrait', name: 'avg_npc_083_2' },
    { id: 'q', kind: 'image', name: 'avg_npc_085.png', category: 'storyPortrait' },
    { id: 'a', kind: 'image', name: 'avg_0_1.png', category: 'cg' },
    { id: 'b', kind: 'image', name: 'bg_0_am.png', category: 'background' },
    { id: 'v', kind: 'audio', name: 'CN_001.wav', bundle: 'audio/sound_beta_2/voice_cn/char_001_demo.ab', source: 'resources/abc/a.wav' },
    { id: 'f', kind: 'image', name: 'illust_char_001_demo.png', category: 'illustration', base: true },
    { id: 'd', kind: 'spine', name: 'dyn_illust_char_001_demo', role: 'dynamic', base: true }
  ]);
  assert.deepEqual(tree.children.map(n => n.label), ['原皮', '剧情立绘', '剧情 CG', '背景', '中文']);
  assert.deepEqual(tree.children[1].children.map(n => n.label), ['NPC 083 · 2', 'NPC 085']);
  assert.equal(resolvePath(tree, initialPath(tree, 'd')).item.id, 'd');
  assert.equal(resolvePath(tree, initialPath(tree, 'v')).item.id, 'v');
  assert.equal(resolvePath(tree, initialPath(tree, 'missing')).item.id, 'f');
});

test('a card frame replaces only a missing picture, an atlas page or an earlier frame of its own', () => {
  const { createThumbnails, VERSION, MARK, pickModel } = require('../app/src/main/games/arknights/thumbnails.cjs');
  const fixture = fs.mkdtempSync(path.join(os.tmpdir(), 'qaqr-arknights-card-'));
  try {
    const values = new Map();
    const store = { owner: dir => dir, get: (owner, field) => values.get(owner + '|' + field), set: (owner, field, value) => values.set(owner + '|' + field, value) };
    const gallery = { CUSTOM: ':custom', findPreviewImageFile: dir => fs.existsSync(path.join(dir, 'preview.png')) ? path.join(dir, 'preview.png') : null };
    const { replaceable } = createThumbnails({ store, gallery });
    const mod = path.join(fixture, 'mod');
    fs.mkdirSync(path.join(mod, 'resources'), { recursive: true });
    fs.writeFileSync(path.join(mod, 'resources', 'page.png'), 'atlas page');
    assert.equal(replaceable(mod, { atlasFiles: ['resources/page.png'] }), true, 'no picture yet');
    fs.writeFileSync(path.join(mod, 'preview.png'), 'atlas page');
    assert.equal(replaceable(mod, { atlasFiles: ['resources/page.png'] }), true, 'a copy of an atlas page');
    fs.writeFileSync(path.join(mod, 'preview.png'), 'the author\'s picture');
    assert.equal(replaceable(mod, { atlasFiles: ['resources/page.png'] }), false, 'the Mod brings its own');
    assert.equal(replaceable(mod, { atlasFiles: ['resources/page.png'], previewIsAtlas: true }), true, 'a resized atlas page');
    store.set(mod, 'selection', 'resources/page.png');
    assert.equal(replaceable(mod, { atlasFiles: ['resources/page.png'] }), true, 'an import picked the atlas page');
    store.set(mod, 'selection', 'resources/other.png');
    assert.equal(replaceable(mod, { atlasFiles: ['resources/page.png'] }), false, 'the user picked a picture');
    store.set(mod, 'selection', ':custom');
    assert.equal(replaceable(mod, {}), false, 'the user set a custom picture');
    store.set(mod, MARK, VERSION - 1);
    assert.equal(replaceable(mod, {}), true, 'an earlier frame of ours');
    store.set(mod, MARK, VERSION);
    assert.equal(replaceable(mod, {}), false, 'already drawn');
    // A Mod looked at and left alone is not read again when the frames are redrawn.
    store.set(mod, 'selection', null);
    store.set(mod, MARK, 'kept');
    assert.equal(replaceable(mod, { previewIsAtlas: true }), false, 'kept');
    assert.equal(pickModel([{ kind: 'spine', role: 'front', id: 'f' }, { kind: 'spine', role: 'dynamic', id: 'd' }, { kind: 'spine', role: 'entrance', id: 'e' }]).id, 'd');
  } finally { fs.rmSync(fixture, { recursive: true }); }
});
