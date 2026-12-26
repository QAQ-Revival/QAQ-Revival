const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { fetchSkinCatalog, parseWikiPage, parseNteSkins, parseSilverPalaceSkins } = require('../app/src/main/characters/skin-sources.cjs');
const { createCharacterSkinCatalogService, mergeSkinCatalog } = require('../app/src/main/characters/skin-catalog-source.cjs');
const image = 'https://static.wikia.nocookie.net/example/skin.png';
const skin = (id, extra = {}) => ({ id, sectionId: 'skin:' + id, nameZh: id, nameEn: id, image, ...extra });
const page = text => ({ pageid: 42, title: 'New Outfit', revisions: [{ slots: { main: { content: text } } }] });

test('wiki outfits split protagonist genders and accept image comments without mixing character identities', () => {
  const text = '{{Outfit Infobox\n|character = Rover\n|type = Signature\n|image = <!-- old.png --> Combined.png\n}}\n<gallery>\nOutfit Male Rover Splash Art.png|Male\nOutfit Female Rover Splash Art.png|Female\n</gallery>\n{{Other Languages\n|en = New Outfit\n|zhs = 新外观\n}}';
  const records = parseWikiPage('wuthering-waves', page(text), { characters: [] }, {});
  assert.deepEqual(records.map(item => item.character.nameZh), ['男主', '女主']);
  assert.equal(records[0].skin.sourceImageFile, 'Outfit Male Rover Splash Art.png');
  assert.equal(records[1].skin.sourceImageFile, 'Outfit Female Rover Splash Art.png');
  assert.notEqual(records[0].skin.id, records[1].skin.id);
  const single = parseWikiPage('wuthering-waves', page(text.replace('Rover\n', 'Encore\n')), { characters: [] }, { manualMappings: { encore: { displayName: '安可', canonicalEnName: 'Encore' } } });
  assert.equal(single[0].skin.sourceImageFile, 'Combined.png');
  assert.equal(single[0].character.nameZh, '安可');
});

test('NTE excludes default, hidden and incomplete rows and keeps distinct outfits sharing the same data-table URL', () => {
  const row = { AppearanceType: 'EAppearanceType::Fashion', CharacterID: '1051', IsDefault: false, IsCharacterShow: true,
    Name: { SourceString: '新外观', LocalizedString: 'New outfit' }, AppearanceData: { PlayerAppearanceAsset: { AssetPathName: '/Game/Characters/model' } }, PortraitImg: { AssetPathName: '/Game/UI/UI/Appearance/skin.skin' } };
  const base = { gameId: 'neverness-to-everness', characters: [{ nameZh: '男主', nameEn: 'Zero (Male)', skins: [skin('nte-fashion-first', { sourceFashionId: 'Fashion_first', sourceCharacterId: '1051' })] }] };
  const incoming = parseNteSkins([{ Rows: {
    Fashion_first: row, Fashion_second: { ...row, Name: { SourceString: '另一套' } },
    Fashion_default: { ...row, IsDefault: true }, Fashion_default_table: row,
    Fashion_hidden: { ...row, IsCharacterShow: false }, Fashion_incomplete: { ...row, AppearanceData: {} }
  } }], [{ Rows: { '1051': { ItemName: { SourceString: '零', LocalizedString: 'Zero' } } } }], [{ Rows: { '1051': { DefaultFashionID: 'Fashion_default_table' } } }], 'a'.repeat(40), base, {});
  assert.equal(incoming.characters[0].nameZh, '男主');
  assert.equal(incoming.characters[0].skins.length, 2);
  assert.equal(incoming.characters[0].skins[0].nameEn, 'New outfit');
  const mainland = parseNteSkins([{ Rows: { Fashion_third: { ...row, Name: { SourceString: '新外观', LocalizedString: '新外观' } } } }], [{ Rows: { '1051': { ItemName: { SourceString: '零' } } } }], [{ Rows: {} }], 'a'.repeat(40), base, {});
  assert.equal(mainland.characters[0].skins[0].nameEn, '');
  const merged = mergeSkinCatalog(base, incoming);
  assert.equal(merged.characters[0].skins.length, 2);
  assert.equal(merged.characters[0].skins[0].id, 'nte-fashion-first');
});

test('NTE reads all three tables at the same main commit when the API is limited', async () => {
  const revision = 'a'.repeat(40);
  const seen = [];
  const fetchCatalog = branch => fetchSkinCatalog('neverness-to-everness', {}, {}, async url => {
    if (url.startsWith('https://api.github.com/')) return new Response('', { status: 403 });
    if (url.endsWith('/tree/main')) return Response.json({ refInfo: { name: branch, currentOid: revision } });
    seen.push(url);
    const outfit = { AppearanceType: 'EAppearanceType::Fashion', CharacterID: '1', IsCharacterShow: true,
      Name: { SourceString: '外观' }, AppearanceData: { PlayerAppearanceAsset: { AssetPathName: 'model' } },
      PortraitImg: { AssetPathName: '/Game/UI/outfit' } };
    const rows = url.endsWith('/DT_Character.json') ? { 1: { ItemName: { SourceString: '角色' } } }
      : url.endsWith('/DT_AppearanceData.json') ? { Fashion: outfit } : {};
    return Response.json([{ Rows: rows }]);
  });
  await assert.rejects(fetchCatalog('other'));
  assert.equal((await fetchCatalog('main')).source.revision, revision);
  assert.equal(seen.length, 3);
  assert.ok(seen.every(url => url.startsWith(`https://raw.githubusercontent.com/Waifus-Grace/NTE_Assets/${revision}/`)));
});

test('Silver Palace lists outfits beyond the default one and skips trial copies', () => {
  const outfit = (id, zh, is_default, icons) => ({ id, is_default, names: { zh, en: 'Outfit ' + id }, icons });
  const skins = [outfit(1, '灰姑娘', true, {}), outfit(2, '魔法一夜', false, { unlock_illustration: '/icons/a.png' }), outfit(3, '新任助手', false, { card: '/icons/b.png' })];
  const names = { zh: '厄什栗', en: 'Ashley' };
  const { characters } = parseSilverPalaceSkins({ characters: [{ display_type: '2', names, skins }, { display_type: '1', names, skins }] }, { characters: [] },
    { manualMappings: { 厄什栗: { displayName: '厄什栗', canonicalEnName: 'Cinderella' } } });
  assert.deepEqual(characters.map(item => [item.nameZh, item.nameEn, item.skins.map(entry => entry.nameZh)]), [['厄什栗', 'Cinderella', ['魔法一夜', '新任助手']]]);
  assert.match(characters[0].skins[0].image, /public\/icons\/a\.webp$/);
  const base = { gameId: 'silver-palace', characters };
  assert.equal(mergeSkinCatalog(base, base).characters[0].skins.length, 2);
});

test('updates preserve section IDs and omitted skins, survive restart, and keep the last catalog on failure', async t => {
  const parent = fs.realpathSync(os.tmpdir()), dir = fs.mkdtempSync(path.join(parent, 'qaqm-skins-'));
  t.after(() => { assert.equal(path.dirname(fs.realpathSync(dir)), parent); fs.rmSync(dir, { recursive: true, force: true }); });
  const gameId = 'zzz', sourcePageUrl = 'https://zenless-zone-zero.fandom.com/wiki/An_Outfit';
  const base = { gameId, characters: [{ nameZh: '安比', nameEn: 'Anby', skins: [skin('old-id', { sourcePageUrl }), skin('retained')] }] };
  let calls = 0, failure = false, invalid = false;
  const service = createCharacterSkinCatalogService({ cacheDir: dir, fetchCatalog: async () => {
    calls++;
    if (failure) throw Error('offline');
    return { gameId, characters: [{ nameZh: '安比', nameEn: 'Anby', skins: [skin('new-generated-id', { sourcePageUrl, nameZh: '更新后的名称' }), skin('new-skin', { image: invalid ? 'file:///private' : image })] }] };
  } });
  const [a, b] = await Promise.all([service.refresh(gameId, base, {}), service.refresh(gameId, base, {})]);
  assert.deepEqual(a, b); assert.equal(calls, 1); assert.equal(a.added, 1);
  const merged = service.merge(gameId, base);
  assert.deepEqual(merged.characters[0].skins.map(item => item.id), ['old-id', 'retained', 'new-skin']);
  assert.equal(merged.characters[0].skins[0].sectionId, 'skin:old-id');
  assert.equal(merged.characters[0].skins[0].nameZh, '更新后的名称');
  const saved = fs.readFileSync(path.join(dir, gameId + '.json'), 'utf8');
  failure = true;
  assert.equal((await service.refresh(gameId, base, {})).success, false);
  failure = false; invalid = true;
  assert.equal((await service.refresh(gameId, base, {})).success, false);
  assert.equal(fs.readFileSync(path.join(dir, gameId + '.json'), 'utf8'), saved);
  const restarted = createCharacterSkinCatalogService({ cacheDir: dir });
  assert.deepEqual(restarted.merge(gameId, base), merged);
  assert.equal((await service.refresh('endfield', {}, {})).unsupported, true);
});
