"use strict";

const path = require("node:path");
const files = require("./files.cjs");
const selection = require("./bundle-selection.cjs");
const { looseBinding } = require("./resource-groups.cjs");
const { classifyContentTypes, classifySubjects } = require("./content-types.cjs");
const SHARED_SECTION = "arknights:shared";
const normalize = value => String(value || "").toLowerCase().replace(/[@#]/g, "_");

function matchingSkins(name, sections, transform = value => value) {
  return sections.filter(section => section.kind === "official-skin" || section.sectionId?.startsWith("skin:")).filter(section =>
    (section.aliases || []).some(alias => {
      if (!/char_\d+_/.test(alias)) return false;
      const normalized = transform(normalize(alias)), index = name.indexOf(normalized);
      return index >= 0 && !/[0-9]/.test(name[index + normalized.length] || "");
    })
  );
}

function classifyResources(resources, sections) {
  const affected = new Set();
  for (const value of resources) {
    const bundle = typeof value === "string" ? "" : normalize(value.bundle);
    if (/^chararts\//.test(bundle) || /^arts\/dynchars\/char_\d+_[a-z0-9]+_[12]\.ab$/.test(bundle)) {
      affected.add("base");
      continue;
    }
    // A bound dynamic bundle belongs to one outfit. Its effect texture names
    // can retain another outfit's name and must not widen that bundle's scope.
    if (bundle.startsWith("arts/dynchars/")) {
      const bundleMatches = matchingSkins(bundle, sections);
      if (bundleMatches.length === 1) { affected.add(bundleMatches[0].sectionId); continue; }
    }
    // Reference aliases may accompany otherwise unnamed material textures in
    // a resource manifest after their PC prefab dependencies are inspected.
    const references = typeof value === "object" && Array.isArray(value.appearanceAliases) ? matchingSkins(value.appearanceAliases.map(normalize).join(" "), sections) : [];
    if (references.length) { affected.add(references.length === 1 ? references[0].sectionId : SHARED_SECTION); continue; }
    const name = normalize(typeof value === "string" ? value : value.resource || path.basename(value.target || ""));
    const token = bundle.match(/^(?:skinpack|chararts)\/(token_[a-z0-9_]+)\.ab$/)?.[1];
    const matches = matchingSkins(name, sections, alias => token ? alias.replace(/^char_\d+_[a-z0-9]+/, token) : alias);
    if (token && matches.length === 0) {
      const tokenIndex = name.indexOf(token);
      const suffix = tokenIndex < 0 ? "" : name.slice(tokenIndex + token.length).replace(/\[alpha\](?=\.)/, "");
      if (tokenIndex >= 0 && /^(?:_[12])?(?:__atlas\d+)?(?:__page\d+)?\.(png|skel|atlas|json)$/.test(suffix)) { affected.add("base"); continue; }
    }
    if (matches.length === 1) {
      affected.add(matches[0].sectionId);
      continue;
    }
    if (matches.length > 1 || /\.(ab|bundle|unity3d)$/.test(name) || name.includes("__texture_")) {
      affected.add(SHARED_SECTION);
      continue;
    }
    const character = name.match(/char_\d+_[a-z0-9]+/);
    if (!character) { affected.add(SHARED_SECTION); continue; }
    const suffix = name.slice(character.index + character[0].length).replace(/\[alpha\](?=\.)/, "");
    affected.add(/^(?:_[12](?:b|\+)?)?(?:_start)?(?:__atlas\d+)?(?:__page\d+)?\.(png|skel|atlas|json)$/.test(suffix) ? "base" : SHARED_SECTION);
  }
  const sectionIds = [...affected];
  return { sectionId: sectionIds.length === 1 ? sectionIds[0] : SHARED_SECTION, sectionIds, uncertain: affected.has(SHARED_SECTION) };
}

function readResources(modDir, checkedRoots, directoryEntries = new Map()) {
  const entries = files.walk(modDir, { includeStats: false, directoryEntries, checkedRoots });
  const { bindings } = files.readBindings(modDir, { directoryEntries });
  return entries.map(file => {
    const binding = bindings.get(file.path.toLowerCase()) || looseBinding(file.name);
    return { resource: binding?.target || file.name, bundle: binding?.bundle || "", relative: file.relative, ext: file.ext, appearanceAliases: binding?.appearanceAliases };
  });
}

function inspectAppearance(modDir, sections, listing) {
  const resources = readResources(modDir, undefined, listing);
  const names = resources.filter(file => files.BUNDLES.has(file.ext) ||
    (files.RESOURCES.has(file.ext) && ![".txt", ".ini"].includes(file.ext)));
  const contentTypes = classifyContentTypes(resources, resource => classifyResources([resource], sections).sectionId);
  const languages = new Set(), forms = new Set(), voiceSkins = new Set();
  for (const entry of names) {
    const identity = (entry.bundle || entry.relative).replaceAll("\\", "/").toLowerCase();
    const voice = identity.match(/(?:^|\/)(voice(?:_[a-z]+)?)\//)?.[1];
    if (voice) {
      languages.add(identity.includes("topolect") ? "topolect" : voice);
      for (const skin of matchingSkins(normalize(identity), sections)) voiceSkins.add(skin.sectionId);
    }
    const subject = identity + "/" + entry.resource.toLowerCase();
    if (/(?:char|avg)_002_amiya(?:[_.@]|$)/.test(subject)) forms.add("caster");
    if (/(?:char|avg)_1001_amiya2(?:[_.@]|$)/.test(subject)) forms.add("warrior");
    if (/(?:char|avg)_1037_amiya3(?:[_.@]|$)/.test(subject)) forms.add("medic");
  }
  return {
    ...classifyResources(names, sections), contentTypes,
    unbound: names.some(item => !item.bundle),
    languages: [...languages], forms: [...forms], voiceSkins: [...voiceSkins], bundles: selection.describeBundles(modDir, resources),
    needsConversion: names.some(file => files.BUNDLES.has(file.ext)) ||
      !names.some(file => [".png", ".json", ".skel", ".atlas"].includes(file.ext)),
  };
}

function inspectSubjectEntries(entries, cached, routes) {
  const checkedRoots = new Set();
  const mods = [];
  for (const { directory, hasOperator, characterName, modName, enabled } of entries) {
    function scan(listing) {
      const resources = readResources(directory, checkedRoots, listing);
      const subjects = classifySubjects(resources, hasOperator);
      if (!subjects.length) subjects.push({ category: "other", key: "" });
      const visible = subjects.filter(subject => subject.category !== "operators");
      const row = { subjects: visible, bundles: [] };
      if (enabled && resources.length && resources.every(item => item.bundle)) {
        row.routes = [...new Set(resources.map(item => item.bundle))];
      }
      if (visible.length) row.bundles = selection.describeBundles(directory, resources, enabled);
      if (visible.length && !row.bundles.length) {
        const raw = resources.some(file => files.BUNDLES.has(file.ext));
        const loadable = resources.some(file => selection.LOADABLE.has(file.ext));
        row.packageMode = raw ? "convert" : loadable ? "whole" : "preview";
        row.subjectCount = subjects.length;
      }
      if (cached && visible.length) {
        row.bundleKeys = row.bundles.length ? selection.getSelection(directory) : null;
        const meta = require("../../mods/metadata.cjs").readModMetadataFromDir(directory);
        for (const key of ["displayName", "importDisplayName"]) {
          if (typeof meta[key] === "string" && meta[key].trim()) row[key] = meta[key];
        }
      }
      return row;
    }
    try {
      const { routes: bundles, ...row } = cached ? cached(directory, JSON.stringify([hasOperator, enabled]), scan) : scan();
      if (bundles) routes?.push([directory, bundles]);
      if (row.subjects.length) mods.push({ characterName, modName, enabled, ...row });
    } catch (error) {
      // A broken manifest must not hide the rest of the library.
      checkedRoots.clear();
      if (error.code === "ENOENT") continue;
      mods.push({ characterName, modName, enabled, bundles: [], subjects: [{ category: "other", key: "" }] });
    }
  }
  return mods;
}

const knownBundles = new Map();
async function inspectLibrarySubjects(entries, options) {
  if (!entries.length) {
    if (options?.library) knownBundles.clear();
    return [];
  }
  const reply = await requestWorker({ action: "subjects", entries, options });
  if (reply.routes) {
    if (options.library) knownBundles.clear();
    else for (const entry of entries) knownBundles.delete(entry.directory);
    for (const [dir, bundles] of reply.routes) knownBundles.set(dir, bundles);
  }
  return reply;
}

// Only narrow display reads. Actual toggles, approvals and deployment always
// resolve the complete live set. Unbound resources may affect any bundle.
function displayCandidates(entries, prefix, mods, selected, routes = knownBundles) {
  const wanted = new Set();
  for (const mod of mods) {
    if (!mod.enabled && !selected.includes(mod.name)) continue;
    const scope = mod.arknightsScope;
    if (scope?.unbound || !scope?.bundles?.length) return entries;
    for (const group of scope.bundles) wanted.add(group.bundle || group.key);
  }
  return bundleCandidates(entries, wanted, prefix, routes);
}
function bundleCandidates(entries, wanted, prefix, routes = knownBundles) {
  return entries.filter(entry => {
    if (prefix && entry.name.startsWith(prefix)) return true;
    const bundles = routes.get(entry.path);
    return !bundles || bundles.some(key => wanted.has(key));
  });
}

// A shared AB alone is not a conflict: different objects can coexist.
// Reuse deployment's exact content check only for overlapping active targets.
async function subjectConflicts(folders, inspect = inspectResourceConflicts) {
  const owners = new Map(), candidates = new Set();
  for (const [name, { bundles }] of folders) for (const bundle of bundles) {
    if (!bundle.enabled) continue;
    for (const target of bundle.targets) {
      const id = (bundle.bundle || bundle.key) + "/" + target;
      const previous = owners.get(id);
      if (previous && previous !== name) candidates.add(previous).add(name);
      else owners.set(id, name);
    }
  }
  if (!candidates.size) return {};
  const entries = [...candidates].map(name => ({ name, path: folders.get(name).directory }));
  const result = {};
  for (const conflict of await inspect(entries)) {
    const sets = conflict.mods.map(name => folders.get(name)?.bundles.filter(b => b.enabled && b.targets.includes(conflict.hash)) || []);
    for (const group of sets.flat()) {
      const key = group.bundle || group.key;
      if (conflict.bundle && key !== conflict.bundle) continue;
      if (!sets.every(set => set.some(bundle => (bundle.bundle || bundle.key) === key))) continue;
      const names = result[group.key] ||= [];
      for (const name of conflict.mods) if (!names.includes(name)) names.push(name);
    }
  }
  return result;
}

const workers = new Map();
let nextRequestId = 0;
function inspectAppearances(modDirs, sections) {
  if (!modDirs.length) return Promise.resolve([]);
  return requestWorker({ modDirs, sections });
}
function inspectResourceConflicts(entries) {
  if (entries.length < 2) return Promise.resolve([]);
  return requestWorker({ action: "conflicts", entries });
}
function previewTask(task, options) {
  return requestWorker({ action: "preview", task, options });
}
function requestWorker(payload) {
  const lane = payload.action === "subjects" ? "library" : payload.action === "preview" ? "preview" : "detail";
  if (!workers.has(lane)) {
    const { Worker } = require("node:worker_threads");
    const dataRoot = process.env.QAQR_DATA_DIR || (process.type === "browser" && require("../../runtime/data-paths.cjs").getDataRoot());
    const worker = new Worker(path.join(__dirname, "appearance-worker.cjs"), { workerData: { dataRoot, lane } });
    const pending = new Map();
    workers.set(lane, { worker, pending });
    const fail = error => {
      if (workers.get(lane)?.worker !== worker) return;
      workers.delete(lane);
      for (const request of pending.values()) request.reject(error);
      pending.clear();
    };
    worker.on("message", ({ id, result, error, routes }) => {
      if (routes) {
        for (const [dir, bundles] of routes) if (Array.isArray(bundles)) knownBundles.set(dir, bundles);
        return;
      }
      const request = pending.get(id);
      if (!request) return;
      pending.delete(id);
      if (error) request.reject(new Error(error));
      else request.resolve(result);
      if (!pending.size) worker.unref();
    });
    worker.on("error", fail);
    worker.on("exit", code => fail(new Error(`Appearance worker exited (${code})`)));
    worker.unref();
  }
  const { worker, pending } = workers.get(lane);
  return new Promise((resolve, reject) => {
    const id = ++nextRequestId;
    pending.set(id, { resolve, reject });
    worker.ref();
    try { worker.postMessage({ id, ...payload }); }
    catch (error) {
      pending.delete(id);
      if (!pending.size) worker.unref();
      reject(error);
    }
  });
}

module.exports = { SHARED_SECTION, classifyResources, inspectAppearance, inspectAppearances, inspectResourceConflicts, inspectLibrarySubjects, inspectSubjectEntries, subjectConflicts, displayCandidates, bundleCandidates, previewTask };
