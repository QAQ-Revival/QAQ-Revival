"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { t } = require("../../../../shared/i18n/core.cjs");
const { selectScripts, readScript, isScriptFile } = require("../../../mods/ini-files.cjs");
const { isPathInsideDirectory } = require("../../../system/paths.cjs");

const key = file => file.toLowerCase();
const binary = /\.(?:buf|ib|vb|bin|vb0|vb1)$/i;
const texture = /\.(?:dds|png|jpe?g)$/i;
const lodOf = value => /lod[_ -]?(\d+)(?!\d)/i.exec(value)?.[1];
const label = file => path.basename(file, path.extname(file));
const limit = () => Error(t("mods.efmr3d.limit"));

function safeFile(root, file) {
  const real = fs.realpathSync.native(file);
  if (!isPathInsideDirectory(real, root) || path.relative(real, file)) throw Error(t("mods.efmr3d.unreadable"));
  return real;
}

// Only files enumerated under the selected Mod can be referenced. In particular, a parent
// segment is useful in a module but must not allow access to the rest of the Mods library.
function discover(root) {
  const files = new Map(), scripts = [], legacy = new Map();
  let count = 0, bytes = 0;
  function walk(dir, depth) {
    if (depth > 32) throw limit();
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      if (++count > 100000) throw limit();
      if (/^(disabled|\.)/i.test(entry.name) || entry.isSymbolicLink()) continue;
      const file = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(file, depth + 1);
      else if (entry.isFile()) {
        if (binary.test(file) || texture.test(file)) files.set(key(file), file);
        if (!isScriptFile(file) && !/\.vkini$/i.test(file)) continue;
        const size = fs.statSync(safeFile(root, file)).size;
        bytes += size;
        if (bytes > 48 * 1024 ** 2 || size > 12 * 1024 ** 2) throw limit();
        if (/\.vkini$/i.test(file)) legacy.set(key(file).replace(/\.vkini$/, ".ini"), file);
        else scripts.push(file);
      }
    }
  }
  walk(root, 0);
  const selected = selectScripts(scripts).map(script => {
    const vk = legacy.get(key(script.logical));
    legacy.delete(key(script.logical));
    return vk && !script.parts.length && script.file === script.logical ? { file: vk, parts: [] } : script;
  });
  for (const file of legacy.values()) selected.push({ file, parts: [] });
  return { files, selected };
}

function parse(root, script, files) {
  const source = readScript(script, file => {
    if (!/\.(ini|vkini|efvk|efpart)$/i.test(file)) return "";
    const bytes = fs.readFileSync(safeFile(root, file));
    return bytes.toString(bytes[0] === 255 && bytes[1] === 254 ? "utf16le" : "utf8");
  });
  const sections = [], resources = new Map();
  let section, namespace = "";
  for (const raw of source.split(/\r?\n/)) {
    const line = raw.split(";", 1)[0].trim();
    if (!line) continue;
    const header = /^\[(.+)\]$/.exec(line);
    if (header) {
      const name = header[1].trim();
      if (/^resource/i.test(name)) {
        section = { name, resource: true };
        resources.set(key(name), section);
      } else {
        section = { name, commands: [] };
        sections.push(section);
      }
      continue;
    }
    const index = line.indexOf("=");
    const field = key(line.slice(0, index).trim()), value = line.slice(index + 1).trim();
    if (!section) {
      if (field === "namespace") namespace = key(value);
      if (field === "condition" && /^(0|false)$/i.test(value)) return null;
    } else if (section.resource) {
      if (field === "filename") {
        const name = value.replace(/^"(.*)"$/, "$1").replaceAll("\\", path.sep);
        if (name && !path.isAbsolute(name) && !/[:$*?\0]/.test(name)) {
          section.file = files.get(key(path.resolve(path.dirname(script.file), name)));
        }
      } else if (field === "stride") section.stride = Number(value);
      else if (field === "format") section.format = value.toUpperCase().replace(/^DXGI_FORMAT_/, "");
    } else if (/^(?:if|elif|else|endif)\b/i.test(line)) {
      section.commands.push(["condition", line]);
    } else if (/^(ib|vb0|vb1|material(?:\.diffuse)?|ps-t0|drawindexed(?:\.translucent)?)$/.test(field)) {
      section.commands.push([field, value]);
    }
  }
  return { file: script.file, namespace, resources, sections };
}

// Resource bindings are declarations only. Do not run command lists, shaders or expressions.
// Many packs expose a generated ResourcePositionN and its immutable ResourceBaseN input.
function collectDraws(script, namespaces, add) {
  const { resources, sections } = script;
  const bound = new Set();
  function resource(value, role) {
    let name = key(value.replace(/^(?:ref|copy)\s+/i, ""));
    const external = /^resource\\(.+)\\([^\\]+)$/.exec(name);
    const table = external ? namespaces.get(external[1]) : resources;
    if (!table) return;
    if (external) name = "resource" + external[2];
    const item = table.get(name);
    if (item?.file) return item;
    const plain = name.replace(/^resourcevirtual/, "resource");
    if (table.get(plain)?.file) return table.get(plain);
    if (role === "vb0" && /position\d*$/.test(plain)) {
      return table.get(plain.replace(/position(\d*)$/, "base$1"));
    }
  }
  for (const { name, commands } of sections) {
    if (!commands.some(([field]) => field.startsWith("drawindexed"))) continue;
    let pos, uv, ib, diffuse;
    const conditions = [];
    for (const [field, value] of commands) {
      if (field === "condition") {
        if (!/^if\b/i.test(value)) conditions.pop();
        if (!/^endif\b/i.test(value)) conditions.push(value);
      } else if (field === "ib") {
        ib = resource(value, field);
        if (ib?.file) bound.add(ib.file);
      } else if (field === "vb0") pos = resource(value, field);
      else if (field === "vb1") uv = resource(value, field);
      else if (field === "material.diffuse" || field === "ps-t0") diffuse = resource(value, field);
      else if (field === "material" && value === "clear") diffuse = null;
      else if (field.startsWith("drawindexed") && pos?.file && ib?.file) {
        const range = /^(\d+)\s*,\s*(\d+)\s*,\s*(-?\d+)\s*(?:,.*)?$/.exec(value);
        if (!range && !/^auto$/i.test(value)) continue;
        const [count, first, base] = range ? range.slice(1).map(Number) : [null, 0, 0];
        const lod = conditions.map(cond => /(?:lod_level|\$lod)\s*==\s*(\d+)/i.exec(cond)?.[1]).find(Boolean);
        const part = /(?:\\|\$)([\w\u0080-\uffff]+)\s*(?:[!<>=]|$)/.exec(conditions.at(-1) || "")?.[1];
        const title = part && !/lod/i.test(part) ? part : name.replace(/^(commandlist|textureoverride|draw)+/i, "");
        const outfit = conditions.map(cond => /(?:\\|\$)Outfit\s*==\s*(\d+)/i.exec(cond)?.[1]).find(Boolean);
        add({ ib, pos, uv, diffuse, count, first, base, title, lod, outfit });
      }
    }
  }
  // A common split layout puts draws in a different file from the named buffers.
  // Pair only matching sets, never an arbitrary position buffer from another component.
  for (const [name, ib] of resources) {
    if (!ib.file || bound.has(ib.file) || !/(?:index|ib)\d*$/.test(name)) continue;
    const sibling = role => resources.get(name.replace(/(?:index|ib)(\d*)$/, role + "$1"));
    const pos = sibling("position")?.file ? sibling("position") : sibling("base");
    if (!pos?.file) continue;
    add({ ib, pos, uv: sibling("texcoord") || sibling("uv"), diffuse: sibling("diffuse"),
      count: null, first: 0, base: 0, title: label(ib.file) });
  }
}

function catalog(root) {
  const { selected, files } = discover(root);
  const scripts = selected.map(entry => parse(root, entry, files)).filter(Boolean);
  const namespaces = new Map(scripts.filter(s => s.namespace).map(s => [s.namespace, s.resources]));
  const models = new Map(), seen = new Set();
  for (const script of scripts) {
    const file = path.relative(root, script.file).replaceAll("\\", "/");
    const group = file.replace(/\.[^.]+$/, "").replace(/[_ -]?lod[_ -]?\d+/ig, "").replace(/\/+/g, "/").replace(/^\/|\/$/g, "") || label(root);
    collectDraws(script, namespaces, draw => {
      const model = draw.outfit ? group + " · Outfit " + draw.outfit : group;
      const { pos, ib, uv, diffuse, count, first, base } = draw;
      if (!binary.test(pos.file) || !binary.test(ib.file)) return;
      if (!uv?.file || !binary.test(uv.file)) draw.uv = null;
      if (!diffuse?.file || !texture.test(diffuse.file)) draw.diffuse = null;
      const lod = Number(draw.lod ?? lodOf(path.basename(ib.file)) ?? lodOf(ib.name) ?? lodOf(file) ?? 0);
      if (!Number.isSafeInteger(lod)) return;
      const id = JSON.stringify([model, lod, pos.file, ib.file, count, first, base]);
      if (seen.has(id)) return;
      seen.add(id);
      if (seen.size > 10000) throw limit();
      if (!models.has(model)) models.set(model, { name: model, levels: new Map() });
      const { levels } = models.get(model);
      if (!levels.has(lod)) levels.set(lod, []);
      levels.get(lod).push(draw);
    });
  }
  if (!models.size) throw Error(t("mods.efmr3d.noMesh"));
  return { models: Array.from(models.values()).sort((a, b) => b.levels.size - a.levels.size || a.name.localeCompare(b.name)) };
}

module.exports = { catalog, safeFile, limit };
