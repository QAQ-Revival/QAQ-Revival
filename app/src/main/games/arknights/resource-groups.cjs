"use strict";

// A choice belongs to one Mod. Old choices identify a whole logical bundle.
// Fine choices add an outfit and a role, never a filename, caption or Unity PathID.
const OUTFIT = /^char_\d+_[a-z0-9]+(?:_[a-z0-9]+#\d+)?$/;
// The default look has one picture per elite stage (_1 default, _1+ elite 1, _2 elite 2). Each
// is a choice of its own; a key without a stage is the older spelling for all of them.
const STAGED = /^(char_\d+_[a-z0-9]+)_(1\+?|2)$/;
const ROLES = new Set(["illustration", "battle", "base", "dynamic"]);
// An album is one bundle with many story pictures. Each picture is a choice of its own, named by
// its texture; a picture that has a bundle to itself is that bundle.
const ALBUM = /^avg\/(?:imgs|bg)\/[^/]+\.ab$/;
const PICTURE = /^[^:/\\\x00-\x1f]{1,200}$/;
const { textureName } = require("../../../shared/arknights-art.mjs");
function logicalKey(bundle) {
  if (typeof bundle !== "string" || /[:\x00-\x1f]/.test(bundle)) return "";
  const key = bundle.replaceAll("\\", "/").toLowerCase();
  if (!key.endsWith(".ab") || key.split("/").some(part => !part || /[. ]$/.test(part))) return "";
  return key.replace(/\.[0-9a-f]{6}(?=\.ab$)/, "");
}

function selectionKey(value) {
  if (typeof value !== "string") return "";
  const parts = value.toLowerCase().split("::");
  const bundle = logicalKey(parts[0]);
  if (!bundle || parts.length === 1) return bundle;
  if (parts.length === 3 && parts[1] === "picture") return ALBUM.test(bundle) && PICTURE.test(parts[2]) ? parts.join("::").replace(parts[0], bundle) : "";
  if (parts.length !== 3 || !ROLES.has(parts[1]) || !(OUTFIT.test(parts[2]) || (parts[1] === "illustration" && STAGED.test(parts[2])))) return "";
  return [bundle, parts[1], parts[2]].join("::");
}
function bundleOf(key) {
  return selectionKey(key).split("::", 1)[0];
}
// The key that stood for every stage of the default look's artwork before the stages had keys
// of their own, or "" for any other key.
function mergedKey(key) {
  const parts = selectionKey(key).split("::");
  const staged = parts[1] === "illustration" && STAGED.exec(parts[2] || "");
  return staged ? [parts[0], parts[1], staged[1]].join("::") : "";
}

// The PC loader treats #, @ and _ as equivalent in outfit numbers.
function outfitName(target) {
  return target.toLowerCase().replaceAll("@", "#")
    .replace(/(char_\d+_[a-z0-9]+_[a-z0-9]+)_(\d+)(?=b?(?:[._\[]|$))/, "$1#$2");
}

// The picture of an album a texture belongs to. Its mask is part of the same picture.
function pictureName(target) {
  return textureName(target).replace(/(?:\[alph[ae]\]|_alpha)$/, "");
}

// Older loose M4A folders have the same exported names as converted copies
// but no manifest. Infer a selection route only for recognizable resources,
// without changing their filenames or the loader's binding rules.
function looseBinding(target) {
  if (typeof target !== "string" || !/\.(?:png|skel|atlas|json)$/i.test(target)) return null;
  const name = outfitName(target);
  const dynamic = /^(?:sp_|entry_)?dyn_(?:illust|portrait|entrance)_(char_\d+_[a-z0-9]+_(?:[12]|[a-z0-9]+#\d+))(?:_start)?(?:__(?:page|atlas)\d+)?(?:\[alph[ae]\]|_alpha)?\./.exec(name);
  if (dynamic) return { bundle: "arts/dynchars/" + dynamic[1] + ".ab", target };
  const match = /^(?:(?:sp_)?illust_|front_|back_|build_)?(char_\d+_[a-z0-9]+)(?=_|\.|\[)/.exec(name);
  if (!match) return null;
  const character = match[1];
  const skin = /_[a-z0-9]+#\d+/.test(name) && !name.startsWith(character + "__texture_atlas#");
  if (!identify({ target }, character, skin)) return null;
  return { bundle: (skin ? "skinpack/" : "chararts/") + character + ".ab", target };
}

// Front and back remain one battle model. A real binding always overrides
// the loose naming convention, including reused models in reserve operators.
function identify(entry, character, isSkin) {
  const target = outfitName(String(entry.target || entry.resource || ""))
    .replace(/(?:\[alphe\]|_alpha)(?=\.png$)/, "[alpha]");
  const stem = target.replace(/\.(?:png|skel|atlas|json)$/, "")
    .replace(/__binding_[a-f0-9]{12}$/, "").replace(/\[alpha\]$/, "")
    .replace(/(?:__atlas\d+)?__page\d+$|__atlas\d+$/, "");
  let kind, name;
  const model = /^(front|back|build)_(.+)$/.exec(stem);
  const owner = entry.appearanceAliases?.length === 1 && entry.appearanceAliases[0].toLowerCase().replaceAll("@", "#");
  if (owner && stem.startsWith(character + "__texture_") && target.endsWith(".png") &&
      (isSkin ? owner.startsWith(character + "_") && OUTFIT.test(owner) : STAGED.exec(owner)?.[1] === character)) {
    // The original prefab owns this sheet, even if the filename only
    // identifies the material. Never use another operator's alias.
    kind = "illustration";
    name = owner;
  } else if (model) {
    kind = model[1] === "build" ? "base" : "battle";
    name = model[2];
  } else if (/^(?:sp_)?illust_/.test(stem) || /^char_\d+_[a-z0-9]+_(?:[12]\+?|[a-z0-9]+#\d+)b?$/.test(stem)) {
    kind = "illustration";
    name = stem.replace(/^(?:sp_)?illust_/, "");
  } else if (stem.startsWith(character + "__texture_") && target.endsWith(".png") &&
      (target.includes("[alpha]") || /_spb?$/.test(stem))) {
    // Separate illustration masks (including the cropped variant) were
    // exported as material textures. A shared atlas cannot be split by name.
    kind = "illustration";
    name = stem.slice((character + "__texture_").length);
  } else if (!isSkin && stem === character && /\.(skel|atlas|png|json)$/.test(target)) {
    // Single-facing operators can use the bare name for their Spine skeleton.
    kind = "battle";
    name = character;
  } else if (!isSkin && /^char_1028_texas2__texture_atlas#0a?$/.test(stem) && character === "char_1028_texas2") {
    // Pre-metadata conversions of these two E2 pages have no owner recorded.
    kind = "illustration";
    name = character + "_2";
  } else return null;
  // The cropped copy of a picture (…_2b, …#8b) is that picture again.
  if (kind === "illustration") name = name.replace(/_spb?$/, "").replace(/(\d\+?)b$/, "$1");
  let stage = "";
  const staged = !isSkin && /^(.+)_(1\+?|2)$/.exec(name);
  if (staged) {
    name = staged[1];
    if (kind === "illustration") stage = staged[2];
  }
  if (model && !isSkin && /^char_\d+_[a-z0-9]+$/.test(name)) name = character;
  if (!OUTFIT.test(name) || (isSkin ? !name.startsWith(character + "_") : name !== character)) return null;
  if (entry.appearanceAliases?.length) {
    const aliases = new Set(entry.appearanceAliases.map(value => value.toLowerCase().replaceAll("@", "#")));
    if (aliases.size !== 1 || !(aliases.has(name) || (stage && aliases.has(name + "_" + stage)))) return null;
  }
  return { kind, skin: name, stage };
}

function groupResources(resources) {
  const byBundle = new Map();
  for (const item of resources) {
    const bundle = logicalKey(item.bundle);
    if (!byBundle.has(bundle)) byBundle.set(bundle, []);
    byBundle.get(bundle).push(item);
  }
  const result = [];
  for (const [bundle, entries] of byBundle) {
    const dynamic = /^arts\/dynchars\/(char_\d+_[a-z0-9]+(?:_[a-z0-9]+[#@]\d+)?)(?:_[12])?\.ab$/.exec(bundle);
    if (dynamic) {
      // Material/effect names can refer to unrelated outfits. The owning
      // dynamic prefab, including all its textures, moves as a single unit.
      const skin = dynamic[1].replace("@", "#");
      result.push({ key: bundle + "::dynamic::" + skin, bundle, kind: "dynamic", skin, resources: entries });
      continue;
    }
    if (ALBUM.test(bundle)) {
      const pictures = new Map();
      for (const entry of entries) {
        const name = pictureName(String(entry.target || entry.resource || ""));
        if (!PICTURE.test(name)) { pictures.clear(); break; }
        const key = bundle + "::picture::" + name;
        if (!pictures.has(key)) pictures.set(key, { key, bundle, kind: "picture", skin: "", picture: name, resources: [] });
        pictures.get(key).resources.push(entry);
      }
      if (pictures.size) { result.push(...pictures.values()); continue; }
    }
    const pack = /^(skinpack|chararts)\/(char_\d+_[a-z0-9]+)\.ab$/.exec(bundle);
    const groups = new Map();
    if (pack) {
      for (const entry of entries) {
        const unit = identify(entry, pack[2], pack[1] === "skinpack");
        if (!unit) {
          // Never strand a mask or an unidentified dependency. An ambiguous
          // source retains the whole-bundle control until it can be resolved.
          groups.clear();
          break;
        }
        const key = [bundle, unit.kind, unit.stage ? unit.skin + "_" + unit.stage : unit.skin].join("::");
        if (!groups.has(key)) groups.set(key, { key, bundle, ...unit, resources: [] });
        groups.get(key).resources.push(entry);
      }
    }
    if (groups.size) result.push(...groups.values());
    else result.push({ key: bundle, bundle, kind: "bundle", skin: "", resources: entries });
  }
  return result;
}

module.exports = { ALBUM, pictureName, logicalKey, selectionKey, bundleOf, mergedKey, groupResources, looseBinding };
