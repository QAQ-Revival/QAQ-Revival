"use strict";

// A choice belongs to one Mod. Old choices identify a whole logical bundle.
// Fine choices add an outfit and a role, never a filename, caption or Unity PathID.
const OUTFIT = /^char_\d+_[a-z0-9]+(?:_[a-z0-9]+#\d+)?$/;
const ROLES = new Set(["illustration", "battle", "base", "dynamic"]);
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
  if (parts.length !== 3 || !ROLES.has(parts[1]) || !OUTFIT.test(parts[2])) return "";
  return [bundle, parts[1], parts[2]].join("::");
}
function bundleOf(key) {
  return selectionKey(key).split("::", 1)[0];
}

// The worker names bound Spine pages after their skeleton. Front and back
// remain one battle model. Only the bound target is authoritative here.
function identify(entry, character, isSkin) {
  const target = String(entry.target || entry.resource || "").toLowerCase().replaceAll("@", "#");
  const stem = target.replace(/\.(?:png|skel|atlas|json)$/, "")
    .replace(/__binding_[a-f0-9]{12}$/, "").replace(/\[alpha\]$/, "")
    .replace(/__(?:page|atlas)\d+$/, "");
  let kind, name;
  const model = /^(front|back|build)_(.+)$/.exec(stem);
  if (model) {
    kind = model[1] === "build" ? "base" : "battle";
    name = model[2];
  } else if (/^(?:sp_)?illust_/.test(stem)) {
    kind = "illustration";
    name = stem.replace(/^(?:sp_)?illust_/, "");
  } else if (stem.startsWith(character + "__texture_") && target.endsWith(".png") &&
      (target.includes("[alpha]") || /_spb?$/.test(stem))) {
    // Separate illustration masks (including the cropped variant) were
    // exported as material textures. A shared atlas cannot be split by name.
    kind = "illustration";
    name = stem.slice((character + "__texture_").length);
  } else return null;
  if (kind === "illustration") name = name.replace(/_spb?$/, "").replace(/(\d)[b+]$/, "$1");
  if (!isSkin) name = name.replace(/_[12]$/, "");
  if (!OUTFIT.test(name) || (isSkin ? !name.startsWith(character + "_") : name !== character)) return null;
  if (entry.appearanceAliases?.length) {
    const aliases = new Set(entry.appearanceAliases.map(value => value.toLowerCase().replaceAll("@", "#")));
    if (aliases.size !== 1 || !aliases.has(name)) return null;
  }
  return { kind, skin: name };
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
        const key = [bundle, unit.kind, unit.skin].join("::");
        if (!groups.has(key)) groups.set(key, { key, bundle, ...unit, resources: [] });
        groups.get(key).resources.push(entry);
      }
    }
    if (groups.size) result.push(...groups.values());
    else result.push({ key: bundle, bundle, kind: "bundle", skin: "", resources: entries });
  }
  return result;
}

module.exports = { logicalKey, selectionKey, bundleOf, groupResources };
