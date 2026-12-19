"use strict";

// How Mod configuration files reach texture files, and which of those textures only ever reach a normal texture
// slot. 3DMigoto-style files (.ini, and EFMR's .efvk) declare [ResourceX] filename = ..., then bind the resource by
// name; EFF packages list replacements as [Texture...] dds = .... A texture may be rewritten only when every use of
// every resource that loads it is a plain sampled slot; anything else, or anything unrecognised, rules it out.
const path = require("node:path");

const IMAGE = /\.(dds|png|jpe?g)$/i;
// Resource keys that only name the file and its plain kind. Any other key pins format, size or layout.
const PLAIN_KEYS = new Set(["filename", "type"]);
const PLAIN_TYPES = new Set(["", "texture2d"]);
// Shared material slots of the common shader frameworks: sampled like the game's own textures.
const SAMPLED_SLOTS = /^resource\\(rabbitfx|gimi|zzmi|srmi|wwmi|efmi|himi)\\(diffuse|lightmap|normalmap|materialmap|glowmap|fxmap|specialmap)$/;
// EFMR's native material roles that the game's own shaders sample. Cutout, rain and other masks are not among them.
const MATERIAL_SLOTS = /^material\.(diffuse|normal|lightmap|materialmap|glow|fx|special)$/;
// Names that usually mean data read per pixel rather than a picture.
const DATA_NAME = /palette|lut|ramp|mask|cutout|discard|shape_?key|morph|blend_?shape|weight|position|preset|lookup|noise|font|flow|vector|curve|offset|(^|[_\-. ])(id|uv|data|index)([_\-. ]|$)/i;
const OPERATORS = /^(ref|reference|unless_null|copy|copy_desc|stereo2mono|resolve_msaa|set_viewport|no_view_cache|raw|vb|ib)\b\s*/i;
const SLOT = /^(?:pre\s+|post\s+)?(ps|vs|cs|gs|hs|ds)-(t|u|cb)\d+$/;

function stripBom(text) {
  return text.charCodeAt(0) === 0xfeff ? text.slice(1) : text;
}

// One configuration file: its namespace, resources, and every line that names a resource.
function parseConfig(text, file) {
  const lines = stripBom(String(text)).split(/\r?\n/);
  const parsed = { file, namespace: "", resources: [], textures: [], uses: [] };
  let section = null, sectionName = "";
  const sections = [];
  for (const raw of lines) {
    const line = raw.trim();
    if (!line || line.startsWith(";")) continue;
    const head = /^\[([^\]]+)\]/.exec(line);
    if (head) {
      sectionName = head[1].trim();
      section = { name: sectionName, lower: sectionName.toLowerCase(), keys: new Map(), lines: [] };
      sections.push(section);
      continue;
    }
    const pair = /^([^=]+?)\s*=\s*(.*)$/.exec(line);
    if (!pair) continue;
    const key = pair[1].trim().toLowerCase(), value = pair[2].trim();
    if (!section) {
      if (key === "namespace") parsed.namespace = value;
      continue;
    }
    if (!section.keys.has(key)) section.keys.set(key, value);
    section.lines.push({ key, value });
  }
  for (const item of sections) {
    if (item.lower.startsWith("resource") && IMAGE.test(item.keys.get("filename") || "")) {
      const extraKeys = [...item.keys.keys()].filter(key => !PLAIN_KEYS.has(key));
      const type = String(item.keys.get("type") || "").toLowerCase();
      parsed.resources.push({
        name: item.lower,
        filename: item.keys.get("filename"),
        pinned: extraKeys.length > 0 || !PLAIN_TYPES.has(type)
      });
      continue;
    }
    // EFF packages: [Texture...] sections name a DDS that replaces a game texture.
    if (item.lower.startsWith("texture") && IMAGE.test(item.keys.get("dds") || "")) {
      parsed.textures.push({ filename: item.keys.get("dds") });
    }
    // Draws in an override use the game's own shaders; only a custom shader may read a texture another way.
    const custom = item.lower.startsWith("customshader") || item.lines.some(({ key, value }) => key === "run" && /^customshader/i.test(value));
    for (const { key, value } of item.lines) {
      const operator = OPERATORS.exec(value)?.[1]?.toLowerCase() || "";
      const operand = value.replace(OPERATORS, "").trim();
      for (const match of operand.matchAll(/\bResource[\w\\.]*/gi)) {
        parsed.uses.push({ section: item.lower, custom, key, operator, name: match[0].toLowerCase(), whole: match[0].length === operand.length });
      }
    }
  }
  return parsed;
}

// What one line does with the resource it names.
//   sampled: bound to a normal texture slot
//   alias:   handed to another resource name, judged by that name's own uses
//   other:   anything else; the resource must not change
function classifyUse(use) {
  const key = use.key.replace(/^(pre|post)\s+/, "");
  const passes = ["", "ref", "reference", "unless_null"].includes(use.operator) && use.whole;
  if (!passes) return { kind: "other" };
  // A command list runs inside the override that called it, with that override's shaders.
  const overrideSection = (use.section.startsWith("textureoverride") || use.section.startsWith("commandlist")) && !use.custom;
  if (key === "this") return overrideSection ? { kind: "sampled" } : { kind: "other" };
  const slot = SLOT.exec(key);
  if (slot) return slot[1] === "ps" && slot[2] === "t" && overrideSection ? { kind: "sampled" } : { kind: "other" };
  if (SAMPLED_SLOTS.test(key) || MATERIAL_SLOTS.test(key)) return { kind: "sampled" };
  if (/^resource[\w\\.]*$/.test(key)) return { kind: "alias", target: key };
  return { kind: "other" };
}

// The global identity of a resource name as written in a file.
function resolveName(name, namespace, file) {
  const parts = name.split("\\");
  if (parts.length > 2 && parts[0] === "resource") {
    return { key: `ns:${parts.slice(1, -1).join("\\")}|resource${parts.at(-1)}`, bare: `resource${parts.at(-1)}`, qualified: true };
  }
  const scope = namespace ? `ns:${namespace.toLowerCase()}` : `file:${path.resolve(file).toLowerCase()}`;
  return { key: `${scope}|${name}`, bare: name, qualified: false };
}

// Judges every texture file named by the given parsed files.
// Returns Map<absolute lower-case path, { referenced, active, eligible, reason }>.
function judgeTextures(configs) {
  const declared = new Set(configs.filter(config => config.namespace).map(config => `ns:${config.namespace.toLowerCase()}`));
  const usesByKey = new Map(), unresolvedByBare = new Map();
  const push = (map, key, value) => {
    if (!map.has(key)) map.set(key, []);
    map.get(key).push(value);
  };
  for (const config of configs) {
    for (const use of config.uses) {
      const target = resolveName(use.name, config.namespace, config.file);
      const entry = { ...use, config };
      push(usesByKey, target.key, entry);
      if (target.qualified && !declared.has(target.key.split("|")[0])) push(unresolvedByBare, target.bare, entry);
    }
  }
  // Every use reachable from a resource through aliases. Unknown lines count against it.
  const verdicts = new Map();
  function judgeResource(config, resource) {
    const start = resolveName(resource.name, config.namespace, config.file);
    const seen = new Set([start.key]), queue = [start];
    let sampled = 0, other = 0;
    while (queue.length) {
      const current = queue.shift();
      const uses = [...(usesByKey.get(current.key) || []), ...(unresolvedByBare.get(current.bare) || [])];
      for (const use of uses) {
        const verdict = classifyUse(use);
        if (verdict.kind === "sampled") sampled += 1;
        else if (verdict.kind === "other") other += 1;
        else {
          const next = resolveName(verdict.target, use.config.namespace, use.config.file);
          if (!seen.has(next.key)) {
            seen.add(next.key);
            queue.push(next);
          }
        }
      }
    }
    if (resource.pinned) return "pinned";
    if (other) return "dataUse";
    if (!sampled) return "unused";
    return null;
  }
  const record = (file, active, reason) => {
    const key = path.resolve(file).toLowerCase();
    const current = verdicts.get(key) || { referenced: true, active: false, eligible: true, reason: null };
    current.active ||= active;
    if (reason) {
      current.eligible = false;
      current.reason ||= reason;
    }
    verdicts.set(key, current);
  };
  for (const config of configs) {
    const dir = path.dirname(config.file);
    for (const resource of config.resources) {
      record(path.resolve(dir, resource.filename), config.active !== false, judgeResource(config, resource));
    }
    for (const texture of config.textures) record(path.resolve(dir, texture.filename), config.active !== false, "replacementPackage");
  }
  for (const [file, verdict] of verdicts) {
    if (verdict.eligible && DATA_NAME.test(path.basename(file, path.extname(file)))) {
      verdict.eligible = false;
      verdict.reason = "dataName";
    }
  }
  return verdicts;
}

module.exports = { parseConfig, classifyUse, resolveName, judgeTextures, DATA_NAME };
