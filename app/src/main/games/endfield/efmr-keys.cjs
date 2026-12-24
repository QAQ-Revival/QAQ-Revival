"use strict";

// Every in-game key of EFMR on one page: the runtime's own shortcuts, the free camera and the keys that Mods declare,
// with the conflicts the runtime resolves and how it resolves them. The rules follow native/efmr:
//   reload and capture keys in src/vulkan/frame/frame.cpp;
//   script and menu keys that claim a key: Scripts::uses_single_key in src/script/scripts.cpp;
//   hud_key in src/uid/hud.cpp, mods_key in src/script/mods_shortcut.cpp, outline_key in src/game/squad_shortcut.cpp,
//   free camera keys in claim() of src/game/camera.cpp;
//   controller names and their places in src/script/virtual_key.cpp and follow_pad_layout in src/script/key_latch.cpp.
const fs = require("node:fs");
const path = require("node:path");
const { modDepth } = require("../../characters/shelves.cjs");
const { shortcutDefaults, legacyChoices, allowsCtrl } = require("../../../shared/efmr-shortcuts.mjs");
const { padDefaults, isStick, validPad } = require("../../../shared/efmr-camera-pad.mjs");
const { readScript, keyFiles } = require("./efmr-key-files.cjs");

// Modifier tokens of a chord, by the runtime's names (virtual_key.cpp: control and ctrl, alt and menu).
const MODIFIERS = { ctrl: "ctrl", control: "ctrl", shift: "shift", alt: "alt", menu: "alt" };
// Controller buttons by their PlayStation place (virtual_key.cpp): [ps_, xb_, ns_]; null where a family has none.
const PAD_PLACES = [
  ["ps_square", "xb_x", "ns_y"], ["ps_cross", "xb_a", "ns_b"], ["ps_circle", "xb_b", "ns_a"], ["ps_triangle", "xb_y", "ns_x"],
  ["ps_l1", "xb_left_shoulder", "ns_l"], ["ps_r1", "xb_right_shoulder", "ns_r"], ["ps_l2", "xb_left_trigger", "ns_zl"],
  ["ps_r2", "xb_right_trigger", "ns_zr"], ["ps_create", "xb_back", "ns_minus"], ["ps_options", "xb_start", "ns_plus"],
  ["ps_l3", "xb_left_thumb", "ns_left_stick"], ["ps_r3", "xb_right_thumb", "ns_right_stick"], ["ps_ps", "xb_guide", "ns_home"],
  ["ps_touchpad", null, null], ["ps_mute", null, null], [null, null, "ns_capture"],
  ["ps_dpad_up", "xb_dpad_up", "ns_dpad_up"], ["ps_dpad_down", "xb_dpad_down", "ns_dpad_down"],
  ["ps_dpad_left", "xb_dpad_left", "ns_dpad_left"], ["ps_dpad_right", "xb_dpad_right", "ns_dpad_right"]
];
const PAD_ALIASES = { ps_share: "ps_create" };
const FAMILIES = ["ps", "xb", "ns"];
const padPlace = token => {
  const name = PAD_ALIASES[token] || token;
  const index = PAD_PLACES.findIndex(place => place.includes(name));
  return index < 0 ? null : { index, family: FAMILIES.indexOf(name.slice(0, 2)) };
};
const tokens = chord => String(chord).trim().toLowerCase().split(/\s+/).filter(Boolean).map(token => token.replace(/^vk_/, ""));
const bare = token => token.replace(/^no_/, "");

// follow_pad_layout: a family the binding never names follows its ps_ names by place, else its xb_, else its ns_.
// A chord whose button has no counterpart is not carried over.
function followPadLayout(chords) {
  const named = FAMILIES.map((_, family) => chords.some(chord => tokens(chord).some(token => padPlace(bare(token))?.family === family)));
  const from = named.indexOf(true);
  if (from < 0) return [...chords];
  const out = [...chords];
  FAMILIES.forEach((_, family) => {
    if (named[family]) return;
    for (const chord of chords) {
      let mapped = false, complete = true;
      const copy = tokens(chord).map(token => {
        const place = padPlace(bare(token));
        if (!place || place.family !== from) return token;
        const target = PAD_PLACES[place.index][family];
        if (!target) complete = false;
        mapped = true;
        return (token.startsWith("no_") ? "no_" : "") + target;
      }).join(" ");
      if (mapped && complete && !out.includes(copy)) out.push(copy);
    }
  });
  return out;
}
// A binding's chords split into the keyboard and each controller family, as the runtime reads them.
function layout(chords) {
  const all = followPadLayout(chords);
  const family = chord => tokens(chord).map(token => padPlace(bare(token))?.family).find(value => value !== undefined && value !== null);
  return {
    keyboard: all.filter(chord => family(chord) === undefined),
    ps: all.filter(chord => family(chord) === 0),
    xb: all.filter(chord => family(chord) === 1),
    ns: all.filter(chord => family(chord) === 2)
  };
}

// The modifiers a chord requires (true), forbids (false) or ignores, and its other keys.
function chordShape(chord) {
  const shape = { mods: {}, keys: [], excluded: [] };
  for (const token of tokens(chord)) {
    if (token === "no_modifiers") {
      for (const m of ["ctrl", "shift", "alt"]) shape.mods[m] ??= false;
    } else if (MODIFIERS[bare(token)]) shape.mods[MODIFIERS[bare(token)]] = !token.startsWith("no_");
    else if (token.startsWith("no_")) shape.excluded.push(bare(token));
    else shape.keys.push(token);
  }
  return shape;
}
// Two chords press together when one key press can satisfy both: they share a key and no modifier is required by
// one and forbidden by the other.
function chordsOverlap(a, b) {
  const x = chordShape(a), y = chordShape(b);
  return x.keys.some(key => y.keys.includes(key)) && compatible(x, y);
}
function compatible(x, y) {
  if (x.excluded.some(key => y.keys.includes(key)) || y.excluded.some(key => x.keys.includes(key))) return false;
  return ["ctrl", "shift", "alt"].every(m => x.mods[m] === undefined || y.mods[m] === undefined || x.mods[m] === y.mods[m]);
}
// Scripts::uses_single_key: a chord of only that key and no_ tokens.
const singleKey = (chord, key) => {
  const list = tokens(chord);
  return list.includes(key) && list.every(token => token === key || token.startsWith("no_"));
};

const ON = value => value === "on";
const FRAMEWORK_SHORTCUTS = ["reload_key", "hud_key", "mods_key", "outline_key", "capture_key", "skip_key"];
const FRAMEWORK_ACTIONS = { reload_key: "reload", capture_key: "capture", skip_key: "skip" };
// Free camera actions whose key a script, the HUD, mods or outline shortcut can take (claim() in camera.cpp).
const CAMERA_CLAIMED = ["toggle", "hold", "focus_closer", "focus_farther", "blur_less", "blur_more", "path_add", "path_play", "path_clear"];
const CAMERA_GROUP = { focus_closer: "dof", focus_farther: "dof", blur_less: "dof", blur_more: "dof", path_add: "path", path_play: "path", path_clear: "path" };
// Camera buttons use Xbox physical positions. Follow the same PlayStation and Switch layout as Mod chords.
const PAD_INPUT = {
  a: "xb_a", b: "xb_b", x: "xb_x", y: "xb_y", lb: "xb_left_shoulder", rb: "xb_right_shoulder",
  lt: "xb_left_trigger", rt: "xb_right_trigger", l3: "xb_left_thumb", r3: "xb_right_thumb",
  up: "xb_dpad_up", down: "xb_dpad_down", left: "xb_dpad_left", right: "xb_dpad_right"
};
const padChords = (field, value) => isStick(field) || value === "off" ? []
  : [value.split("+").map(key => PAD_INPUT[key]).join(" ")];

// options: nativeOptions() of the runtime's version; camera: cameraKeys(); hunting: efmr-hunting.ini is on;
// scripts: [{ group, section, type, forward, back, state? }] of [Key…] sections; menus: [{ group, section, bindings:
// [{ event, chords }] }] of native menus. Returns rows and the keys that more than one row presses.
function summarizeKeys({ options = {}, camera = {}, hunting = false, scripts = [], menus = [], snapshot,
  menuOnly = snapshot?.menuOnly ?? ON(options.menu_only) }) {
  const menusOn = snapshot?.menu ?? (options.menu === undefined || ON(options.menu));
  const rows = [], ids = new Set();
  const add = row => {
    // Section names are local to a script, not a Mod. Multiple entries can use the same one.
    const base = row.id;
    for (let i = 2; ids.has(row.id); ++i) row.id = base + "#" + i;
    ids.add(row.id);
    const item = { disabledBy: null, active: true, ...row, layout: layout(row.chords) };
    rows.push(item);
    return item;
  };
  const owners = new Map();
  for (const script of scripts) {
    const item = add({
      id: `mod:${script.group.id}:${script.section}`, source: "mod", group: script.group, file: script.file,
      label: script.section.replace(/^key(?=.)/, ""), kind: "script", type: script.type,
      chords: [...followPadLayout(script.forward), ...followPadLayout(script.back)], back: script.back, state: script.state || null,
      active: !menuOnly, inactive: menuOnly ? "menuOnly" : null
    });
    if (snapshot) owners.set(`key:${script.index}`, item.id);
  }
  for (const menu of menus) {
    for (const [index, binding] of menu.bindings.entries()) {
      // A closed menu still claims shortcuts. The current active/open gates are display state only.
      const item = add({
        id: `menu:${menu.group.id}:${menu.section}:${index}`, source: "mod", group: menu.group, file: menu.file,
        label: menu.section.replace(/^nativemenu(?=.)/, ""), kind: "menu", type: binding.event, page: binding.page ?? null,
        chords: binding.chords, state: menu.state && { ...menu.state, enabled: binding.enabled },
        dx: binding.dx, dy: binding.dy, active: menusOn, inactive: menusOn ? null : "menuOff"
      });
      if (snapshot) owners.set(`menu:${menu.index}:${index}`, item.id);
    }
  }

  // A reported null is authoritative too. Estimate priority only for shortcuts absent from the snapshot.
  const reported = new Map(snapshot?.shortcuts.map(item => [item.id, item]));
  const claimed = (id, key) => {
    const item = reported.get(id);
    if (item) {
      const winner = item.disabledBy;
      if (!winner) return null;
      const row = winner.row ?? owners.get(winner.key !== undefined ? `key:${winner.key}` : `menu:${winner.menu}:${winner.binding}`);
      return row ? { row } : null;
    }
    // Reload stays available even beside a Mod. Ctrl combinations only yield to an identical capture binding.
    if (id === "framework:reload") return null;
    const reload = rows.find(row => row.action === "reload" && row.key === key);
    if (reload) return { row: reload.id };
    const winner = rows.find(row => {
      if (!row.active) return false;
      if (row.source === "mod") return row.chords.some(chord => singleKey(chord, key));
      if (row.action === "capture") return id === "framework:skip" && row.key === key;
      return !!legacyChoices[row.action] && row.key === key;
    });
    return winner ? { row: winner.id } : null;
  };

  const extended = options.reload_key !== undefined || (options.readOnly && reported.has("framework:reload"));
  const outlineOn = snapshot?.outline ?? ON(options.outline);
  const huntingOn = snapshot?.hunting ?? hunting;
  for (const field of FRAMEWORK_SHORTCUTS) {
    const action = FRAMEWORK_ACTIONS[field] || field, id = "framework:" + action;
    const actual = reported.get(id);
    const optional = allowsCtrl(field);
    const legacyFixed = !!FRAMEWORK_ACTIONS[field] && !extended;
    if (optional && legacyFixed && !huntingOn && !actual) continue;
    // .258/.259 only reported the old three shortcuts, even if a newer DLL is now on disk.
    const key = actual?.key ?? (FRAMEWORK_ACTIONS[field] && (snapshot || legacyFixed) ? shortcutDefaults[field] : options[field]);
    if (key === undefined) continue;
    const inactive = optional && !huntingOn ? "huntingOff" : field === "outline_key" && !outlineOn && !options.outline_saved ? "outlineOff" : null;
    const bound = key !== "off";
    const plain = !key.startsWith("ctrl ") && key !== "f10";
    const item = add({
      id, source: "framework", action, key, chords: bound ? [plain ? key + " no_modifiers" : key] : [],
      ...(legacyFixed ? { fixed: "runtime" } : { edit: { kind: "option", field, extended, value: options[field] ?? key } }),
      reported: !!actual || !!(snapshot && FRAMEWORK_ACTIONS[field]), disabledBy: !inactive && bound ? claimed(id, key) : null,
      active: !inactive, inactive,
      // Newer runtimes keep the outline as the key left it.
      ...(field === "outline_key" && options.outline_saved ? { persists: true } : {})
    });
    if (field === "hud_key" && bound && !item.disabledBy)
      add({ id: "framework:hud_escape", source: "framework", action: "hud_escape", chords: ["escape"], fixed: "runtime" });
  }

  const live = snapshot?.camera;
  if (camera.exists || live?.present) {
    const enabled = live ? live.present && live.enabled : ON(camera.enabled);
    const padOn = live?.padToggle ?? ON(camera.pad_toggle);
    const defaults = require("./native-camera.cjs").ACTIONS;
    for (const [action, defaultKey] of Object.entries(defaults)) {
      const id = "camera:" + action, saved = camera.exists && camera.actions?.[action], actual = reported.get(id);
      if (!saved && !actual) continue;
      const group = CAMERA_GROUP[action] || null;
      const active = enabled && (live ? !group || live[group] : saved.active);
      const key = actual?.key ?? saved.key;
      const bound = key && key !== "off";
      add({
        id, source: "camera", action, chords: bound ? [key] : [],
        edit: { kind: "camera", field: action, choices: action === "toggle" || action === "hold" ? ["off", "f6", "f7", "f8", "f9"] : null,
          defaultKey, value: saved?.key ?? key },
        group, reported: !!actual, disabledBy: bound && (actual || (active && CAMERA_CLAIMED.includes(action))) ? claimed(id, key) : null,
        active, inactive: !enabled ? "cameraOff" : active ? null : group
      });
    }
    // A running pre-.261 camera always uses the original layout, even if a newer package is on disk.
    const reportedPad = live?.present && validPad(live.pad);
    const pad = reportedPad ? live.pad : live ? padDefaults : camera.pad || padDefaults;
    const editable = !!(camera.exists && camera.pad);
    const legacy = !editable && !reportedPad;
    const toggle = padOn ? "on" : "off";
    add({
      id: "camera:pad:pad_toggle", source: "camera", action: "pad_pad_toggle", pad: true,
      chords: legacy ? padChords("pad_chord", pad.pad_chord) : [], key: toggle, reported: !!live?.present,
      active: enabled && padOn, inactive: !enabled ? "cameraOff" : !padOn ? "padOff" : null,
      edit: { kind: "cameraSwitch", field: "pad_toggle", value: camera.exists ? camera.pad_toggle : toggle }
    });
    for (const field of Object.keys(padDefaults)) {
      if (legacy && field === "pad_chord") continue;
      const value = pad[field], comboOff = field === "pad_chord" && !padOn;
      add({
        id: "camera:pad:" + field.slice(4), source: "camera", action: field, pad: true,
        key: value, chords: padChords(field, value), reported: !!reportedPad, legacyPad: !!live?.present && !reportedPad,
        active: enabled && !comboOff && value !== "off", inactive: !enabled ? "cameraOff" : comboOff ? "padOff" : null,
        ...(editable ? { edit: { kind: "cameraPad", field, value: camera.pad[field] } } : legacy ? { fixed: "game" } : {})
      });
    }
  }
  return { rows, conflicts: conflicts(rows) };
}

// Index chords once by key. A large menu collection shares many mouse bindings, and each pair of
// bindings may overlap on several keys. The runtime resolves shortcut claims, other overlaps are potential.
function conflicts(rows) {
  const byKey = new Map(), byId = new Map(rows.map(row => [row.id, row]));
  for (const row of rows) {
    if (!row.active || row.pad) continue;
    for (const chord of Object.values(row.layout).flat()) {
      const shape = chordShape(chord);
      for (const key of shape.keys) {
        if (!byKey.has(key)) byKey.set(key, []);
        byKey.get(key).push({ id: row.id, shape });
      }
    }
  }
  const result = [];
  for (const [key, candidates] of byKey) {
    const shared = new Set();
    for (const item of candidates) {
      if (candidates.some(other => item.id !== other.id && compatible(item.shape, other.shape))) shared.add(item.id);
    }
    if (shared.size < 2) continue;
    const ids = [...shared];
    result.push({ key, rows: ids, disabled: ids.filter(id => byId.get(id).disabledBy), together: ids.filter(id => !byId.get(id).disabledBy) });
  }
  return result;
}

// ---- Mods on disk and in the game ----

const MENU_EVENTS = new Set(["toggle", "primary", "secondary", "hold", "accept", "alternate", "close", "shortcut", "active_shortcut", "move"]);
// [Key…] sections (compiler/keys.cpp) and the bindings of [NativeMenu…] sections in .efvk files (compiler/menu.cpp).
function scriptKeys(file, group, native, source) {
  const scripts = [], menus = [];
  for (const section of file.sections) {
    const origin = { group, section: section.name, file: section.file || source };
    if (section.name.startsWith("key")) {
      const forward = section.lines.filter(([field]) => field === "key").map(([, value]) => value.replace(/\s+/g, " "));
      const back = section.lines.filter(([field]) => field === "back").map(([, value]) => value.replace(/\s+/g, " "));
      const type = section.lines.findLast(([field, value]) => field === "type" && ["hold", "toggle", "cycle"].includes(value))?.[1] || "activate";
      if (forward.length || (type === "cycle" && back.length)) scripts.push({ ...origin, type, forward, back: type === "cycle" ? back : [] });
    } else if (native && section.name.startsWith("nativemenu")) {
      const bindings = [];
      for (const [field, value] of section.lines) {
        if (!MENU_EVENTS.has(field)) continue;
        const args = value.split(",").map(item => item.trim());
        const skip = field === "move" ? 2 : field.endsWith("shortcut") ? 1 : 0;
        const chords = args.slice(skip).filter(Boolean);
        if (chords.length) bindings.push({ event: field, chords, ...(skip === 1 ? { page: args[0] } : {}),
          ...(skip === 2 ? { dx: Number(args[0]), dy: Number(args[1]) } : {}) });
      }
      if (section.lines.some(([name]) => name === "opener" || name === "screen_opener")) bindings.push({ event: "open_at", chords: ["lbutton"] });
      for (const [event, key] of [["primary", "lbutton"], ["secondary", "rbutton"], ["close", "escape"]]) {
        if (!bindings.some(item => item.event === event)) bindings.push({ event, chords: [key] });
      }
      menus.push({ ...origin, bindings });
    }
  }
  return { scripts, menus };
}

// The display path retains the author's case. Group by the character and Mod even with an explicit namespace.
function fileGroup(root, file) {
  const rel = file.split(/[\\/]/);
  if (rel[0].toLowerCase() === "core") return { id: "core", title: "Core\\EFMI", core: true };
  const inMods = rel[0].toLowerCase() === "mods", levels = rel.slice(inMods ? 1 : 0), depth = inMods ? modDepth(path.join(root, "Mods"), levels) : 2;
  const folders = levels.slice(0, -1).slice(0, depth);
  // Named by the character and the Mod, without the tab they are under.
  return { id: (folders.join("\\") || file).toLowerCase(), title: folders.slice(depth - 2).join(" / ") || rel.at(-1) };
}
function diskKeys(root) {
  const scripts = [], menus = [], namespaces = new Map();
  for (const { file, parsed, native } of keyFiles(root)) {
    if (parsed.disabled) continue;
    const group = fileGroup(root, file);
    const scope = parsed.namespace || file.toLowerCase().replace(/\.efvk$/, ".ini");
    // With an old list we cannot positively attribute a namespace shared by several Mods.
    if (!namespaces.has(scope)) namespaces.set(scope, group);
    else if (namespaces.get(scope)?.id !== group.id) namespaces.set(scope, null);
    const found = scriptKeys(parsed, group, native, file);
    scripts.push(...found.scripts);
    menus.push(...found.menus);
  }
  return { scripts, menus, namespaces };
}

function originOf(root, item, files, namespaces) {
  const file = files?.[item.file] || null;
  const scope = item.scope || item.section;
  const group = file ? fileGroup(root, file) : namespaces?.get(scope) ||
    (/^(mods|core)\\/i.test(scope) ? fileGroup(root, scope) : { id: scope, title: scope });
  return { group, file, section: item.section, index: item.index };
}
function liveScripts(root, list, namespaces) {
  return list.keys.map(key => ({
    ...originOf(root, key, list.files, namespaces), type: key.type, forward: key.keys, back: key.back,
    state: { current: key.current ?? null, steps: key.steps ?? null, on: key.on === true }
  }));
}

const strings = values => Array.isArray(values) && values.every(value => typeof value === "string");
const hasKeys = list => Array.isArray(list?.keys) && list.keys.every(key =>
  typeof key?.section === "string" && strings(key.keys) && strings(key.back));
function isSnapshot(reply) {
  return hasKeys(reply) && strings(reply.files) && typeof reply.menuOnly === "boolean" && typeof reply.menu === "boolean" &&
    Array.isArray(reply.menus) && reply.menus.every(menu => typeof menu?.section === "string" &&
      Array.isArray(menu.bindings) && menu.bindings.every(binding => typeof binding?.event === "string" && strings(binding.chords))) &&
    Array.isArray(reply.shortcuts) && reply.shortcuts.every(item => typeof item?.key === "string" && typeof item.id === "string");
}

// A successful snapshot is complete, even when it contains zero bindings. Ignore files edited since the reload.
// A pre-hotkeys DLL can still supply live [Key…] states via list. Avoid probing a missing or blocked pipe twice.
async function modKeys(root, control) {
  let tooLarge = false;
  if (control?.hotkeys) {
    try {
      const snapshot = await control.hotkeys();
      if (isSnapshot(snapshot)) {
        const menus = snapshot.menus.map(menu => ({
          ...originOf(root, menu, snapshot.files), bindings: menu.bindings,
          state: { active: menu.active, open: menu.open, page: menu.page }
        }));
        return { source: "game", scripts: liveScripts(root, snapshot), menus, snapshot };
      }
    } catch (error) {
      if (error?.name !== "ControlError") throw error;
      tooLarge = error.remote === "too_large";
      if (!["unknown_command", "unsupported", "too_large"].includes(error.remote)) control = null;
    }
  }
  const { scripts, menus, namespaces } = diskKeys(root);
  if (control?.list) {
    try {
      const { list, status } = await control.list();
      if (list?.truncated) tooLarge = true;
      if (hasKeys(list) && (!list.truncated || list.keys.length === list.totalKeys))
        return { source: "list", scripts: liveScripts(root, list, namespaces), menus, status, tooLarge };
    } catch (error) {
      if (error?.name !== "ControlError") throw error;
      tooLarge ||= error.remote === "too_large";
    }
  }
  return { source: "disk", scripts, menus, tooLarge };
}

function huntingOn(root) {
  try {
    const file = readScript(fs.readFileSync(path.join(root, "efmr-hunting.ini"), "utf8"));
    const value = file.sections.find(section => section.name === "hunting")?.lines.find(([field]) => field === "enabled")?.[1];
    return value === "1";
  } catch {
    return false;
  }
}

// Keep editable settings on disk separate from the keys and claims already applied by the game.
async function efmrHotkeys(root, version, { control = null } = {}) {
  const { nativeOptions } = require("./native-settings.cjs");
  const { cameraKeys } = require("./native-camera.cjs");
  const { scripts, menus, source, snapshot, status, tooLarge } = await modKeys(root, control);
  const options = nativeOptions(root, version), camera = cameraKeys(root, version);
  const summary = summarizeKeys({
    options, camera, hunting: snapshot?.hunting ?? huntingOn(root), scripts, menus, snapshot,
    menuOnly: snapshot?.menuOnly ?? status?.menuOnly ?? ON(options.menu_only)
  });
  return {
    success: true, source, tooLarge, version, optionsReadOnly: !!options.readOnly,
    generation: Number.isInteger(snapshot?.generation) && snapshot.generation >= 0 && snapshot.generation <= 0xffffffff
      ? snapshot.generation : null,
    cameraReadOnly: !!camera.readOnly || (!!snapshot?.camera?.present && !camera.exists),
    cameraExists: !!camera.exists || !!snapshot?.camera?.present, menuOnly: ON(options.menu_only), menuOnlySupported: options.menu_only !== undefined,
    runtimeMenuOnly: snapshot?.menuOnly ?? status?.menuOnly, hidden: snapshot?.hidden ?? status?.hidden,
    ...summary
  };
}

module.exports = { summarizeKeys, followPadLayout, layout, chordsOverlap, readScript, scriptKeys, diskKeys, liveScripts, efmrHotkeys, PAD_PLACES };
