// Which Mods of a character overlap, for the single-select switch and the cross-loader notice on the Mods page.
const BASE_SECTION = "base";
const sectionOf = (mod) => mod?.appearanceSectionId || BASE_SECTION;

// The single-select switch per character: "off", "character" (enabling a Mod switches off every other one, as before)
// or "part" (only the Mods that overlap it). "part" is stored apart from exclusiveMode, which the in-game overlay
// reads as the whole-character mode.
const EXCLUSIVE_MODES = ["off", "character", "part"];
function exclusiveModeOf(preferences) {
  if (preferences?.exclusiveMode === true) return "character";
  return preferences?.partExclusive === true ? "part" : "off";
}
function exclusivePreferences(mode) {
  return { exclusiveMode: mode === "character", partExclusive: mode === "part", selectionModeVersion: 2 };
}

// A Mod of the current primary loader has its overlaps found by the main process from the hashes it replaces.
// The other loaders have no such check, so there a Mod overlaps the enabled Mods of the same loader in its
// appearance section.
function isPrimaryLoaderMod(mod, loaders) {
  return !mod?.loader || (loaders || []).some((loader) => loader.id === mod.loader && loader.primary);
}

// The Mods the page itself switches off when `target` is enabled in `mode`. In "part" mode a Mod of the primary
// loader leaves this to the main process and gets an empty list here.
function displacedBy(mods, target, mode, loaders) {
  if (!target || mode === "off" || !EXCLUSIVE_MODES.includes(mode)) return [];
  const others = (mods || []).filter((mod) => mod.name !== target.name && mod.enabled);
  if (mode === "character") return others;
  if (isPrimaryLoaderMod(target, loaders)) return [];
  return others.filter((mod) => mod.loader === target.loader && sectionOf(mod) === sectionOf(target));
}

// Loaders that run side by side (every loader that is switched on) and both hold enabled Mods for the same
// appearance section of a character: one entry per section, listing each loader's Mods in declared order.
function crossLoaderConflicts(mods, loaders) {
  const running = (loaders || []).filter((loader) => loader.enabled);
  if (running.length < 2) return [];
  const order = new Map(running.map((loader, index) => [loader.id, index]));
  const sections = new Map();
  for (const mod of mods || []) {
    if (!mod?.enabled || !order.has(mod.loader)) continue;
    const section = sectionOf(mod);
    if (!sections.has(section)) sections.set(section, new Map());
    const byLoader = sections.get(section);
    if (!byLoader.has(mod.loader)) byLoader.set(mod.loader, []);
    byLoader.get(mod.loader).push(mod.name);
  }
  const conflicts = [];
  for (const [sectionId, byLoader] of sections) {
    if (byLoader.size < 2) continue;
    const entries = [...byLoader].sort((a, b) => order.get(a[0]) - order.get(b[0]));
    conflicts.push({
      sectionId,
      loaders: entries.map(([id, names]) => ({ id, label: running[order.get(id)].label, mods: names })),
    });
  }
  return conflicts;
}

export { EXCLUSIVE_MODES, crossLoaderConflicts, displacedBy, exclusiveModeOf, exclusivePreferences, isPrimaryLoaderMod };
