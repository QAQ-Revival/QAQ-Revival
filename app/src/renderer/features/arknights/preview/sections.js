import { t } from "../../../../shared/i18n/index.mjs";
import { cardPart, cardParts, compareArt, compareThemeArt, homeThemeId, textureName } from "../../../../shared/arknights-art.mjs";

// The order a Mod's contents are listed in: the pictures that identify it first, effect textures last.
const ORDER = ["dynamic", "illustration", "chibi", "storyPortrait", "enemy", "summon", "other", "effect"];
const rank = item => ORDER.includes(item.category) ? ORDER.indexOf(item.category) : ORDER.indexOf("other");

// One list per kind of content; then each bundle's own textures and text, as the bundle holds them.
export function sections(items) {
  items = [...items].sort((a, b) => rank(a) - rank(b));
  const groups = [
    { id: "models", items: items.filter(item => item.kind === "spine") },
    { id: "portraits", items: items.filter(item => item.kind === "portrait") },
    // Sprites are the pictures a bundle shows; its textures stay with the bundle's objects.
    { id: "images", items: items.filter(item => item.kind === "image" && (!item.bundleObject || item.type === "Sprite")) },
    { id: "audio", items: items.filter(item => item.kind === "audio") },
    { id: "text", items: items.filter(item => item.kind === "text" && !item.bundleObject) }
  ].map(group => ({ ...group, label: t(`arknights.preview.sections.${group.id}`) }));
  const bundles = new Map();
  for (const item of items) {
    if (!item.bundleObject || item.type === "Sprite" || item.type === "AudioClip") continue;
    if (!bundles.has(item.source)) bundles.set(item.source, []);
    bundles.get(item.source).push(item);
  }
  for (const [source, entries] of bundles) groups.push({ id: "bundle:" + source, label: t("arknights.preview.sections.bundle", { name: source.split("/").at(-1) }), items: entries });
  return groups.filter(group => group.items.length);
}

// Game music comes as an intro clip and a loop clip of the same name; they play one after the other.
export function musicPair(item, items) {
  if (item?.kind !== "audio") return null;
  const stem = name => String(name).replace(/\.(?:wav|ogg|mp3|m4a)$/i, "").match(/^(.*)_(intro|loop)$/i);
  const own = stem(item.name);
  if (!own) return null;
  const find = part => part === own[2].toLowerCase() ? item : items.find(entry => entry.kind === "audio" && stem(entry.name)?.[1] === own[1] && stem(entry.name)[2].toLowerCase() === part);
  const intro = find("intro"), loop = find("loop");
  return intro && loop ? { intro, loop } : null;
}

// Voice lines are numbered CN_001 in every language's bundle; the number is the line, not the language.
export const voiceNumber = name => name.replace(/^CN_(\d+)(?:\.(?:wav|ogg|mp3|m4a))?$/i, "#$1");

const label = key => t(`arknights.preview.labels.${key}`);
// Elite stages in their order; object keys would put "2" before "1+".
const STAGES = [["1", "stageDefault"], ["1+", "stageElite1"], ["2", "stageElite2"]];
const stageRank = item => { const at = STAGES.findIndex(([stage]) => stage === item.stage); return at < 0 ? STAGES.length : at; };
// Names compared the way people count: CN_2 before CN_10.
const byName = (a, b) => String(a.name).localeCompare(String(b.name), undefined, { numeric: true });
// What one item is within its outfit, in the order an outfit's row lists them: art before chibis.
const LEAVES = [
  ["illustration", item => item.kind === "image" && item.category === "illustration" && !item.special],
  ["specialIllustration", item => item.kind === "image" && item.category === "illustration" && item.special],
  ["dynamic", item => item.kind === "spine" && item.role === "dynamic" && !item.special],
  ["specialDynamic", item => item.kind === "spine" && item.role === "dynamic" && item.special],
  ["entrance", item => item.kind === "spine" && item.role === "entrance"],
  ["dynamicPortrait", item => item.kind === "spine" && item.role === "portrait"],
  ["battle", item => item.kind === "spine" && item.role === "battle"],
  ["front", item => item.kind === "spine" && item.role === "front"],
  ["back", item => item.kind === "spine" && item.role === "back"],
  ["build", item => item.kind === "spine" && item.role === "build"]
];
const leafKind = item => LEAVES.find(([, test]) => test(item))?.[0] || null;
const isVoice = item => item.title || /(?:^|\/)voice[^/]*\//i.test(item.bundle || item.source || "");
function voiceTabs(items, prefix) {
  // Base and skin-specific recordings may use identical clip names and
  // languages. Keep each source together; loose clips share their folder.
  const packs = new Map();
  for (const item of items) {
    const source = (item.bundle || item.source || "").toLowerCase();
    const key = source.endsWith(".ab") ? source : source.slice(0, source.lastIndexOf("/") + 1);
    if (!packs.has(key)) packs.set(key, []);
    packs.get(key).push(item);
  }
  const tabs = [];
  for (const [key, lines] of packs) {
    const { form, skin } = lines[0];
    const folder = key.match(/(?:^|\/)(voice[^/]*)\//)?.[1] || "voice";
    const language = key.includes("topolect") ? "topolect" : ["voice", "voice_cn", "voice_en", "voice_kr"].includes(folder) ? folder : "voice_custom";
    const name = [form && t(`arknights.preview.forms.${form}`), t(`arknights.preview.languages.${language}`)].filter(Boolean).join(" ");
    const title = skin ? `${name} · ${skin}` : name;
    tabs.push(group(`${prefix}voice:${key}`, title, lines.map(item => leaf(item, item.title || voiceNumber(item.name)))));
  }
  // Unknown skins and custom languages have no catalogue label to distinguish
  // them. Use the bundle name only when the short labels would actually clash.
  const labels = new Set();
  for (const tab of tabs) {
    if (labels.has(tab.label)) {
      const source = tab.children[0].item.bundle || tab.children[0].item.source;
      tab.label += ` · ${source.split("/").at(-1).replace(/\.ab$/i, "")}`;
    }
    labels.add(tab.label);
  }
  return tabs;
}
// Groups of their own outside the outfits, in this order.
const OTHERS = [
  ["story", item => item.kind === "portrait" || (item.kind === "image" && item.category === "storyPortrait")],
  ["cg", item => item.kind === "image" && item.category === "cg"],
  ["background", item => item.kind === "image" && item.category === "background"],
  ["voice", item => item.kind === "audio" && isVoice(item)],
  ["music", item => item.kind === "audio" && !isVoice(item) && /^m_/i.test(item.name)],
  ["sound", item => item.kind === "audio" && !isVoice(item) && !/^m_/i.test(item.name)],
  ["models", item => item.kind === "spine"],
  ["images", item => item.kind === "image"],
  ["text", item => item.kind === "text"]
];

const leaf = (item, text) => ({ id: item.id, label: text, item });
const group = (id, text, children) => ({ id, label: text, children });
// Labels within one row are told apart by how their names end: what follows the part all of them
// share, from the separator before it (…_summer#1 and …_summer#1b become "#1" and "#1b").
function distinct(nodes) {
  const counts = new Map();
  for (const node of nodes) counts.set(node.label, (counts.get(node.label) || 0) + 1);
  const stem = node => node.item.name.replace(/\.png$/i, "");
  return nodes.map(node => {
    if (counts.get(node.label) < 2 || !node.item) return node;
    const names = nodes.filter(other => other.label === node.label && other.item).map(stem);
    let shared = 0;
    while (names.every(name => name[shared] === names[0][shared]) && shared < names[0].length) shared++;
    const cut = Math.max(...["#", "_", "$", "@"].map(mark => names[0].lastIndexOf(mark, shared - 1)));
    return { ...node, label: `${node.label} · ${stem(node).slice(Math.max(0, cut))}` };
  });
}
// One outfit in one row: art first (the original outfit's illustrations by elite stage, "立绘 · 精一"),
// then dynamic art, then chibis.
function outfitNode(id, text, items) {
  const leaves = LEAVES.flatMap(([kind]) => items.filter(item => leafKind(item) === kind).sort((a, b) => stageRank(a) - stageRank(b) || byName(a, b)).map(item => {
    const stage = kind === "illustration" && STAGES.find(([value]) => value === item.stage);
    return leaf(item, stage ? `${label(kind)} · ${label(stage[1])}` : label(kind));
  }));
  return group(id, text, distinct(leaves));
}
function othersNodes(items, prefix) {
  const nodes = [];
  const theme = item => item.kind === "image" && homeThemeId(item.bundle);
  const art = items.filter(theme).sort(compareThemeArt);
  if (art.length) {
    items = items.filter(item => !theme(item));
    for (const kind of ["themePreview", "themeIcon", "themeAssets"]) {
      const photos = art.filter(item => (["themePreview", "themeIcon"].includes(item.category) ? item.category : "themeAssets") === kind);
      if (photos.length) nodes.push(group(prefix + kind, t("arknights.preview.tabs." + kind),
        photos.map(item => ({ ...leaf(item, textureName(item.name)), picture: true }))));
    }
  }
  const cards = items.filter(cardPart);
  if (cards.length) {
    items = items.filter(item => !cardPart(item));
    for (const part of cardParts) {
      const images = cards.filter(item => cardPart(item) === part).sort(compareArt);
      if (!images.length) continue;
      nodes.push(group(prefix + part, t("arknights.preview.tabs." + part),
        images.map((item, i) => leaf(item, String(i + 1)))));
    }
  }
  for (const [kind, test] of OTHERS) {
    const matched = items.filter(test).sort(byName);
    items = items.filter(item => !matched.includes(item));
    if (!matched.length) continue;
    if (kind === "voice") {
      nodes.push(...voiceTabs(matched, prefix));
      continue;
    }
    const entries = matched.map(item => {
      const title = item.title || item.name;
      if (kind === "models" && item.role === "battle") return leaf(item, label("battle"));
      if (kind === "story") return leaf(item, title.replace(/\.png$/i, "").replace(/^avg_npc_(\d+)(?:_(\d+))?$/i, (_, id, variant) => variant ? `NPC ${id} · ${variant}` : `NPC ${id}`));
      if (kind === "cg" || kind === "background") return leaf(item, title.replace(/\.png$/i, ""));
      return leaf(item, title);
    });
    nodes.push(group(prefix + kind, t(`arknights.preview.tabs.${kind}`), distinct(entries)));
  }
  return nodes;
}
function outfitsAndOthers(items, prefix, original = label("original")) {
  const outfits = new Map();
  const rest = [];
  for (const item of items) {
    const kind = leafKind(item);
    const outfit = item.base ? "" : item.skin;
    if (kind && (item.base || item.skin) && !(item.bundleObject && item.type !== "Sprite")) {
      if (!outfits.has(outfit)) outfits.set(outfit, []);
      outfits.get(outfit).push(item);
    } else rest.push(item);
  }
  const keys = [...outfits.keys()].sort((a, b) => (a === "" ? -1 : b === "" ? 1 : 0));
  return [...keys.map(key => outfitNode(`${prefix}outfit:${key}`, key || original, outfits.get(key))), ...othersNodes(rest, prefix)];
}
// Everything a source holds as rows of tabs: the operator's forms (Amiya) when it has more than one, its
// outfits, then story portraits, voices by language, music, sounds and other pictures. Models and
// pictures without an outfit (a Mod of another kind, a bundle opened on its own) are grouped by kind.
// `raw` adds each bundle's own textures and text for the large window.
export function buildTree(items, { raw = false, chapter } = {}) {
  const shown = items.filter(item => !item.bundleObject || item.type === "Sprite" || item.kind === "audio");
  // The caller has already restricted this to one logical AB in one Mod.
  // The full album is an explicit preview option, never a new switch.
  if (chapter) {
    const images = shown.filter(item => item.kind === "image").sort(compareArt);
    const local = images.filter(chapter);
    const album = (id, pictures) => group(id, t("arknights.preview.tabs." + id, { count: pictures.length }),
      pictures.map(item => ({ ...leaf(item, textureName(item.name)), picture: true })));
    if (images.length && images.length === shown.length && !items.some(item => item.bundleObject)) {
      const tabs = local.length ? [album("chapter", local)] : [];
      if (local.length < images.length) tabs.push(album("album", images));
      return group("root", "", tabs);
    }
    items = items.filter(chapter);
    return buildTree(items, { raw });
  }
  const forms = [...new Set(shown.map(item => item.form).filter(Boolean))];
  const FORMS = ["caster", "warrior", "medic"];
  forms.sort((a, b) => (FORMS.indexOf(a) + 99) % 99 - (FORMS.indexOf(b) + 99) % 99);
  let nodes;
  if (forms.length > 1) {
    const unformed = shown.filter(item => !item.form);
    nodes = [...forms.map(form => group(`form:${form}`, t(`arknights.preview.forms.${form}`), outfitsAndOthers(shown.filter(item => item.form === form), `form:${form}/`))), ...othersNodes(unformed, "")];
  } else nodes = outfitsAndOthers(shown, "", forms.length ? t(`arknights.preview.forms.${forms[0]}`) : undefined);
  if (raw) {
    const bundles = sections(items).filter(section => section.id.startsWith("bundle:"));
    // One tab at the end; inside, one per bundle, named by its folder when two share a file name.
    const name = entry => entry.id.slice("bundle:".length).replace(/^game:/, "");
    const base = entry => name(entry).split("/").at(-1);
    const shared = base => bundles.filter(entry => base === name(entry).split("/").at(-1)).length > 1;
    if (bundles.length) nodes.push(group("raw", t("arknights.preview.tabs.raw"), bundles.map(entry => group(entry.id, shared(base(entry)) ? name(entry).split("/").slice(-2).join("/") : base(entry), entry.items.map(item => leaf(item, item.name))))));
  }
  return group("root", "", nodes);
}

export function initialPath(tree, itemId) {
  if (!tree || !itemId) return [];
  function find(node) {
    if (node.item?.id === itemId) return [];
    for (const child of node.children || []) {
      const trail = find(child);
      if (trail) return [child.id, ...trail];
    }
    return null;
  }
  return find(tree) || [];
}

// The node at each level a selection path leads to; a missing or stale step takes the first child.
export function resolvePath(tree, path) {
  const rows = [];
  let node = tree;
  for (let depth = 0; node.children; depth++) {
    const children = node.children.filter(child => child.item || child.children.length);
    if (!children.length) break;
    const chosen = children.find(child => child.id === path[depth]) || children[0];
    rows.push({ options: children, chosen });
    node = chosen;
  }
  return { rows, item: node.item || null };
}
// Every item in the order its tabs are laid out, for preparing them ahead.
export function treeItems(node) {
  return node.item ? [node.item] : (node.children || []).flatMap(treeItems);
}

// A group is marked if any contained bundle is replaced. Two different
// bundles with one Mod each are not a conflict.
export function itemReplacements(item, replacements) {
  if (!item || !replacements) return undefined;
  // An empty per-item list explicitly leaves this skin/role untouched.
  return replacements[item.id] ?? replacements[(item.source || "").toLowerCase()];
}

export function replacementConflict(mods) {
  return mods?.length > 1 && mods.some(mod => mod.conflict !== false);
}

export function replacementStatus(node, replacements) {
  if (!replacements) return null;
  if (node.item) {
    const mods = itemReplacements(node.item, replacements);
    return replacementConflict(mods) ? "conflict" : mods?.length ? "modded" : null;
  }
  let status = null;
  for (const child of node.children) {
    const mark = replacementStatus(child, replacements);
    if (mark === "conflict") return mark;
    if (mark) status = mark;
  }
  return status;
}
