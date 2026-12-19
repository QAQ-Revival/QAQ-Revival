"use strict";

// Turns EFF's `list` reply (native/eff/docs/control-pipe.md) into the overlay's control groups, in the same item shape
// as efmr-control-list.cjs. Every text comes from Mod authors and is shown as plain text. A control that cannot be
// named or cannot be used from outside the game is left out.

const variableName = variable => String(variable || "").replace(/^\$/, "");
const finite = value => typeof value === "number" && Number.isFinite(value);

function modItems(mod, generation, hidden) {
  const items = [];
  const target = extra => ({ source: "eff", generation, mod: mod.index, ...extra });
  // Inactive Mods and those with their keys switched off refuse keys and actions; values follow `enabled` only.
  const usable = !hidden && mod.enabled === true;
  const keysUsable = usable && mod.keysEnabled === true;
  for (const key of Array.isArray(mod.keys) ? mod.keys : []) {
    // A held key cannot be pressed from outside.
    const label = key.id || variableName(key.variable);
    if (key.type === "hold" || !label) continue;
    items.push({
      kind: "key", label, chords: key.key ? [String(key.key)] : [], type: key.type, steps: null, current: null, on: null, back: false,
      enabled: keysUsable, target: target({ kind: "key", key: key.index })
    });
  }
  for (const action of Array.isArray(mod.actions) ? mod.actions : []) {
    if (!action.id) continue;
    items.push({
      kind: "button", label: action.id, detail: "", primary: true, secondary: false, selected: null,
      enabled: keysUsable, target: target({ kind: "action", action: action.index })
    });
  }
  for (const value of Array.isArray(mod.values) ? mod.values : []) {
    const label = variableName(value.variable);
    if (!label || !finite(value.value)) continue;
    const bounded = finite(value.min) && finite(value.max);
    items.push({
      kind: bounded ? "slider" : "number", label, value: value.value,
      min: bounded ? Math.min(value.min, value.max) : finite(value.min) ? value.min : null,
      max: bounded ? Math.max(value.min, value.max) : finite(value.max) ? value.max : null,
      step: value.integer === true ? 1 : null,
      enabled: usable, target: target({ kind: "value", entry: value.index })
    });
  }
  return items;
}

// title(mod) gives a Mod's display name; `hidden` greys out everything because hidden Mods take no input.
function organizeEffControls(list, { hidden = false, title = mod => mod.id } = {}) {
  const generation = list?.generation ?? null;
  const groups = [];
  for (const mod of Array.isArray(list?.mods) ? list.mods : []) {
    const items = modItems(mod, generation, hidden);
    if (items.length) groups.push({ id: `eff:${mod.index}`, title: title(mod), items });
  }
  return { generation, hidden, groups };
}

module.exports = { organizeEffControls };
