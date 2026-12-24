const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { imageUrl, mergeCharacters, createCharacterCatalogService, fetchCharacters } = require('../app/src/main/characters/catalog-source.cjs');
const records = ['新角色', '安可', '今汐', '散华', '吟霖'].map((name, id) => ({ name, en: 'Character ' + id, image: 'https://api.encore.moe/portrait.webp' }));
const response = (items = records) => new Response(JSON.stringify({ roleList: items.map((record, Id) => ({ Id, Name: record.name, RoleHeadIcon: record.image })) }), { headers: { 'content-type': 'application/json' } });

test('merging catalogs keeps custom categories, canonical aliases and local metadata', () => {
  const base = { defaultCharacters: ['人工分类', '安可', 'NPC'], manualMappings: { 'character 0': { displayName: '人工分类' } }, characterNameMap: { pairs: [] } };
  const original = JSON.stringify(base);
  const merged = mergeCharacters(base, records);
  assert.equal(JSON.stringify(base), original);
  assert.equal(merged.defaultCharacters[0], '人工分类');
  assert.equal(merged.defaultCharacters.at(-1), 'NPC');
  assert.equal(merged.defaultCharacters.includes('新角色'), false);
  assert.equal(merged.manualMappings['新角色'].displayName, '人工分类');
  assert.equal(merged.characterImages['人工分类'], records[0].image);
  assert.ok(merged.defaultCharacters.includes('今汐'));
});
test('remote metadata rejects filesystem names and non-HTTPS image payloads', () => {
  const merged = mergeCharacters({ defaultCharacters: [] }, [...records, { name: '../escape', image: 'file:///secret' }]);
  assert.equal(merged.defaultCharacters.includes('../escape'), false);
  for (const url of ['file:///secret', 'data:image/svg+xml,secret', 'http://localhost/a.png', 'https://evil.test/a.png', 'https://user:pass@api.encore.moe/a.png']) assert.equal(imageUrl(url), null);
  assert.throws(() => mergeCharacters({}, [{ name: 'only one' }]));
});
test('updates are cached atomically, deduplicated, and preserved when offline', async t => {
  const parent = fs.realpathSync(os.tmpdir());
  const directory = fs.mkdtempSync(path.join(parent, 'qaqm-catalog-'));
  t.after(() => { assert.equal(path.dirname(fs.realpathSync(directory)), parent); fs.rmSync(directory, { recursive: true, force: true }); });
  let calls = 0, updates = 0, offline = false;
  const service = createCharacterCatalogService({ cacheDir: directory, fetchFn: async () => { calls++; if (offline) throw Error('offline'); return response(); }, onUpdate: () => updates++ });
  const [a, b] = await Promise.all([service.refresh('wuthering-waves', true), service.refresh('wuthering-waves', true)]);
  assert.deepEqual(a, b); assert.equal(a.success, true); assert.equal(calls, 2); assert.equal(updates, 1);
  const saved = fs.readFileSync(path.join(directory, 'wuthering-waves.json'), 'utf8');
  await service.refresh('wuthering-waves'); assert.equal(calls, 2);
  offline = true;
  assert.equal((await service.refresh('wuthering-waves', true)).success, false);
  assert.equal(fs.readFileSync(path.join(directory, 'wuthering-waves.json'), 'utf8'), saved);
  const reloaded = createCharacterCatalogService({ cacheDir: directory });
  assert.ok(reloaded.merge('wuthering-waves', { defaultCharacters: ['我的分类'] }).defaultCharacters.includes('新角色'));
  assert.equal((await service.refresh('../escape', true)).success, false);
});
test('oversized and invalid responses are not accepted as new catalogs', async () => {
  await assert.rejects(fetchCharacters('wuthering-waves', async () => new Response('[]', { headers: { 'content-length': '5000000' } })), /too large/);
  await assert.rejects(fetchCharacters('wuthering-waves', async () => new Response('{broken')), /JSON/);
});

test('EXDEV catalog saves survive restart and a failed copy keeps the previous catalog', async t => {
  const parent = fs.realpathSync(os.tmpdir());
  const directory = fs.mkdtempSync(path.join(parent, 'qaqm-catalog-exdev-'));
  t.after(() => { t.mock.restoreAll(); assert.equal(path.dirname(fs.realpathSync(directory)), parent); fs.rmSync(directory, { recursive: true, force: true }); });
  const file = path.join(directory, 'wuthering-waves.json');
  const rename = fs.renameSync;
  t.mock.method(fs, 'renameSync', (from, to) => {
    if (to === file) throw Object.assign(Error('rename rejected'), { code: 'EXDEV' });
    return rename(from, to);
  });
  let nextRecords = records;
  const service = createCharacterCatalogService({ cacheDir: directory, fetchFn: async () => response(nextRecords) });
  assert.equal((await service.refresh('wuthering-waves', true)).success, true);
  const saved = fs.readFileSync(file, 'utf8');
  assert.ok(createCharacterCatalogService({ cacheDir: directory }).merge('wuthering-waves', {}).defaultCharacters.includes('新角色'));
  nextRecords = records.map((record, index) => index ? record : { ...record, name: '另一位新角色' });
  t.mock.method(fs, 'copyFileSync', (_, to) => { fs.writeFileSync(to, '{partial'); throw Object.assign(Error('disk full'), { code: 'ENOSPC' }); });
  assert.equal((await service.refresh('wuthering-waves', true)).success, false);
  assert.equal(fs.readFileSync(file, 'utf8'), saved);
  for (const catalog of [service, createCharacterCatalogService({ cacheDir: directory })]) {
    const merged = catalog.merge('wuthering-waves', {});
    assert.ok(merged.defaultCharacters.includes('新角色'));
    assert.equal(merged.defaultCharacters.includes('另一位新角色'), false);
  }
});

test('encore api-v2 image URLs are accepted and broken null-image caches auto-refresh', async t => {
  assert.equal(
    imageUrl('https://api-v2.encore.moe/resource/Data/Game/Aki/UI/UIResources/Common/Image/IconRoleHead256/T_IconRoleHead256_77_UI.webp'),
    'https://api-v2.encore.moe/resource/Data/Game/Aki/UI/UIResources/Common/Image/IconRoleHead256/T_IconRoleHead256_77_UI.webp'
  );
  assert.equal(
    imageUrl('https://is1-ssl.mzstatic.com/image/thumb/app/128x128bb.jpg'),
    'https://is1-ssl.mzstatic.com/image/thumb/app/128x128bb.jpg'
  );
  assert.equal(
    imageUrl('https://launcher-webstatic.mihoyo.com/launcher-public/icon.png'),
    'https://launcher-webstatic.mihoyo.com/launcher-public/icon.png'
  );
  const parent = fs.realpathSync(os.tmpdir());
  const directory = fs.mkdtempSync(path.join(parent, 'qaqm-catalog-v2-'));
  t.after(() => { assert.equal(path.dirname(fs.realpathSync(directory)), parent); fs.rmSync(directory, { recursive: true, force: true }); });
  fs.writeFileSync(path.join(directory, 'wuthering-waves.json'), JSON.stringify({
    updatedAt: Date.now(),
    records: records.map(item => ({ ...item, image: null }))
  }));
  let calls = 0;
  const v2Records = records.map((item, index) => ({ ...item, image: `https://api-v2.encore.moe/icon-${index}.webp` }));
  const service = createCharacterCatalogService({
    cacheDir: directory,
    fetchFn: async () => { calls++; return response(v2Records); }
  });
  const result = await service.refresh('wuthering-waves', false);
  assert.equal(result.success, true);
  assert.equal(calls, 2);
  const merged = service.merge('wuthering-waves', { defaultCharacters: [] });
  assert.equal(merged.characterImages['新角色'], 'https://api-v2.encore.moe/icon-0.webp');
});

const source = (gameId, body, headers = {}, now) => fetchCharacters(gameId, async url => {
  const answer = typeof body === 'function' ? body(url) : body;
  return new Response(typeof answer === 'string' ? answer : JSON.stringify(answer), { headers });
}, now);
test('Endfield tells its two leads apart by the picture', async () => {
  const card = (name, code, picture) => `<div style="background-image:url(https://web.hycdn.cn/media/${picture}.c391b13d.png)"><p class="OperatorItem_nameText__a">${name}</p><p class="OperatorItem_codename__a">// ${code}</p></div>`;
  const found = await source('endfield', card('管理员', 'Endministrator', 'endministrator1') + card('管理员', 'Endministrator', 'endministrator2') +
    ['佩丽卡', '余烬', '弧光', '秋栗'].map(name => card(name, 'X', 'x')).join(''));
  assert.deepEqual(found.map(item => item.name), ['女主', '男主', '佩丽卡', '余烬', '弧光', '秋栗']);
  assert.match(found[0].image, /endministrator1\./); assert.match(found[1].image, /endministrator2\./);
});
test('NTE lists every playable character once and names both leads', async () => {
  const row = (name, icon) => ({ ItemName: { SourceString: name }, ItemIcon: { AssetPathName: `/Game/UI/UI_Icon/AvatarImage/${icon}.${icon}` } });
  const found = await source('neverness-to-everness', [{ Rows: {
    1091: row('安魂曲', 'story'), 1004: row('安魂曲', 'player_004'), 1046: row('「零」', 'player_046'), 1051: row('「零」', 'player_009'),
    1078: row('妮夏', 'player_078'), 1074: row('Exe', 'player_074'), 1999: { ItemName: {}, ItemIcon: { AssetPathName: '' } }
  } }]);
  assert.deepEqual(found.map(item => item.name), ['安魂曲', '男主', '女主', 'Exe', '妮夏']);
  assert.equal(found[0].image, 'https://raw.githubusercontent.com/Waifus-Grace/NTE_Assets/main/UI_Icon/AvatarImage/player_004.png');
});
test('Silver Palace leaves out trial copies and may exceed the common size limit', async () => {
  const item = (id, zh, en, display_type = '2') => ({ id, display_type, names: { zh, en, zhtw: zh }, icons: { head: `/icons/Character/CharacterHead/icon_character_head_${id}.png` } });
  const found = await source('silver-palace', { characters: [item('101', '雾宁', 'Munin', '1'), item('1001', '雾宁', 'Munin'), item('1002', '海基', 'Hugin'), item('1003', '法索', 'Firtho'),
    item('1501', '厄什栗', 'Ashley'), item('1503', '雷可司', 'Rex')] }, { 'content-length': '9000000' });
  assert.deepEqual(found.map(entry => entry.name), ['雾宁', '海基', '法索', '厄什栗', '雷可司']);
  assert.match(found[0].image, /SilverPalaceWiki\/main\/wiki\/public\/icons\/Character\/CharacterHead\/icon_character_head_1001\.webp$/);
});
test('Azur Promilia splits its lead and waits for the release date of announced characters', async () => {
  const row = (id, en, date) => ({ printouts: { Id: [id], 英文名: [en], 实装日期: [date] } });
  const characters = { query: { results: { 源千代: row('104001', 'MINAMOTO CHIYO', '2026年12月17日'), 星临者: row('199001', 'STARBORN', '2026年11月26日'), 洛卿: row('101006', 'LUO QING', '2027年xx月xx日'),
    佩佩: row('101008', 'PEIPEI', '2026年11月26日'), 阿比: row('107003', 'ABBY', '2026年11月26日'), 明年: row('1', 'LATER', '2027年1月5日') } } };
  const portraits = { query: { allimages: ['199001', '199002', '104001'].map(id => ({ name: `Tex_icon_hero_m_${id}.png`, url: `https://patchwiki.biligame.com/images/ap/${id}.png` })) } };
  const page = url => url.includes('allimages') ? portraits : characters;
  const names = async day => (await source('azur-promilia', page, {}, Date.parse(day))).map(item => item.name);
  assert.deepEqual(await names('2026-12-25'), ['源千代', '女主', '男主', '佩佩', '阿比']);
  assert.ok((await names('2027-01-06')).includes('明年'));
  const [chiyo, female, male] = await source('azur-promilia', page, {}, Date.parse('2026-12-25'));
  assert.equal(chiyo.en, 'Minamoto Chiyo');
  assert.match(female.image, /\/199001\.png$/); assert.match(male.image, /\/199002\.png$/);
});

const config = game => JSON.parse(fs.readFileSync(path.join(__dirname, '../runtime-resources/games', game, 'character-config.json'), 'utf8'));
test('names lead to one character each, including the spellings of GameBanana categories', () => {
  const categories = {
    'silver-palace': { 'Captain Kaboom': '咯噔队长', Cinderella: '厄什栗', Ashley: '厄什栗', 'Cynthia II': '馨西亚二世', 'Red Rose': '红蔷薇', 女主: '雾宁', 男主: '海基' },
    'azur-promilia': { Tushan: '涂山小玉', 'Peng Peng': '芃芃', 'Starborn (F)': '女主', starbornfemale: '女主', 'Starborn (M)': '男主', '星临者（男）': '男主' },
    'neverness-to-everness': { Sakiri: '早雾', Hotori: '浔', Aurelia: '海月', Linko: '灵可', Daffodill: '达芙蒂尔', Akane: '明音凛', Zankou: '残虹', Elyms: '曳尔沐', Exe: 'Exe', 'Zero (F)': '女主', 'NPCs and Entities': 'NPC',
      尼察: '妮夏', 凛子: '灵可', 法蒂亚: '法帝娅', 达芙迪尔: '达芙蒂尔', 黑鸟: '黑羽', 埃德加: '埃德嘉', 赤音: '明音凛' }
  };
  for (const [game, expected] of Object.entries(categories)) {
    const { manualMappings, characterNameMap, defaultCharacters, characterImages } = config(game);
    for (const [name, character] of Object.entries(expected)) assert.equal(manualMappings[name.toLowerCase()]?.displayName, character, name);
    assert.equal(new Set(defaultCharacters).size, defaultCharacters.length);
    for (const { zh, en, jasmName, aliases = [] } of characterNameMap.pairs) {
      assert.ok(defaultCharacters.includes(zh)); assert.ok(imageUrl(characterImages[zh]), zh);
      for (const name of [zh, en, jasmName, ...aliases]) assert.equal(manualMappings[name.toLowerCase()].displayName, zh, name);
    }
  }
});
test('a list saved under former names does not bring those characters back', () => {
  const base = config('neverness-to-everness');
  const merged = mergeCharacters(base, ['法蒂亚', '凛子', '黑鸟', '达芙迪尔', '埃德加'].map(name => ({ name, image: 'https://wiki.mysqil.com/images/characters/a.webp' })));
  assert.deepEqual(merged.defaultCharacters, base.defaultCharacters);
  assert.match(merged.characterImages['法帝娅'], /mysqil/);
});
