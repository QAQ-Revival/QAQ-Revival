import { t } from "../../../shared/i18n/index.mjs";

// A package can cover several kinds and outfits. All filters operate on
// the original Mod object so sorting, toggles and presets keep its identity.
const groups = [
  ["original", ["baseIllustration"]],
  ["skins", ["skinIllustration"]],
  ["illustration", ["illustration", "static"]],
  ["dynamic", ["dynamic"]],
  ["voice", ["voice"]],
  ["chibi", ["baseChibi", "skinChibi", "chibi"]],
  ["story", ["storyPortrait"]],
  ["portraits", ["avatar", "portrait"]],
  ["cg", ["cg", "background"]],
  ["music", ["music"]],
  ["sound", ["sound"]],
  ["effect", ["effect"]],
  ["battle", ["summon", "enemy", "battleObject"]],
  ["interface", ["namecard", "ui"]],
  ["other", ["other", "map", "video"]],
];
const order = ["all", ...groups.map(([id]) => id)];
const appearances = new Set(["original", "skins", "illustration", "dynamic", "chibi"]);
export const allContent = { type: "all", detail: "" };

export function contentGroups(mod) {
  const types = mod.arknightsScope?.contentTypes || [];
  const result = groups.filter(([, kinds]) => kinds.some(kind => types.includes(kind))).map(([id]) => id);
  return result.length ? result : ["other"];
}

export function hasOutfits(mod) {
  return contentGroups(mod).some(group => appearances.has(group));
}

function details(mod, type) {
  const scope = mod.arknightsScope || {};
  const ids = new Set();
  if ((type === "all" || appearances.has(type)) && hasOutfits(mod)) {
    for (const key of [...(scope.sectionIds || []), mod.appearanceSectionId]) {
      if (key && key !== "arknights:shared") ids.add(key);
    }
  }
  if (type === "voice" || type === "all") {
    for (const value of scope.languages || []) ids.add("lang:" + value);
    for (const key of scope.voiceSkins || []) ids.add(key);
  }
  for (const form of scope.forms || []) ids.add("form:" + form);
  return ids;
}

export function matchesContent(mod, { type, detail }) {
  if (type !== "all" && !contentGroups(mod).includes(type)) return false;
  if (!detail) return true;
  if (detail === "arknights:shared") return mod.appearanceSectionId === detail;
  return details(mod, type).has(detail);
}

export function detailName(id, sections) {
  if (id === "base") return t("arknights.preview.labels.original");
  if (id === "arknights:shared") return t("arknights.library.otherResources");
  if (id.startsWith("form:")) return t("arknights.preview.forms." + id.slice(5));
  if (id.startsWith("lang:")) {
    const language = id.slice(5);
    return t("arknights.preview.languages." + (["voice", "voice_cn", "voice_kr", "voice_en", "topolect"].includes(language) ? language : "voice_custom"));
  }
  const section = sections.find(entry => (entry.sectionId || entry.id) === id);
  return section?.nameZh || section?.name || section?.title;
}

export function contentSummary(mod, sections) {
  return [...details(mod, "all")].map(id => detailName(id, sections)).filter(Boolean).join(" · ");
}

export function previewOnly(mod) {
  return !!mod?.arknightsScope?.needsConversion && !mod.enabled && !mod.pendingEnabled;
}

export function conversionHint(mod) {
  return t(contentGroups(mod).includes("voice") ? "arknights.library.voicePreview" : "arknights.library.convert");
}

// What a part of an outfit is called: its role, and for the default look's artwork which elite
// stage it is the picture of.
const STAGES = { "1": "stageDefault", "1+": "stageElite1", "2": "stageElite2" };
export function partName(part) {
  if (!["illustration", "dynamic", "battle", "base"].includes(part.kind)) return "";
  const name = t(`arknights.library.parts.${part.kind}`);
  return STAGES[part.stage] ? t(`arknights.preview.labels.${STAGES[part.stage]}`) + " · " + name : name;
}

export function resourceParts(bundles, sections, conflicts = []) {
  const normalized = value => value.toLowerCase().replace(/[@#]/g, "_");
  const roles = ["illustration", "dynamic", "battle", "base"];
  return bundles.map(bundle => {
    const path = bundle.bundle || bundle.key;
    const skin = bundle.skin || "";
    const outfit = skin && sections.find(section => section.aliases?.some(alias => normalized(alias) === normalized(skin)));
    const form = { char_002_amiya: "caster", char_1001_amiya2: "warrior", char_1037_amiya3: "medic" }[skin];
    const group = !skin ? "" : outfit?.nameZh || outfit?.name || (form ? t(`arknights.preview.forms.${form}`) :
      /^char_\d+_[a-z0-9]+$/.test(skin) ? t("arknights.preview.labels.original") : skin);
    const name = partName(bundle) || bundle.resourceName || "";
    const conflict = bundle.enabled && conflicts.some(item => (!item.bundle || item.bundle === path) && bundle.targets?.includes(item.hash));
    return { ...bundle, group, name, conflict };
  }).sort((a, b) => a.group.localeCompare(b.group, undefined, { numeric: true }) ||
    roles.indexOf(a.kind) - roles.indexOf(b.kind) || a.key.localeCompare(b.key, "en", { numeric: true }));
}

// The list has one row and one switch per Mod. A mixed Mod appears in
// every matching filter but has only one home under "All".
export function groupContent(mods, type) {
  if (type !== "all") return { mods, headings: new Map() };
  const byType = new Map(order.map(id => [id, []]));
  for (const mod of mods) {
    const matches = contentGroups(mod);
    const primary = matches.includes("dynamic") ? "dynamic" : matches[0];
    byType.get(primary).push(mod);
  }
  const headings = new Map();
  const rows = [];
  for (const [id, members] of byType) {
    if (!members.length) continue;
    headings.set(members[0].path, { id, count: members.length });
    rows.push(...members);
  }
  return { mods: rows, headings };
}

export function contentMenu(mods, sections, selection) {
  const counts = new Map();
  for (const mod of mods) {
    for (const id of ["all", ...contentGroups(mod)]) counts.set(id, (counts.get(id) || 0) + 1);
  }
  const tabs = order.filter(id => id === "all" || counts.has(id)).map(id => ({ id, count: counts.get(id) || 0 }));
  const type = counts.has(selection.type) ? selection.type : "all";
  const options = new Map();
  for (const mod of mods) {
    if (type !== "all" && !contentGroups(mod).includes(type)) continue;
    for (const id of details(mod, type)) {
      const name = detailName(id, sections);
      if (name) options.set(id, { id, name });
    }
  }
  const shared = selection.detail === "arknights:shared" && mods.some(mod => mod.appearanceSectionId === selection.detail);
  if (shared) options.set(selection.detail, { id: selection.detail, name: detailName(selection.detail, sections) });
  const detail = options.has(selection.detail) ? selection.detail : "";
  return {
    type, detail, tabs, options: [...options.values()],
    key: JSON.stringify([type, detail]),
    matches: mod => matchesContent(mod, { type, detail }),
  };
}
