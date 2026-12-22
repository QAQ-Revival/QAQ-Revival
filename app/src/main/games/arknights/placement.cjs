"use strict";

// Where one version of one part is kept: category / item / part / version. Folder names are the
// game's own names, so that the library can be read and tidied in Explorer. A name is only chosen
// when its folder is made; after that the folder is found by what its versions hold.

const { groupResources, logicalKey, looseBinding, bundleOf } = require("./resource-groups.cjs");
const { imageStories, pictureTitle } = require("../../../shared/arknights-art.mjs");
const { CATEGORIES, SEPARATOR } = require("../../../shared/arknights-library.mjs");

const ROLE = { illustration: "立绘", battle: "战斗小人", base: "基建小人", dynamic: "动态立绘" };
const STAGE = { "1": "默认", "1+": "精一", "2": "精二" };
const LANGUAGE = { voice: "日语", voice_cn: "中文", voice_en: "英语", voice_kr: "韩语", voice_custom: "其他" };
const FORM = { char_002_amiya: "术师原皮", char_1001_amiya2: "近卫原皮", char_1037_amiya3: "医疗原皮" };
const RESERVED = /^(?:con|prn|aux|nul|com\d|lpt\d)(?:\.|$)/i;

const normalized = value => String(value || "").toLowerCase().replace(/[@#]/g, "_");
const stemOf = bundle => bundle.split("/").at(-1).replace(/\.ab$/, "").replace(/^\[[a-z]+\]/, "");

function safeName(name, fallback = "未命名") {
  const clean = String(name || "").normalize("NFC").replace(/[\\/:*?"<>|\x00-\x1f]/g, "_").replaceAll(SEPARATOR, "_")
    .replace(/\s+/g, " ").trim().slice(0, 90).trim().replace(/[. ]+$/, "").replace(/^\.+/, "");
  if (!clean) return fallback;
  return RESERVED.test(clean) || /^DISABLED?_/i.test(clean) ? "_" + clean : clean;
}

// The operator a bundle belongs to: `{ id, name }`, or null. `context` holds the names as plain
// data (names.cjs), so that a library can be filed off the main thread.
function operatorOf(bundle, context) {
  const own = /^(?:(?:chararts|skinpack|charpack|arts\/dynchars)\/|audio\/.*\/voice(?:_[a-z]+)?\/)(char_\d+_[a-z0-9]+)/.exec(bundle)?.[1];
  if (own) return { id: own, name: context.operators?.[own] || "" };
  if (!bundle.startsWith("avg/characters/")) return null;
  // The game's scripts say whose portrait it is; without them a portrait named after an operator shows that one.
  const told = context.index?.refs?.[bundle]?.operatorId;
  const named = /^(?:avg(?:new)?|char)_(\d+_[a-z0-9]+?)(?:_[a-z0-9]+)*$/.exec(stemOf(bundle))?.[1];
  for (const id of [told, named && "char_" + named]) if (id && context.operators?.[id]) return { id, name: context.operators[id] };
  return null;
}

function outfitName(skin, operator, context) {
  if (FORM[skin]) return FORM[skin];
  if (/^char_\d+_[a-z0-9]+$/.test(skin)) return "原皮";
  const section = (context.sections?.[operator] || []).find(entry => entry.aliases?.some(alias => normalized(alias) === normalized(skin)));
  return section?.nameZh || section?.name || skin.replace(/^char_\d+_[a-z0-9]+_/, "");
}

function storyTitle(context, bundle, picture) {
  const index = context.index;
  if (!index) return "";
  const images = index.albums?.[bundle];
  const counts = new Map();
  const add = id => { const title = index.stories?.[id]?.title; if (title) counts.set(title, (counts.get(title) || 0) + 1); };
  if (images) for (const ids of picture ? [imageStories(images, picture)] : Object.values(images)) ids.forEach(add);
  else (index.refs?.[bundle]?.storyIds || []).forEach(add);
  const [first, next] = [...counts].sort((a, b) => b[1] - a[1]);
  // Shared backgrounds are reused across stories; none of them names the picture.
  return first && (!next || first[1] >= next[1] * 2) ? first[0] : "";
}
const titled = (name, story) => story ? name + "（" + story + "）" : name;

function albumName(bundle, context) {
  const stem = stemOf(bundle);
  const story = storyTitle(context, bundle);
  const chapter = stem.match(/^avg_img_ep_(\d+)$/);
  if (chapter) return "章节标题图 · " + (Number(chapter[1]) + 1);
  const background = stem.match(/^avg_bkg_[a-z0-9]+?_(?:bg_)?([a-z0-9]+)_(\d+)$/);
  if (background) return titled("背景图集 " + background[1] + " · " + (Number(background[2]) + 1), story);
  const name = stem.replace(/^(?:avg_img|asp)_/, "");
  const [, kind, number, page] = name.match(/^(ac|rogue_|rl|)(\d+(?:p\d+|_\d+)*?)_(\d+)$/) || [];
  return titled(number ? { ac: "活动图集 ", rogue_: "集成战略图集 ", rl: "集成战略图集 ", "": "图集 " }[kind] + number.replace("_", "-") + " · " + (Number(page) + 1) : name, story);
}
// The game's own name of a thing that is one bundle, from its tables.
function listedName(bundle, context) {
  const names = context.index?.names, stem = stemOf(bundle), file = bundle.replace(/\.ab$/, "");
  if (!names) return "";
  if (bundle.startsWith("audio/")) return names.music?.[file] || names.bundles?.[bundle] || "";
  return names.namecards?.[stem] || names.themes?.[stem] || names.homeBackgrounds?.[stem] || names.bundles?.[bundle] ||
    names.tokens?.[stem] || names.enemies?.[stem] || "";
}

// `key` is a part as the switches know it (resource-groups.cjs), "?" and a name for resources the
// game's files could not be told for. Returns the category, the item with its stable id, and the
// part's folder, null where the item is one piece.
function place(key, context = {}, hint = "") {
  if (key.startsWith("?")) {
    if (hint && Object.values(context.operators || {}).includes(hint)) return { category: "operators", item: hint, itemId: "operator:" + hint, part: "未识别" };
    return { category: "other", item: safeName(key.slice(1)), itemId: key, part: null };
  }
  const bundle = bundleOf(key);
  const [, role, name] = key.split("::");
  const stem = stemOf(bundle);
  const operator = operatorOf(bundle, context);
  const owned = part => ({ category: "operators", item: safeName(operator.name || operator.id), itemId: "operator:" + (operator.name || operator.id), part: safeName(part) });
  if (bundle.startsWith("avg/characters/")) {
    const portrait = stem.match(/^((?:avg(?:new)?|char)_(?:npc_)?)(.+?)(?:_(\d+))?$/);
    const renewed = stem.startsWith("avgnew_") ? "（新版）" : stem.startsWith("char_") ? "（早期）" : "";
    const number = portrait?.[3] || "1";
    if (operator) {
      // The rest of the file's name tells an operator's other forms and seasonal portraits apart.
      const [, id = "", more = ""] = (portrait?.[2] || "").match(/^(\d+_[a-z0-9]+)_?(.*)$/) || [];
      const form = { "1001_amiya2": "近卫", "1037_amiya3": "医疗" }[id] || (id.startsWith(operator.id.slice(5)) ? id.slice(operator.id.length - 5) : "");
      return owned(["剧情立绘", form, more.replaceAll("_", " "), number].filter(Boolean).join(" ") + renewed);
    }
    const npc = stem.match(/^avg(?:new)?_npc_(\d+)(?:_(.+))?$/);
    if (npc) return { category: "npcs", item: "NPC " + npc[1], itemId: "npc:" + npc[1], part: safeName("立绘 " + (npc[2] || "1").replaceAll("_", " ") + renewed) };
    const person = portrait?.[2] || stem;
    // Some people of the story are only named where they are fought.
    const name = context.index?.names?.enemies?.["enemy_" + person] || person;
    return { category: "npcs", item: safeName(name), itemId: "npc:" + person, part: safeName("立绘 " + number + renewed) };
  }
  if (operator && bundle.startsWith("audio/")) {
    const language = LANGUAGE[bundle.match(/\/(voice(?:_[a-z]+)?)\//)?.[1]] || "其他";
    const rest = stem.slice(operator.id.length).replace(/^_/, "").replaceAll("_", " ");
    return owned("语音 · " + language + (rest ? "（" + rest + "）" : ""));
  }
  if (operator) {
    if (!role) return owned(bundle.startsWith("chararts/") ? "原皮 · 整套资源" : bundle.startsWith("skinpack/") ? "时装 · 整套资源" : stem);
    const staged = role === "illustration" && /^(char_\d+_[a-z0-9]+)_(1\+?|2)$/.exec(name);
    return owned(outfitName(staged ? staged[1] : name, operator.name, context) + " · " + ROLE[role] + (staged ? " · " + STAGE[staged[2]] : ""));
  }
  if (role === "picture") return { category: "albums", item: safeName(albumName(bundle, context)), itemId: bundle, part: safeName(pictureTitle(name)) };
  if (/^avg\/(?:imgs|bg)\//.test(bundle)) return { category: "albums", item: safeName(albumName(bundle, context)), itemId: bundle, part: "整个图集" };
  if (/^avg\/(?:images|backgrounds)\//.test(bundle)) {
    const number = stem.match(/^(\d+)_(?:i|mini|g)\d/)?.[1], rogue = stem.match(/^pic_rogue_(\d+)_/)?.[1];
    const series = number ? number + " · " : rogue ? "集成战略 " + rogue + " · " : "";
    return { category: "pictures", item: safeName(titled(series + pictureTitle(stem), storyTitle(context, bundle))), itemId: bundle, part: null };
  }
  const item = safeName(listedName(bundle, context) || stem);
  const category = bundle.startsWith("arts/ui/namecardskin/") ? "namecards" : bundle.startsWith("audio/") ? "audio" :
    /^(?:ui\/|arts\/(?:ui|charportraits|charavatars)\/|spritepack\/(?:ui_|char_))/.test(bundle) ? "interface" : "other";
  return { category, item, itemId: bundle, part: null };
}

// The game file a loose bundle stands for, from the folders it was packed in.
function rawKey(relative) {
  const file = relative.replaceAll("\\", "/").toLowerCase().replace(/\.(?:bundle|unity3d)$/, ".ab");
  const full = file.match(/(?:^|\/)((?:avg|arts|chararts|skinpack|charpack|npcpack|audio|ui|spritepack|activity|battle|refs|building|scenes)\/.+\.ab)$/)?.[1];
  if (full) return logicalKey(full);
  const voice = file.match(/(?:^|\/)(voice(?:_[a-z]+)?\/[^/]+\.ab)$/)?.[1];
  if (voice) return logicalKey("audio/sound_beta_2/" + voice);
  const name = file.split("/").at(-1);
  if (/^avg(?:new)?_(?:npc_)?\d+/.test(name) || /(?:^|\/)characters\/[^/]+$/.test(file)) return logicalKey("avg/characters/" + name);
  if (/^char_\d+_[a-z0-9]+_(?:[12]|[a-z0-9]+[#@_]\d+)\.ab$/.test(name)) return logicalKey("arts/dynchars/" + name);
  return "";
}

// What tells a version from the others of its part: what is left of the package's name once the
// words that say what it is for are gone. `known` are the names of the item and its part.
const KIND = "(?:动态|静态|剧情)?立绘(?:[＋+]小人)?|小人|剧情\\s*CG|剧情背景|召唤物|名片|主题|主页背景|音乐|音效|整合包|(?:中|日|英|韩)文语音|语音";
const KINDS = new RegExp("^(?:" + KIND + ")(?=$|[（(·\\s])");
function versionName(source, known = []) {
  let rest = String(source || "").replace(/^DISABLED?_/i, "").trim();
  const words = known.flatMap(name => [String(name || ""), ...String(name || "").split(/\s*[·（）()]\s*/)]).filter(word => word.length > 1 || /[^\d]/.test(word))
    .sort((a, b) => b.length - a.length);
  const notes = [];
  // Notes in brackets are what an author or an importer added.
  rest = rest.replace(/[（(]([^（）()]*)[）)]/g, (whole, note) => {
    if (/^\d+$/.test(note.trim())) return " ";
    for (const part of note.split("·")) if (part.trim() && !notes.includes(part.trim())) notes.push(part.trim());
    return " · ";
  });
  const kept = [];
  for (let token of rest.split(/\s*·\s*|\s{2,}/)) {
    token = token.trim();
    for (let changed = true; changed && token;) {
      changed = false;
      if (KINDS.test(token)) { token = token.replace(KINDS, "").trim(); changed = true; }
      for (const word of words) if (token === word) { token = ""; changed = true; }
    }
    if (!token || token === "PC" || /^(?:NPC\s*)?\d{1,4}(?:～\d+)?$/i.test(token) || /^(?:图集\s*\S+|集成战略\s*\d+|[a-z]+\d+_\d+)$/i.test(token) || /原皮$/.test(token) || /^avg(?:new)?_|^\d+[a-z]*_[a-z0-9_]+$|^npc_/i.test(token)) continue;
    if (!kept.includes(token)) kept.push(token);
  }
  // Marks an importer left say nothing about the version once something else does.
  const marks = notes.filter(note => !/^(?:本地导入|待转换|待支持)$/.test(note));
  const shown = [...kept, ...marks];
  return safeName(shown.join(" · ") || (notes.includes("本地导入") ? "本地导入" : ""), "");
}

// The resources of one package by part. `entries` are the package's files (files.walk), `bindings`
// what each stands for. Raw bundles are parts by the file they replace.
function partition(entries, bindings, { bundles, loadable }) {
  const bound = [], raw = [], loose = [], others = [];
  for (const file of entries) {
    const binding = bindings.get(file.path.toLowerCase());
    if (binding) bound.push({ ...binding, file });
    else if (bundles.has(file.ext)) raw.push(file);
    else if (loadable.has(file.ext)) {
      const inferred = looseBinding(file.name);
      if (inferred) bound.push({ ...inferred, file, inferred: true });
      else loose.push(file);
    } else others.push(file);
  }
  // A resource nothing is known about may belong to any of the parts: such a package stays in one piece.
  if (loose.length) return { parts: [{ key: "", kind: "unknown", resources: [...bound, ...loose.map(file => ({ file }))] }], raw, others };
  const parts = groupResources(bound).map(({ key, bundle, kind, resources }) => ({ key, bundle, kind, resources }));
  return { parts, raw, others };
}

// The file names of the thing a part is of. An importer often left one in the package's name.
function internalNames(key) {
  const stem = stemOf(key.split("::", 1)[0]);
  return [stem, stem.replace(/^(?:avg_img|asp|avg(?:new)?|pic)_/, ""), key.split("::")[2]].filter(Boolean);
}

module.exports = { internalNames, CATEGORIES, safeName, place, operatorOf, rawKey, versionName, partition };
