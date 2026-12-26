// efmr-options.ini keyboard names, shared by the settings writer and both shortcut editors.
export const shortcutDefaults = {
  hud_key: "off", mods_key: "f11", outline_key: "off",
  reload_key: "f10", capture_key: "ctrl f8", skip_key: "ctrl f9",
};
export const legacyChoices = {
  hud_key: ["off", "f6", "f7", "f8", "f9"],
  mods_key: ["off", "f6", "f7", "f8", "f9", "f11"],
  outline_key: ["off", "f6", "f7", "f8", "f9"],
};
export const shortcutCodes = {
  ...Object.fromEntries("ABCDEFGHIJKLMNOPQRSTUVWXYZ".split("").map(c => ["Key" + c, c.toLowerCase()])),
  ...Object.fromEntries("0123456789".split("").flatMap(d => [["Digit" + d, d], ["Numpad" + d, "numpad" + d]])),
  ...Object.fromEntries(Array.from({ length: 24 }, (_, i) => ["F" + (i + 1), "f" + (i + 1)])),
  NumpadAdd: "add", NumpadSubtract: "subtract", NumpadMultiply: "multiply", NumpadDivide: "divide", NumpadDecimal: "decimal",
  NumpadEnter: "numpad_enter", ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right",
  PageUp: "prior", PageDown: "next", Home: "home", End: "end", Insert: "insert", Delete: "delete",
};
const keys = new Set(Object.values(shortcutCodes));
export const allowsCtrl = field => field === "capture_key" || field === "skip_key";
export function validShortcut(field, value, extended) {
  if (!Object.hasOwn(shortcutDefaults, field) || typeof value !== "string") return false;
  if (!extended) return legacyChoices[field]?.includes(value) ?? false;
  if (value === "off") return field !== "reload_key";
  const key = allowsCtrl(field) && value.startsWith("ctrl ") ? value.slice(5) : value;
  return keys.has(key) && (key !== "f10" || field === "reload_key");
}
export function shortcutFromEvent(field, event) {
  if (event.altKey || event.shiftKey || event.metaKey) return null;
  const value = (event.ctrlKey ? "ctrl " : "") + shortcutCodes[event.code];
  return validShortcut(field, value, true) ? value : null;
}
export function shortcutTaken(settings, field, value) {
  return value !== "off" && Object.keys(shortcutDefaults).some(other => other !== field && settings[other] === value);
}
