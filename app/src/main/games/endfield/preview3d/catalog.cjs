"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { t } = require("../../../../shared/i18n/core.cjs");
const { selectScripts, readScript, isScriptFile } = require("../../../mods/ini-files.cjs");
const { isPathInsideDirectory } = require("../../../system/paths.cjs");
const { branch, fixedValue, lodTest, variablePattern, identifier, localName } = require("./conditions.cjs");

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
  const sections = [], resources = new Map(), defaults = new Map();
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
    } else if (/^constants$/i.test(section.name) && /^global\s+(?:persist\s+)?\$\w+$/.test(field) && /^\d+$/.test(value) && +value <= 64) {
      defaults.set(identifier(field.split(/\s+/).at(-1), namespace || path.relative(root, script.file)), +value);
    } else if (/^(?:if|elif|else|endif)\b/i.test(line)) {
      section.commands.push(["condition", line]);
    } else if (/^resource\\.+\\materials\\current(diffuse|normal)$/.test(field)) {
      section.commands.push(["material." + field.split("\\current").at(-1), value]);
    } else if (/^(ib|vb0|vb1|material(?:\.(diffuse|normal|cutout))?|ps-t0|drawindexed(?:\.translucent)?|shape(?:\.sparse)?)$/.test(field)) {
      section.commands.push([field, value]);
    }
  }
  return { file: script.file, namespace, scope: namespace || path.relative(root, script.file), resources, sections, defaults };
}

// Some authors write one draw after a complete if/else material selection. Treat it
// as a draw in each arm when all arms bind the same fields and contain no subcommands.
// This is a structural match, not a command-list interpreter.
function materialBranches(commands) {
  const result = [];
  for (let i = 0; i < commands.length; i++) {
    const [field, value] = commands[i];
    if (field === "condition" && /^if\b/i.test(value) && !/lod(?:_level)?\b/i.test(value)) {
      let end = i + 1;
      const arms = [[commands[i]]];
      for (; end < commands.length; end++) {
        const [key, text] = commands[end];
        if (key === "condition" && /^(elif|else)\b/i.test(text)) arms.push([commands[end]]);
        else if (["material.diffuse", "material.normal", "material.cutout", "ps-t0", "vb1"].includes(key) ||
                 (key === "material" && /^(textures|effects)$/i.test(text))) arms.at(-1).push(commands[end]);
        else break;
      }
      const fields = arm => arm.slice(1).map(([key]) => key).sort().join();
      const first = fields(arms[0]);
      if (first && arms.length > 1 && /^else$/i.test(arms.at(-1)[0][1]) && /^endif$/i.test(commands[end]?.[1]) &&
          commands[end+1]?.[0].startsWith("drawindexed") && arms.every(arm => fields(arm) === first)) {
        for (const arm of arms) result.push(...arm, commands[end+1]);
        result.push(commands[end]);
        i = end + 1;
        continue;
      }
    }
    result.push(commands[i]);
  }
  return result;
}

// Resource bindings are declarations only. Never run command lists or shaders.
// Many packs expose a generated ResourcePositionN and its immutable ResourceBaseN input.
function collectDraws(script, namespaces, add) {
  const { resources, sections, scope } = script;
  const outputs = new Map(), byBase = new Map();
  const bound = new Set();
  function resource(value, role) {
    let name = key(value.replace(/^(?:ref|copy)\s+/i, ""));
    const external = /^resource\\(.+)\\([^\\]+)$/.exec(name);
    const table = external ? namespaces.get(external[1]) : resources;
    if (!table) return;
    if (external) name = "resource" + external[2];
    if (role === "vb0" && outputs.has(name)) return outputs.get(name);
    const item = table.get(name);
    if (item?.file) return item;
    const plain = name.replace(/^resourcevirtual/, "resource");
    if (table.get(plain)?.file) return table.get(plain);
    if (role === "vb0" && /position\d*$/.test(plain)) {
      return table.get(plain.replace(/position(\d*)$/, "base$1"));
    }
  }
  for (const { commands } of sections) {
    for (const [field, value] of commands) {
      if (!field.startsWith("shape")) continue;
      const sparse = field === "shape.sparse";
      const step = sparse ? 3 : 2;
      const [output, source, ...args] = value.split(/\s*,\s*/);
      if (!source || !args.length || args.length % step || args.length > step * 64) continue;
      const base = resource(source);
      if (!base?.file || base.stride !== 16 || !binary.test(base.file)) continue;
      const shapes = [];
      for (let i = 0; i < args.length; i += step) {
        const weight = args[i + step - 1].replace(/^proportion\(\s*(\$[^\s)]+)\s*\)$/i, "$1");
        const target = resource(args[i]), map = sparse ? resource(args[i+1]) : null;
        if (!variablePattern.test(weight) || !target?.file || !binary.test(target.file) || target.stride !== 16 ||
            (sparse && (!map?.file || !binary.test(map.file) || (map.format && map.format !== "R32_UINT")))) continue;
        shapes.push({ id: identifier(weight, scope), name: localName(weight), target, map });
      }
      const result = { ...base, shapes };
      outputs.set(key(output), result);
      // Some packs copy the result through a compute slot into a virtual VB, sharing
      // the base filename. Infer that link only when there is one unambiguous recipe.
      byBase.set(base.file, byBase.has(base.file) ? null : shapes);
    }
  }
  for (const { name, commands } of sections) {
    if (!commands.some(([field]) => field.startsWith("drawindexed"))) continue;
    let pos, ib, diffuse, normal, cutout;
    const conditions = [], uvBindings = [];
    for (const [field, value] of materialBranches(commands)) {
      if (field === "condition") {
        branch(conditions, value, scope);
      } else if (field === "ib") {
        ib = resource(value, field);
        if (ib?.file) bound.add(ib.file);
      } else if (field === "vb0") pos = resource(value, field);
      else if (field === "vb1") {
        const gates = conditions.map(entry => entry.guard).filter(node => lodTest(node, 0) !== null);
        uvBindings.push({ uv: resource(value, field), gates });
      }
      else if (field === "material.diffuse" || field === "ps-t0") diffuse = resource(value, field);
      else if (field === "material.normal") normal = resource(value, field);
      else if (field === "material.cutout") cutout = resource(value, field);
      else if (field === "material") {
        if (/^clear(-textures)?$/i.test(value)) diffuse = normal = null;
        if (/^clear(-effects)?$/i.test(value)) cutout = null;
      }
      else if (field.startsWith("drawindexed") && pos?.file && ib?.file) {
        const range = /^(\d+)\s*,\s*(\d+)\s*,\s*(-?\d+)\s*(?:,.*)?$/.exec(value);
        if (!range && !/^auto$/i.test(value)) continue;
        const [count, first, base] = range ? range.slice(1).map(Number) : [null, 0, 0];
        const guard = ["&&", ...conditions.map(entry => entry.guard)];
        const lod = fixedValue(guard, /^lod(?:_level)?$/i);
        const outfit = fixedValue(guard, /^outfit$/i);
        const part = conditions.at(-1)?.test?.[3];
        let opacity = 1, mask, channel = 3, invert = false;
        if (field.endsWith(".translucent")) {
          const args = value.split(/\s*,\s*/);
          if (![4,7].includes(args.length) || !/^(?:\d+\.?\d*|\.\d+)$/.test(args[3])) continue;
          opacity = Math.min(1, Number(args[3]));
          if (!opacity) continue;
          if (args.length === 7) {
            if (!/^[0-3]$/.test(args[5]) || !/^[01]$/.test(args[6])) continue;
            mask = resource(args[4]);
            channel = +args[5];
            invert = args[6] === "1";
          }
        }
        const title = typeof part === "string" && !/lod/i.test(part) ? part : name.replace(/^(commandlist|textureoverride|draw)+/i, "");
        const shapes = pos.shapes || byBase.get(pos.file) || [];
        add({ ib, pos, uvBindings, diffuse, normal, cutout, mask, opacity, channel, invert, shapes,
          count, first, base, title, lod, outfit, guard, defaults: script.defaults });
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

// Combined modular exports can pack a whole wardrobe into a single IB. The base
// character and each separately named fabric set must not all be uploaded at once.
// Require the shared body, the character's own set and a family of named alternates.
function wardrobe(model) {
  const stem = model.name.split("/").at(-1).toLowerCase();
  const fabric = draw => /^Resource(\w+)Diffuse$/i.exec(draw.diffuse?.name)?.[1];
  const names = new Set([...model.levels.values()].flat().map(fabric).filter(Boolean));
  if (!names.has("BaseBody") || ![...names].some(n => n.toLowerCase().startsWith(stem))) return [model];
  const family = name => {
    if (!name || name === "BaseBody" || name.toLowerCase().startsWith(stem)) return "";
    if (/[AB]$/.test(name) && names.has(name.slice(0,-1) + (name.endsWith("A") ? "B" : "A"))) return name.slice(0,-1);
    return name;
  };
  const sets = [...new Set([...names].map(family))].filter(Boolean);
  if (sets.length < 3 || sets.length > 32) return [model];
  return ["", ...sets].map(set => {
    const levels = new Map();
    for (const [lod, draws] of model.levels) {
      const selected = draws.filter(draw => {
        const name = fabric(draw);
        return family(name) === set || name === "BaseBody" || (name?.toLowerCase() === stem + "hair");
      });
      if (selected.some(draw => family(fabric(draw)) === set)) levels.set(lod, selected);
    }
    return { name: set ? model.name + " · " + set : model.name, levels, alternate: !!set };
  });
}

function rank(model) {
  const intro = model.levels.get(Math.min(...model.levels.keys()));
  const painted = intro.some(draw => draw.diffuse && draw.uv);
  const body = /(?:^|[/_])(base\w*|body|skin|wardrobe|nativeoutfit)(?:[/_]|$)/i.test(model.name) &&
    !/(head|hair|aux|accessor|weapon)/i.test(model.name);
  const outfit = /(?:^|[/_])(wardrobe|nativeoutfit|base(?!body)\w+)(?:[/_]|$)/i.test(model.name);
  return (painted ? 100 : 0) + (body ? (outfit ? 25 : 20) : 0) + (model.alternate ? 0 : 12) +
    Math.min(8, model.levels.size) + (intro.length > 1 ? 1 : 0);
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
      const model = draw.outfit !== undefined ? group + " · Outfit " + draw.outfit : group;
      const { pos, ib, count, first, base } = draw;
      if (!binary.test(pos.file) || !binary.test(ib.file)) return;
      const lod = Number(draw.lod ?? lodOf(path.basename(ib.file)) ?? lodOf(ib.name) ?? lodOf(file) ?? 0);
      if (!Number.isSafeInteger(lod)) return;
      draw.lod = lod;
      if (draw.uvBindings) {
        draw.uv = draw.uvBindings.findLast(({ gates }) => gates.every(node => lodTest(node, lod)))?.uv;
        delete draw.uvBindings;
      }
      if (!draw.uv?.file || !binary.test(draw.uv.file)) draw.uv = null;
      for (const role of ["diffuse", "normal", "cutout", "mask"]) {
        if (!draw[role]?.file || !texture.test(draw[role].file)) draw[role] = null;
      }
      // A different outfit branch can reuse the exact same IB range with a different
      // material or UV layout. Only identical static draws can share one preview part.
      const layout = resource => resource && [resource.file, resource.stride, resource.format];
      const id = JSON.stringify([model, lod, layout(pos), layout(ib), count, first, base, draw.guard,
        layout(draw.uv), draw.diffuse?.file, draw.normal?.file, draw.cutout?.file, draw.mask?.file,
        draw.opacity, draw.channel, draw.invert, draw.shapes?.map(s => [s.id, s.target.file, s.map?.file])]);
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
  return { models: Array.from(models.values()).flatMap(wardrobe).sort((a, b) => rank(b) - rank(a) || a.name.localeCompare(b.name)) };
}

module.exports = { catalog, safeFile, limit };
