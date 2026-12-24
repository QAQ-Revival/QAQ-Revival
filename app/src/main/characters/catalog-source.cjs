const i18n = require("../../shared/i18n/core.cjs");
const path = require('node:path');
const {
  readJsonFileSync,
  writeJsonFileSync
} = require("../core/json-store.cjs");
const SOURCES = {
  arknights: ['https://raw.githubusercontent.com/Kengxxiao/ArknightsGameData/master/zh_CN/gamedata/excel/character_table.json'],
  'genshin-impact': require("../games/genshin/catalog.cjs").CHARACTER_SOURCES,
  'wuthering-waves': ['https://api.encore.moe/zh-Hans/character', 'https://api.encore.moe/en/character'],
  zzz: ['https://raw.githubusercontent.com/EnkaNetwork/API-docs/master/store/zzz/avatars.json', 'https://raw.githubusercontent.com/EnkaNetwork/API-docs/master/store/zzz/locs.json'],
  'honkai-star-rail': ['https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/index_new/cn/characters.json', 'https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/index_new/en/characters.json'],
  endfield: ['https://endfield.hypergryph.com/operator'],
  'neverness-to-everness': ['https://raw.githubusercontent.com/Waifus-Grace/NTE_Assets/main/DataTable/Character/DT_Character.json'],
  'silver-palace': ['https://raw.githubusercontent.com/mc-ctrl/SilverPalaceWiki/main/WikiOutput/characters.json'],
  'azur-promilia': [
    { action: 'ask', query: '[[分类:角色]]|?id|?英文名|?实装日期|limit=500' },
    { action: 'query', list: 'allimages', aiprefix: 'Tex_icon_hero_m_', aiprop: 'url', ailimit: '500' }
  ].map(query => 'https://wiki.biligame.com/ap/api.php?' + new URLSearchParams({ ...query, format: 'json' }))
};
const MB = 1024 * 1024;
const MAX_BYTES = { arknights: 48 * MB, 'silver-palace': 24 * MB };
const RESOURCE_DIRS = {
  arknights: 'arknights',
  'genshin-impact': 'genshin-impact',
  'wuthering-waves': 'wuwa',
  zzz: 'zzz',
  'honkai-star-rail': 'honkai-star-rail',
  endfield: 'endfield',
  'neverness-to-everness': 'neverness-to-everness',
  'silver-palace': 'silver-palace',
  'azur-promilia': 'azur-promilia'
};
const CATEGORIES = new Set(['NPC', '其他', 'UI', '功能', '大世界', '武器', '载具', '滑翔翼', '光锥']);
// The folders a library opens with: an empty one gets the game's whole roster, one with characters but no group for
// anything else (NPC, weapons, interface ...) gets those groups. One of them on disk leaves the rest to the user.
function missingGroups(folders, roster) {
  if (!folders.length) return roster;
  const groups = roster.filter(name => CATEGORIES.has(name));
  return groups.some(name => folders.includes(name)) ? [] : groups;
}
const safeName = value => typeof value === 'string' && value.length > 0 && value.length <= 100 && !/[<>:"/\\|?*\x00-\x1f]/.test(value) && !/[. ]$/.test(value) && !/^(\.{1,2}|CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\.|$)/i.test(value);
function imageUrl(value) {
  try {
    const url = new URL(value);
    if (url.protocol !== 'https:' || url.username || url.password) return null;
    const hosts = [
      'api.encore.moe',
      'api-v2.encore.moe',
      'enka.network',
      'raw.githubusercontent.com',
      'web.hycdn.cn',
      'wiki.mysqil.com',
      'patchwiki.biligame.com',
      'static.wikia.nocookie.net',
      'hw-media-cdn-mingchao.kurogame.com',
      'is1-ssl.mzstatic.com',
      'launcher-webstatic.mihoyo.com'
    ];
    return hosts.includes(url.hostname) || /^api-v\d+\.encore\.moe$/.test(url.hostname) ? url.href : null;
  } catch {
    return null;
  }
}
const decode = value => String(value || '').replace(/&amp;/g, '&').replace(/&quot;/g, '"').trim();
function normalizeRecords(records) {
  if (!Array.isArray(records) || records.length > 2000) throw Error(i18n.t("backend.characterCatalog.invalidCharacterList"));
  const valid = records.filter(item => item && safeName(item.name)).map(item => ({
    name: item.name,
    en: typeof item.en === 'string' ? item.en.slice(0, 100) : '',
    aliases: Array.isArray(item.aliases) ? item.aliases.filter(safeName).slice(0, 16) : [],
    image: imageUrl(item.image)
  }));
  if (valid.length < 5) throw Error(i18n.t("backend.characterCatalog.characterSourceReturnedTooFewValidEntries"));
  return valid;
}
function parseSource(gameId, texts, now = Date.now()) {
  let records;
  if (gameId === 'arknights') {
    records = Object.entries(JSON.parse(texts[0])).filter(([id, item]) => /^char_\d+_[a-z0-9]+$/i.test(id) && item.isNotObtainable !== true).map(([id, item]) => ({
      name: item.name,
      en: id,
      aliases: [id, item.appellation].filter(Boolean),
      image: `https://raw.githubusercontent.com/ArknightsAssets/ArknightsAssets2/cn/assets/dyn/arts/charavatars/${id}.png`
    }));
  } else if (gameId === 'genshin-impact') {
    records = require("../games/genshin/catalog.cjs").parseCharacters(...texts.map(text => JSON.parse(text)));
  } else if (gameId === 'wuthering-waves') {
    const english = new Map(JSON.parse(texts[1]).roleList.map(item => [item.Id, item.Name]));
    records = JSON.parse(texts[0]).roleList.filter(item => !item.Name.startsWith('漂泊者')).map(item => ({
      name: item.Name === '西格莉卡' ? '希格莉卡' : item.Name,
      en: english.get(item.Id),
      image: item.RoleHeadIcon,
      aliases: item.Name === '西格莉卡' ? [item.Name] : []
    }));
  } else if (gameId === 'zzz') {
    const loc = JSON.parse(texts[1]);
    records = Object.values(JSON.parse(texts[0])).map(item => ({
      name: loc['zh-cn']?.[item.Name]?.replace(/[「」]/g, ''),
      en: loc.en?.[item.Name],
      image: new URL(item.Image, 'https://enka.network').href
    }));
  } else if (gameId === 'honkai-star-rail') {
    const english = JSON.parse(texts[1]);
    const variants = {
      '1001': '三月七-存护',
      '1224': '三月七-巡猎',
      '1213': '丹恒-饮月',
      '1414': '丹恒-腾荒'
    };
    records = Object.values(JSON.parse(texts[0])).filter(item => !item.name.includes('{')).map(item => ({
      name: variants[item.id] || item.name,
      en: english[item.id]?.name,
      image: new URL(item.preview || item.icon, 'https://raw.githubusercontent.com/Mar-7th/StarRailRes/master/').href
    }));
  } else if (gameId === 'endfield') {
    // The site lists the lead twice under one name; only the picture tells the two apart.
    const leads = { endministrator1: '女主', endministrator2: '男主' };
    records = [...texts[0].matchAll(/background-image:url\((https:[^)]+)\)[\s\S]*?OperatorItem_nameText[^>]*>([^<]+)<[\s\S]*?OperatorItem_codename[^>]*>\/\/ ([^<]+)</g)].map(match => {
      const name = decode(match[2]), image = decode(match[1]);
      if (name !== '管理员') return { name, en: decode(match[3]), image };
      return { name: leads[/\/(endministrator\d)\./.exec(image)?.[1]], image };
    });
  } else if (gameId === 'neverness-to-everness') {
    // Both leads are called 「零」. A character may have more rows for the story; the first is the playable one.
    const leads = { 1046: '男主', 1051: '女主' };
    const seen = new Set();
    records = Object.entries(JSON.parse(texts[0])[0].Rows).map(([id, row]) => ({
      name: leads[id] || row.ItemName?.SourceString,
      image: 'https://raw.githubusercontent.com/Waifus-Grace/NTE_Assets/main/' +
        String(row.ItemIcon?.AssetPathName).replace('/Game/UI/', '').split('.')[0] + '.png'
    })).filter(item => item.name && !seen.has(item.name) && seen.add(item.name));
  } else if (gameId === 'silver-palace') {
    // Other display types are the copies used in trials and in the prologue.
    records = JSON.parse(texts[0]).characters.filter(item => Number(item.display_type) === 2).map(item => ({
      name: item.names.zh,
      en: item.names.en,
      aliases: [item.names.zhtw],
      image: 'https://raw.githubusercontent.com/mc-ctrl/SilverPalaceWiki/main/wiki/public' + item.icons.head.replace(/\.png$/, '.webp')
    }));
  } else if (gameId === 'azur-promilia') {
    const portraits = new Map(JSON.parse(texts[1]).query.allimages.map(item => [item.name, item.url]));
    const portrait = id => portraits.get(`Tex_icon_hero_m_${id}.png`);
    records = Object.entries(JSON.parse(texts[0]).query.results).flatMap(([name, { printouts }]) => {
      // An announced character has no full date yet, or a later one.
      const date = /^(\d{4})年(\d{1,2})月(\d{1,2})日$/.exec(printouts['实装日期']?.[0]);
      if (!date || Date.UTC(date[1], date[2] - 1, date[3]) > now) return [];
      const id = printouts.Id?.[0];
      // One page covers both leads; the male one is the next number.
      if (id === '199001') return [
        { name: '女主', en: 'Starborn (Female)', image: portrait(id) },
        { name: '男主', en: 'Starborn (Male)', image: portrait('199002') }
      ];
      return { name, en: String(printouts['英文名']?.[0] || '').toLowerCase().replace(/\b[a-z]/g, letter => letter.toUpperCase()), image: portrait(id) };
    });
  } else throw Error(i18n.t("backend.characterCatalog.unsupportedCharacterSource"));
  return normalizeRecords(records);
}
async function fetchCharacters(gameId, fetchFn = fetch, now = Date.now()) {
  if (!Object.hasOwn(SOURCES, gameId)) throw Error(i18n.t("backend.characterCatalog.unsupportedGame"));
  const maxBytes = MAX_BYTES[gameId] || 4 * MB;
  const texts = await Promise.all(SOURCES[gameId].map(async url => {
    const response = await fetchFn(url, {
      signal: AbortSignal.timeout(12000)
    });
    if (!response.ok) throw Error(i18n.t("backend.characterCatalog.characterSourceReturnedHTTP", {
      status: response.status
    }));
    if (Number(response.headers.get('content-length')) > maxBytes) throw Error(i18n.t("backend.characterCatalog.characterSourceTooLarge"));
    const reader = response.body.getReader();
    const chunks = [];
    let size = 0;
    try {
      for (;;) {
        const {
          done,
          value
        } = await reader.read();
        if (done) break;
        size += value.byteLength;
        if (size > maxBytes) throw Error(i18n.t("backend.characterCatalog.characterSourceTooLarge"));
        chunks.push(Buffer.from(value));
      }
    } finally {
      await reader.cancel();
    }
    return Buffer.concat(chunks).toString('utf8');
  }));
  return parseSource(gameId, texts, now);
}
function mergeCharacters(base, records) {
  const defaults = [...(base.defaultCharacters || [])];
  const mappings = {
    ...base.manualMappings
  };
  const images = {
    ...base.characterImages
  };
  const pairs = [...(base.characterNameMap?.pairs || [])];
  for (const item of normalizeRecords(records)) {
    const alias = item.en && mappings[item.en.toLowerCase()];
    const pair = item.en && pairs.find(entry => String(entry.en || '').toLowerCase() === item.en.toLowerCase());
    // A saved list may still carry a name that has become an alias.
    const name = defaults.includes(item.name) ? item.name : alias?.displayName || pair?.zh || mappings[item.name.toLowerCase()]?.displayName || item.name;
    if (!safeName(name)) continue;
    if (!defaults.includes(name)) {
      const index = defaults.findIndex(value => CATEGORIES.has(value));
      defaults.splice(index < 0 ? defaults.length : index, 0, name);
    }
    if (item.image) images[name] = item.image;
    for (const key of [item.name, item.en, ...item.aliases].filter(Boolean)) {
      if (['__proto__', 'constructor', 'prototype'].includes(key.toLowerCase())) continue;
      if (!Object.hasOwn(mappings, key.toLowerCase())) mappings[key.toLowerCase()] = {
        displayName: name,
        canonicalEnName: item.en || name
      };
    }
    if (item.en && !pairs.some(entry => entry.zh === name)) pairs.push({
      zh: name,
      en: item.en,
      jasmName: item.en
    });
  }
  return {
    ...base,
    defaultCharacters: defaults,
    manualMappings: mappings,
    characterImages: images,
    characterNameMap: {
      ...base.characterNameMap,
      pairs
    }
  };
}
function createCharacterCatalogService({
  cacheDir,
  fetchFn = fetch,
  onUpdate = () => {},
  now = Date.now
}) {
  const loaded = new Map(),
    pending = new Map(),
    attempted = new Map();
  function read(gameId) {
    if (!Object.hasOwn(SOURCES, gameId)) return null;
    if (loaded.has(gameId)) return loaded.get(gameId);
    let cache = null;
    try {
      const parsed = readJsonFileSync(path.join(cacheDir, gameId + '.json'));
      if (parsed.gameId === gameId && Number.isFinite(parsed.checkedAt) && parsed.checkedAt <= now()) {
        cache = {
          ...parsed,
          records: normalizeRecords(parsed.records)
        };
      }
    } catch {/* Offline and first-run fallback uses the bundled text catalog. */}
    loaded.set(gameId, cache);
    return cache;
  }
  function refresh(gameId, force = false) {
    if (!Object.hasOwn(SOURCES, gameId)) return Promise.resolve({
      success: false,
      error: i18n.t("backend.characterCatalog.gameSourceUnavailable")
    });
    if (pending.has(gameId)) return pending.get(gameId);
    const cached = read(gameId);
    const missingImages = !!cached && cached.records.length > 0 && cached.records.every(item => !item.image);
    if (!force && ((cached && !missingImages && now() - cached.checkedAt < 86400000) || (attempted.has(gameId) && now() - attempted.get(gameId) < 3600000))) return Promise.resolve({
      success: true,
      updated: false
    });
    attempted.set(gameId, now());
    const request = (async () => {
      try {
        const records = await fetchCharacters(gameId, fetchFn);
        const next = {
          schemaVersion: 1,
          gameId,
          checkedAt: now(),
          records
        };
        const file = path.join(cacheDir, gameId + '.json');
        writeJsonFileSync(file, next);
        loaded.set(gameId, next);
        const changed = JSON.stringify(cached?.records) !== JSON.stringify(records);
        if (changed) onUpdate(gameId);
        return {
          success: true,
          updated: changed,
          count: records.length
        };
      } catch (error) {
        return {
          success: false,
          error: i18n.t("backend.characterCatalog.updateFailed", {
            reason: error.message
          })
        };
      } finally {
        pending.delete(gameId);
      }
    })();
    pending.set(gameId, request);
    return request;
  }
  return {
    refresh,
    merge: (gameId, base) => {
      const cache = read(gameId);
      return cache ? mergeCharacters(base, cache.records) : base;
    }
  };
}
module.exports = {
  missingGroups,
  SOURCES,
  RESOURCE_DIRS,
  imageUrl,
  normalizeRecords,
  parseSource,
  fetchCharacters,
  mergeCharacters,
  createCharacterCatalogService
};
