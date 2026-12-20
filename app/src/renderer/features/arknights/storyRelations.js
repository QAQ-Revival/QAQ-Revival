import { compareStories } from "../characters/model/arknightsStories.js";

const identity = (characterName, modName) => characterName + "/" + modName;
const logical = unit => unit.bundle || unit.key.split("::", 1)[0];

// Two Mods of one picture atlas can replace completely different images.
// An explicit empty set on a Mod must also take precedence over the atlas.
function reference(index, id, path, subject) {
  return index.modRefs?.[id]?.[path] ?? index.refs?.[path] ?? subject;
}

function knownStories(index, ref) {
  return new Set((ref?.storyIds || []).filter(id => id !== "unassigned" && index.stories?.[id]?.title));
}

function ordered(index, ids) {
  return Array.from(ids, id => ({ ...index.stories[id], id })).sort(compareStories);
}

export function storyRelations(index, characterName, mod) {
  const id = identity(characterName, mod.name);
  const entry = index.mods?.find(item => item.characterName === characterName && item.modName === mod.name);
  const paths = new Map((entry?.subjects || []).map(subject => [subject.key, subject]));
  for (const unit of mod.arknightsScope?.bundles || []) {
    const path = logical(unit);
    if (!paths.has(path)) paths.set(path, unit);
  }
  const ids = new Set(), operators = new Map();
  function addOperator(operatorId) {
    const name = index.operators?.[operatorId];
    if (name) operators.set(name, operatorId);
  }
  for (const [path, subject] of paths) {
    const ref = reference(index, id, path, subject);
    for (const storyId of knownStories(index, ref)) ids.add(storyId);
    addOperator(ref?.operatorId ?? index.refs?.[path]?.operatorId);
  }
  if (ids.size || operators.size) {
    const owner = Object.keys(index.operators || {}).find(key => index.operators[key] === characterName);
    if (owner && !operators.has(characterName)) addOperator(owner);
  }
  return { stories: ordered(index, ids), operators: [...operators.values()] };
}

// Omitted keys toggle the parent and respect its remembered selection.
// Explicit null or a list operates on all or some of the individual units.
export function affectedStories(index, changes) {
  const affected = new Set();
  const entries = new Map((index.mods || []).map(mod => [identity(mod.characterName, mod.modName), mod]));
  for (const { characterName, modName, keys, enable, mod, bundles } of changes) {
    const id = identity(characterName, modName);
    const entry = entries.get(id);
    const parent = keys === undefined;
    const enabled = mod?.enabled ?? entry?.enabled;
    if (parent && (enabled === enable || mod?.pendingEnabled)) continue;
    const units = bundles || mod?.arknightsScope?.bundles || entry?.bundles || [];
    const selected = parent && enable ? entry?.bundleKeys : keys;
    const wanted = selected && new Set(selected);
    for (const unit of units) {
      const path = logical(unit);
      if (wanted && !wanted.has(unit.key) && !wanted.has(path)) continue;
      if ((!parent || !enable) && unit.enabled === enable) continue;
      const ref = reference(index, id, path, unit);
      const ids = knownStories(index, ref);
      // Check sharing before merging the results of a batch. A collection
      // of independent single-story resources needs no confirmation.
      if (ids.size > 1) for (const storyId of ids) affected.add(storyId);
    }
  }
  return ordered(index, affected);
}

// The story portraits of an operator that are filed somewhere else, under NPC or among other
// things: the Mods that hold one, each narrowed to those portraits, so that the operator's page
// lists them beside the operator's own Mods. Nothing is moved: a Mod stays where it was put.
// `index` is the story index with the library's Mods and the operators' names by id.
export function portraitsElsewhere(index, characterName) {
  if (!index?.mods?.length || !characterName) return [];
  const owner = subject => {
    if (!subject.key?.startsWith("avg/characters/")) return "";
    // The game's scripts say whose portrait it is. Without them its file does, where it is named after the operator.
    const named = subject.key.match(/\/(?:avg(?:new)?|char)_(\d+_[a-z0-9]+)_\d+\.ab$/);
    return index.operators?.[subject.operatorId || index.refs?.[subject.key]?.operatorId || (named ? "char_" + named[1] : "")] || "";
  };
  const found = [];
  for (const mod of index.mods) {
    if (mod.characterName === characterName) continue;
    const keys = new Set(mod.subjects.filter(subject => owner(subject) === characterName).map(subject => subject.key));
    const bundles = keys.size ? (mod.bundles || []).filter(group => keys.has(group.bundle || group.key)) : [];
    if (bundles.length) found.push({ ...mod, bundles, elsewhere: true });
  }
  return found;
}
