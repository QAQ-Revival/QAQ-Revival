"use strict";

// Turns the control pipe's `list` reply into what the overlay shows: the script keys and native menu controls of
// each Mod, with a name a player can recognise. Every text here comes from Mod authors and is shown as plain text.
// A control that cannot be named or cannot be used from outside the game is left out.

const lastPart = text => String(text || "").split("\\").filter(Boolean).at(-1) || "";
// "$\\mods\\a\\b.ini\\coat" -> "coat"
const variableName = variable => lastPart(variable).replace(/^\$/, "");
// "resource\\panel\\outfit" or "resourceoutfit" -> "outfit"
const imageName = image => lastPart(image).replace(/^resource/, "");
const withoutPrefix = (section, prefix) => section.startsWith(prefix) && section.length > prefix.length ? section.slice(prefix.length) : section;

// Scripts below the Mods folder are grouped by the folders down to their Mod's, `depth(levels)` of them, and those with
// a namespace by the namespace. Other files belong to the runtime's own library and are not shown.
const twoLevels = () => 2;
function groupOf(scope, depth = twoLevels) {
  const parts = String(scope || "").split("\\").filter(Boolean);
  if (!parts.length) return null;
  if (!/\.ini$/.test(parts.at(-1))) return { id: parts.join("\\"), path: null };
  if (parts[0] !== "mods" || parts.length < 3) return null;
  const folders = parts.slice(1, -1).slice(0, depth(parts.slice(1)));
  return { id: ["mods", ...folders].join("\\"), path: folders };
}

function actionSummary(action) {
  if (!action) return null;
  const writes = Array.isArray(action.writes) ? action.writes : [];
  // A button that only turns pages or closes its menu does nothing outside the menu.
  if (!writes.length && !action.run) return null;
  const sets = writes.filter(write => write.kind === "set");
  return {
    writes,
    // Selected when every fixed value it would assign is already in place.
    selected: sets.length ? sets.every(write => write.value === write.operand) : null
  };
}

function buttonItem(menu, control, usable) {
  const primary = actionSummary(control.primary);
  const secondary = actionSummary(control.secondary);
  if (!primary && !secondary) return null;
  let label = control.image ? imageName(control.image) : "";
  let detail = "";
  const first = (primary || secondary).writes[0];
  if (!label && first?.variable) {
    label = variableName(first.variable);
    if (first.kind === "set") detail = `= ${first.operand}`;
  }
  if (!label) return null;
  return {
    kind: "button", menu: menu.index, control: control.id, label, detail,
    target: { kind: "button", menu: menu.index, control: control.id },
    primary: !!primary, secondary: !!secondary,
    selected: primary?.selected ?? null,
    enabled: usable && control.enabled === true
  };
}

function sliderItem(menu, control, usable) {
  const label = variableName(control.variable) || (control.image ? imageName(control.image) : "");
  const { value, min, max } = control;
  if (!label || ![value, min, max].every(Number.isFinite)) return null;
  return {
    kind: "slider", menu: menu.index, control: control.id, label,
    target: { kind: "slider", menu: menu.index, control: control.id },
    value, min: Math.min(min, max), max: Math.max(min, max),
    enabled: usable && control.enabled === true
  };
}

function keyItem(key) {
  // A held key cannot be pressed from outside, and a key without a chord is not one the player knows.
  if (key.type === "hold" || !Array.isArray(key.keys) || !key.keys.length) return null;
  return {
    kind: "key", key: key.index,
    target: { kind: "key", key: key.index },
    label: withoutPrefix(key.section, "key"),
    chords: key.keys.map(String),
    type: key.type,
    steps: Number.isInteger(key.steps) ? key.steps : null,
    current: Number.isInteger(key.current) ? key.current : null,
    on: key.on === true,
    back: key.type === "cycle",
    enabled: true
  };
}

// title(group) gives the group's display name; `hidden` greys out everything because hidden Mods take no input.
function organizeControls(list, { hidden = false, title = group => group.id, depth } = {}) {
  const groups = new Map();
  const add = (scope, item) => {
    if (!item) return;
    // What the overlay sends back to use the item.
    item = { ...item, target: { source: "efmr", generation: list?.generation ?? null, ...item.target } };
    const group = groupOf(scope, depth);
    if (!group) return;
    if (!groups.has(group.id)) groups.set(group.id, { id: group.id, title: title(group), items: [] });
    groups.get(group.id).items.push(hidden ? { ...item, enabled: false } : item);
  };
  for (const key of Array.isArray(list?.keys) ? list.keys : []) add(key.scope, keyItem(key));
  for (const menu of Array.isArray(list?.menus) ? list.menus : []) {
    for (const control of Array.isArray(menu.controls) ? menu.controls : []) {
      const usable = menu.active === true;
      const item = control.kind === "slider" ? sliderItem(menu, control, usable) : control.kind === "button" ? buttonItem(menu, control, usable) : null;
      add(menu.scope, item && { ...item, menuName: withoutPrefix(menu.section, "nativemenu") });
    }
  }
  return { generation: list?.generation ?? null, hidden, groups: [...groups.values()] };
}

module.exports = { organizeControls, groupOf };
