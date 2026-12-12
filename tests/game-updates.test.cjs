const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const { compareVersions, localClient, checkClient } = require('../app/src/main/games/update-versions.cjs');
const { createGameUpdates } = require('../app/src/main/games/updates.cjs');

function fixture(t) {
  const results = path.resolve(__dirname, '../test-results');
  fs.mkdirSync(results, { recursive: true });
  const root = fs.mkdtempSync(path.join(results, 'game-updates-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const write = (name, data) => {
    const file = path.join(root, name);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, data);
    return file;
  };
  return { root, write };
}
const reply = value => new Response(JSON.stringify(value), { headers: { 'Content-Type': 'application/json' } });
const branches = (tag = '7.2.0', preload = '7.3.0') => ({ retcode: 0, data: { game_branches: [{ game: { id: '1Z8W5NHUQb', biz: 'hk4e_cn' }, main: { tag }, pre_download: { tag: preload } }] } });

function unityString(text) {
  const bytes = Buffer.from(text, 'utf8');
  const padded = (bytes.length + 3) & ~3;
  const out = Buffer.alloc(4 + padded);
  out.writeUInt32LE(bytes.length, 0);
  bytes.copy(out, 4);
  return out;
}
function unityAsset(objects) {
  const types = [...new Set(objects.map(item => item.classId))];
  const parts = [Buffer.from('2021.3.39f1\0', 'ascii')];
  const header = Buffer.alloc(9);
  header.writeInt32LE(19, 0);
  header.writeUInt8(0, 4);
  header.writeInt32LE(types.length, 5);
  parts.push(header);
  for (const classId of types) {
    const entry = Buffer.alloc(classId === 114 ? 39 : 23);
    entry.writeInt32LE(classId, 0);
    entry.writeInt16LE(-1, 5);
    parts.push(entry);
  }
  const count = Buffer.alloc(4);
  count.writeInt32LE(objects.length, 0);
  parts.push(count);
  let metaLength = 48 + parts.reduce((sum, item) => sum + item.length, 0);
  let offset = 0;
  for (let index = 0; index < objects.length; index++) {
    const pad = (4 - (metaLength % 4)) % 4;
    if (pad) { parts.push(Buffer.alloc(pad)); metaLength += pad; }
    const entry = Buffer.alloc(24);
    entry.writeBigInt64LE(BigInt(index + 1), 0);
    entry.writeBigInt64LE(BigInt(offset), 8);
    entry.writeUInt32LE(objects[index].data.length, 16);
    entry.writeInt32LE(types.indexOf(objects[index].classId), 20);
    parts.push(entry);
    metaLength += 24;
    offset += objects[index].data.length;
  }
  const meta = Buffer.concat(parts);
  const dataOffset = Math.max(4096, (48 + meta.length + 15) & ~15);
  const body = Buffer.concat(objects.map(item => item.data));
  const out = Buffer.alloc(dataOffset + body.length);
  out.writeUInt32BE(22, 8);
  out.writeUInt8(0, 16);
  out.writeUInt32BE(meta.length, 20);
  out.writeBigUInt64BE(BigInt(out.length), 24);
  out.writeBigUInt64BE(BigInt(dataOffset), 32);
  meta.copy(out, 48);
  body.copy(out, dataOffset);
  return out;
}
function arknightsGlobalOptions(udtVersion, auditCode, extra = Buffer.alloc(0)) {
  return unityAsset([{
    classId: 114,
    data: Buffer.concat([
      Buffer.alloc(28),
      unityString('GlobalOptions'),
      unityString(''),
      unityString('Config/config'),
      unityString(''),
      Buffer.alloc(36),
      extra,
      unityString(udtVersion),
      unityString(auditCode),
      Buffer.from([1, 0, 0, 0]),
    ]),
  }]);
}
function unityPlayerSettings(company, product, bundleVersion) {
  return unityAsset([{
    classId: 129,
    data: Buffer.concat([
      Buffer.alloc(36),
      unityString(company),
      unityString(product),
      Buffer.alloc(64),
      unityString('public.app-category.games'),
      Buffer.alloc(32),
      unityString(bundleVersion),
      Buffer.alloc(32),
    ]),
  }]);
}

test('version comparisons reject unknown versions and compare numeric segments', () => {
  assert.equal(compareVersions('7.10.0', '7.9.0'), 1);
  assert.equal(compareVersions('1.2', '1.2.0'), 0);
  for (const value of ['', 'X.X.X', '1.2.0-beta', 'garbage']) assert.equal(compareVersions('1.2.0', value), null);
});

test('HoYoPlay uses live Sophon branches and keeps pre-downloads separate', async t => {
  const { write } = fixture(t);
  const game = { id: 'genshin-impact', gamePath: write('game/YuanShen.exe', 'synthetic') };
  write('game/config.ini', '[General]\ngame_version=7.1.0\nchannel=1\n');
  const local = localClient(game);
  assert.equal(local.region, 'cn');
  const calls = [];
  const result = await checkClient(game, local, async (url, options) => {
    calls.push({ url, options });
    return reply(branches());
  });
  assert.equal(result.state, 'available');
  assert.equal(result.latest, '7.2.0');
  assert.equal(result.preDownload, '7.3.0');
  assert.match(calls[0].url, /getGameBranches/);
  assert.doesNotMatch(calls[0].url, /getGamePackages/);
  assert.equal(calls[0].options.credentials, 'omit');
  assert.equal(calls[0].options.redirect, 'error');
  const current = await checkClient(game, { ...local, installed: '7.2.0' }, async () => reply(branches()));
  assert.equal(current.updateAvailable, false, 'pre-download is not a live update');
  assert.equal(current.state, 'current');
  assert.equal((await checkClient(game, { ...local, installed: '7.4.0' }, async () => reply(branches()))).state, 'ahead');
});

test('each HoYo game and server selects its own official branch', async () => {
  for (const [id, region, remoteId] of [['genshin-impact', 'global', 'gopR6Cufr3'], ['honkai-star-rail', 'cn', '64kMb5iAWu'], ['honkai-star-rail', 'global', '4ziysqXOQ8'], ['zzz', 'cn', 'x6znKlJ0xK'], ['zzz', 'global', 'U5hbdsT9W7']]) {
    const result = await checkClient({ id }, { state: 'unknown', installed: '1.0.0', region }, async url => {
      assert.equal(new URL(url).searchParams.get('game_ids[]'), remoteId);
      return reply({ retcode: 0, data: { game_branches: [{ game: { id: remoteId }, main: { tag: '2.0.0' } }] } });
    });
    assert.equal(result.state, 'available');
  }
});

test('WuWa reads installed common resources instead of the stale base version', async t => {
  const { write } = fixture(t);
  const game = { id: 'wuthering-waves', gamePath: write('wuwa/Client/Binaries/Win64/Client-Win64-Shipping.exe', 'synthetic') };
  write('wuwa/launcherDownloadConfig.json', JSON.stringify({ appId: '10003', version: '3.7.0', state: '', bundles: { UHD: { version: '3.7.1', state: '' } } }));
  write('wuwa/launcherDownloadConfig/common.json', JSON.stringify({ packName: 'common', version: '3.7.1' }));
  const local = localClient(game);
  assert.equal(local.installed, '3.7.1');
  assert.equal(local.region, 'cn');
  const result = await checkClient(game, local, async url => {
    assert.match(url, /\/10003_[^/]+\/G152\/official\//);
    return reply({ resourcePacks: { common: { version: '3.7.1' } }, predownload: { resourcePacks: { common: { version: '3.8.0' } } } });
  });
  assert.equal(result.state, 'current');
  write('wuwa/launcherDownloadConfig.json', JSON.stringify({ appId: '10003', version: '3.7.0', state: 'downloading' }));
  assert.equal(localClient(game).state, 'incomplete');
});

test('WuWa follows the selected launcher public metadata and rejects obsolete or foreign URLs', async t => {
  const { write } = fixture(t);
  const game = { id: 'wuthering-waves', gamePath: write('Kuro/Game/Wuthering Waves.exe', 'synthetic') };
  write('Kuro/Game/launcherDownloadConfig.json', JSON.stringify({ appId: '50004', version: '3.8.0' }));
  const source = 'https://prod-alicdn-gamestarter.kurogame.com/launcher/game/50004_PublicReleaseKey/G153/official/index.json';
  const setSource = url => {
    const bytes = Buffer.from(JSON.stringify({ games: [{ gameId: 'G153', resId: '50004', configUrl: url }] }));
    for (let index = 0; index < bytes.length; index++) bytes[index] ^= 0x63;
    write('Kuro/3.1.0.1/Assets/KRApp.conf', bytes.toString('base64'));
  };
  setSource(source);
  const local = localClient(game);
  assert.equal(local.source, source);
  assert.equal(local.region, 'global');
  assert.equal((await checkClient(game, local, async url => {
    assert.equal(url, source);
    return reply({ resourcePacks: { common: { version: '3.8.0' } } });
  })).state, 'current');
  for (const url of ['https://example.com/launcher/game/50004_Key/G153/official/index.json', 'https://prod-alicdn-gamestarter.kurogame.com/launcher/game/G153/50004_OldKey/index.json']) {
    setSource(url);
    assert.equal(localClient(game).source, undefined);
    assert.equal((await checkClient(game, localClient(game), () => assert.fail('must not use the obsolete global index'))).state, 'unsupported');
  }
});

test('Hypergryph verifies matching manifests and never calls a mismatch an upgrade', async t => {
  const { write } = fixture(t);
  const game = { id: 'endfield', gamePath: write('Hypergryph Launcher/games/Endfield/Endfield.exe', 'synthetic') };
  const manifest = 'official encrypted installation manifest';
  write('Hypergryph Launcher/games/Endfield/game_files', manifest);
  const hash = crypto.createHash('md5').update(manifest).digest('hex');
  const fetch = async (_, options) => {
    const request = JSON.parse(options.body).proxy_reqs[0].get_latest_game_req;
    assert.equal(request.appcode, '6LL0KJuqHBVz33WK');
    assert.equal(request.channel, '1');
    return reply({ proxy_rsps: [{ get_latest_game_rsp: { version: '1.6.4', pkg: { game_files_md5: hash } } }] });
  };
  const current = await checkClient(game, localClient(game), fetch);
  assert.equal(current.state, 'current');
  assert.equal(current.installed, '1.6.4');
  const mismatch = await checkClient(game, { ...localClient(game), manifestHash: 'a'.repeat(32) }, fetch);
  assert.equal(mismatch.state, 'verify');
  assert.equal(mismatch.updateAvailable, false);
  const ak = { id: 'arknights', gamePath: write('Arknights/Arknights.exe', 'synthetic') };
  write('Arknights/game_files', Buffer.alloc(16));
  assert.equal(localClient(ak).manifestHash, '', 'an encrypted empty manifest is not version evidence');
});

test('Hypergryph reads local versions from Unity assets when config.ini is encrypted', async t => {
  const { write } = fixture(t);
  const encrypted = Buffer.from([0x09, 0x6d, 0xd2, 0x70, 0x00, 0xfe, 0x73, 0x87, 0xdb, 0x49, 0x14, 0xe9, 0x34, 0xf4, 0x59, 0x2b]);
  const ak = { id: 'arknights', gamePath: write('Hypergryph Launcher/games/Arknights/Arknights.exe', 'synthetic') };
  write('Hypergryph Launcher/games/Arknights/config.ini', encrypted);
  write('Hypergryph Launcher/games/Arknights/game_files', Buffer.alloc(16));
  write('Hypergryph Launcher/games/Arknights/Arknights_Data/sharedassets0.assets', arknightsGlobalOptions('79.0.0', 'V079abcd1234'));
  const akLocal = localClient(ak);
  assert.equal(akLocal.installed, '79.0.0');
  assert.equal(akLocal.region, 'cn');
  const akUpdate = await checkClient(ak, akLocal, async () => reply({ proxy_rsps: [{ get_latest_game_rsp: { version: '80.0.0', client_version: '2.8.01', pkg: { game_files_md5: 'b'.repeat(32) } } }] }));
  assert.equal(akUpdate.state, 'available');
  assert.equal(akUpdate.updateAvailable, true);
  assert.equal(akUpdate.installed, '79.0.0');
  assert.equal(akUpdate.latest, '80.0.0');

  // Extra fields inserted before _udtVersion still resolve via the audit-code pair, and matching manifests upgrade hotfixes.
  write('Hypergryph Launcher/games/Arknights/Arknights_Data/sharedassets0.assets', arknightsGlobalOptions('80.0.0', 'V080zsmx63ekt3k7fvnt', Buffer.alloc(12)));
  const hotfixManifest = 'hotfix manifest payload exceeding sixteen bytes';
  write('Hypergryph Launcher/games/Arknights/game_files', hotfixManifest);
  const hotfixHash = crypto.createHash('md5').update(hotfixManifest).digest('hex');
  assert.equal(localClient(ak).installed, '80.0.0');
  const akHotfix = await checkClient(ak, localClient(ak), async () => reply({ proxy_rsps: [{ get_latest_game_rsp: { version: '80.0.1', client_version: '2.8.01', pkg: { game_files_md5: hotfixHash } } }] }));
  assert.equal(akHotfix.state, 'current');
  assert.equal(akHotfix.installed, '80.0.1');

  // When GlobalOptions is unavailable, Arknights falls back to PlayerSettings.bundleVersion against client_version.
  const akFallback = { id: 'arknights', gamePath: write('ArknightsFallback/Arknights.exe', 'synthetic') };
  write('ArknightsFallback/game_files', 'outdated manifest payload exceeding sixteen bytes');
  write('ArknightsFallback/Arknights_Data/globalgamemanagers', unityPlayerSettings('HyperGryph', 'Arknights', '2.7.91'));
  const fbOutdated = await checkClient(akFallback, localClient(akFallback), async () => reply({ proxy_rsps: [{ get_latest_game_rsp: { version: '80.0.0', client_version: '2.8.01', pkg: { game_files_md5: 'c'.repeat(32) } } }] }));
  assert.equal(fbOutdated.state, 'available');
  assert.equal(fbOutdated.installed, '2.7.91');
  assert.equal(fbOutdated.latest, '2.8.01');
  write('ArknightsFallback/Arknights_Data/globalgamemanagers', unityPlayerSettings('HyperGryph', 'Arknights', '2.8.01'));
  const fbMismatch = await checkClient(akFallback, localClient(akFallback), async () => reply({ proxy_rsps: [{ get_latest_game_rsp: { version: '80.0.1', client_version: '2.8.01', pkg: { game_files_md5: 'd'.repeat(32) } } }] }));
  assert.equal(fbMismatch.state, 'verify');

  // Endfield reads PlayerSettings.bundleVersion so outdated installs report available updates instead of unknown/verify.
  const ef = { id: 'endfield', gamePath: write('Hypergryph Launcher/games/Arknights Endfield/Endfield.exe', 'synthetic') };
  write('Hypergryph Launcher/games/Arknights Endfield/config.ini', encrypted);
  write('Hypergryph Launcher/games/Arknights Endfield/game_files', 'previous endfield manifest payload');
  write('Hypergryph Launcher/games/Arknights Endfield/Endfield_Data/globalgamemanagers', unityPlayerSettings('Hypergryph', 'Endfield', '1.7.2'));
  assert.equal(localClient(ef).installed, '1.7.2');
  const efUpdate = await checkClient(ef, localClient(ef), async () => reply({ proxy_rsps: [{ get_latest_game_rsp: { version: '1.7.3', client_version: '1.7.3', pkg: { game_files_md5: 'e'.repeat(32) } } }] }));
  assert.equal(efUpdate.state, 'available');
  assert.equal(efUpdate.updateAvailable, true);
  assert.equal(efUpdate.installed, '1.7.2');
  assert.equal(efUpdate.latest, '1.7.3');
});

test('unknown regions, unsupported channels, invalid replies and offline checks stay explicit', async t => {
  const { write } = fixture(t);
  const game = { id: 'zzz', gamePath: write('game/ZenlessZoneZero.exe', 'synthetic') };
  const local = localClient(game);
  assert.equal(local.state, 'regionRequired');
  assert.equal((await checkClient(game, local, () => assert.fail('must not guess the server'))).state, 'regionRequired');
  const ready = { ...local, state: 'unknown', region: 'cn' };
  assert.equal((await checkClient(game, ready, async () => reply({}))).state, 'error');
  assert.equal((await checkClient(game, ready, async () => { throw Error('offline'); })).updateAvailable, false);
  assert.equal((await checkClient(game, { ...ready, region: 'bilibili' }, () => assert.fail('unsupported endpoint'))).state, 'unsupported');
});

test('checks coalesce, cache for one hour, persist preferences and isolate MI failures', async t => {
  const { root, write } = fixture(t);
  const game = { id: 'genshin-impact', gamePath: write('game/YuanShen.exe', 'synthetic'), modLoaderPath: 'XXMI Launcher.exe' };
  write('game/config.ini', '[General]\ngame_version=7.1.0\n');
  let requests = 0, miRequests = 0, time = 10000000;
  const options = { userData: root, getGame: id => id === game.id ? game : null, supportsMi: () => true, now: () => time,
    fetch: async () => { requests++; return reply(branches()); },
    checkMi: async () => { miRequests++; throw Error('offline'); } };
  const service = createGameUpdates(options);
  const states = await Promise.all([service.check({ gameId: game.id }), service.check({ gameId: game.id })]);
  assert.equal(requests, 1);
  assert.equal(miRequests, 1);
  assert.equal(states[0].client.updateAvailable, true);
  assert.equal(states[0].miError, 'checkFailed');
  await service.check({ gameId: game.id });
  assert.equal(requests, 1);
  await service.check({ gameId: game.id, manual: true });
  assert.equal(requests, 2);
  time += 3600000;
  await service.check({ gameId: game.id });
  assert.equal(requests, 3);
  service.configure({ gameId: game.id, enabled: false, region: 'cn' });
  const restarted = createGameUpdates(options);
  assert.equal(restarted.state(game.id).enabled, false);
  await restarted.check({ gameId: game.id });
  assert.equal(requests, 3);
  await restarted.check({ gameId: game.id, manual: true });
  assert.equal(requests, 4);
  write('game/config.ini', '[General]\ngame_version=7.2.0\n');
  assert.equal(restarted.state(game.id).client.latest, '', 'a changed installation invalidates old comparisons');
});

test('a local MI change keeps what the last check found and reads the installed side again', async t => {
  const { root, write } = fixture(t);
  const game = { id: 'genshin-impact', gamePath: write('game/YuanShen.exe', 'synthetic'), modLoaderPath: 'XXMI Launcher.exe' };
  write('game/config.ini', '[General]\ngame_version=7.1.0\n');
  let installed = '1.5.0', requests = 0, reads = 0, time = 10000000;
  const components = () => [{ id: 'GIMI', installed, latest: '1.5.1', updateAvailable: installed !== '1.5.1' }];
  const changes = [];
  const options = { userData: root, getGame: id => id === game.id ? game : null, supportsMi: () => true, now: () => time,
    fetch: async () => { requests++; return reply(branches()); }, onChange: value => changes.push(value),
    checkMi: async () => ({ success: true, components: components() }),
    readMi: async () => { reads++; return { success: true, components: components() }; } };
  const service = createGameUpdates(options);
  await service.refreshMi(game.id);
  assert.equal(reads, 0, 'nothing was checked yet, so there is nothing to keep');
  const checked = await service.check({ gameId: game.id });
  assert.equal(checked.components[0].updateAvailable, true);
  installed = '1.5.1';
  time += 1000;
  await service.refreshMi(game.id);
  const state = service.state(game.id);
  assert.equal(requests, 1, 'no one is asked again');
  assert.equal(state.lastCheckedAt, checked.lastCheckedAt);
  assert.equal(state.client.latest, checked.client.latest);
  assert.deepEqual(state.components, [{ id: 'GIMI', installed: '1.5.1', latest: '1.5.1', updateAvailable: false }]);
  assert.deepEqual(changes.at(-1).components, state.components);
  assert.deepEqual(createGameUpdates(options).state(game.id).components, state.components, 'the saved record follows');
  // A read that could not finish leaves the record as it was.
  options.readMi = async () => ({ success: true, busy: true, components: [] });
  await createGameUpdates(options).refreshMi(game.id);
  assert.deepEqual(createGameUpdates(options).state(game.id).components, state.components);
});

test('automatic and manual checks include independent sources without a configured MI and isolate failures', async t => {
  const { root } = fixture(t);
  const game = { id: 'endfield', modLoaderPath: '' };
  const calls = [], events = [];
  const extraSources = () => Object.fromEntries(['eff', 'vulkan', 'hdr'].map(key => [key, {
    async checkUpdates({ force }) {
      calls.push([key, force]);
      if (key === 'vulkan') throw Error('offline');
      return { success: true, enabled: false, updates: { updateAvailable: true } };
    },
  }]));
  const service = createGameUpdates({
    userData: root, getGame: () => game, supportsMi: () => true, extraSources,
    checkMi: async () => { throw Error('unavailable'); }, onChange: value => events.push(value),
  });
  await Promise.all([service.check({ gameId: game.id }), service.check({ gameId: game.id })]);
  assert.deepEqual(calls, [['eff', false], ['vulkan', false], ['hdr', false]]);
  assert.deepEqual(events.at(-1).failedSources, ['vulkan']);
  assert.ok(events.at(-1).snapshots.eff.updates.updateAvailable);
  await service.check({ gameId: game.id, manual: true });
  assert.deepEqual(calls.slice(3), [['eff', true], ['vulkan', true], ['hdr', true]]);
  assert.ok(events.at(-1).snapshots.hdr.updates.updateAvailable);
  assert.equal(events.at(-1).miError, 'checkFailed');
});

test('installing one update retains other checked versions even after a partial disk read and restart', async t => {
  const { root } = fixture(t);
  const game = { id: 'endfield', modLoaderPath: 'XXMI Launcher.exe' };
  const rows = ['Launcher', 'XXMI', 'EFMI'].map(id => ({ id, installed: '1.0', latest: '2.0', updateAvailable: true }));
  const options = {
    userData: root, getGame: () => game, supportsMi: () => true,
    checkMi: async () => ({ success: true, components: rows }),
    readMi: async () => ({ success: true, components: [{ id: 'XXMI', installed: '2.0', latest: '', updateAvailable: false }] }),
  };
  const service = createGameUpdates(options);
  const checked = await service.check({ gameId: game.id });
  service.configure({ gameId: game.id, enabled: false, region: 'auto' });
  await service.refreshMi(game.id);
  const saved = createGameUpdates(options).state(game.id);
  assert.equal(saved.lastCheckedAt, checked.lastCheckedAt);
  assert.deepEqual(saved.components.map(row => row.latest), ['2.0', '2.0', '2.0']);
  assert.deepEqual(saved.components.filter(row => row.updateAvailable).map(row => row.id), ['Launcher', 'EFMI']);
});

test('a region change during a check cannot publish the former server result', async t => {
  const { root, write } = fixture(t);
  const game = { id: 'genshin-impact', gamePath: write('game/YuanShen.exe', 'synthetic') };
  write('game/config.ini', '[General]\ngame_version=7.1.0\n');
  let resolve;
  const response = new Promise(done => { resolve = done; });
  const service = createGameUpdates({ userData: root, getGame: () => game, supportsMi: () => false, fetch: () => response });
  const pending = service.check({ gameId: game.id });
  service.configure({ gameId: game.id, region: 'global', enabled: false });
  resolve(reply(branches()));
  await pending;
  assert.equal(service.state(game.id).region, 'global');
  assert.equal(service.state(game.id).client.latest, '');
});
