// What can be set on DLSS 5, for the settings page, the overlay and the files the game reads.
// `ini` is the name OptiScaler gives the value; `basic` ones show without opening the rest. `named` holds the text keys
// of the first choices, and a choice without one shows its number.
export const DLSS5_PARAMETERS = {
  strength: { ini: "TransferStrength", min: 0, max: 2, step: 0.05, fallback: 1, percent: true, basic: true },
  colour: { ini: "ColourStrength", min: 0, max: 2, step: 0.05, fallback: 1, percent: true, basic: true },
  scale: { ini: "WorkingScale", choices: [0.5, 0.67, 0.75, 1, 1.5], fallback: 0.5, percent: true, basic: true },
  style: { ini: "Style", choices: [0, 1, 2], fallback: 0, named: ["standard", "natural", "cinematic"], basic: true },
  preset: { ini: "Preset", choices: [0, 1, 2, 3], fallback: 0, named: ["automatic"] },
  intensity: { ini: "Intensity", min: 0, max: 2, step: 0.05, fallback: 1, percent: true },
  structure: { ini: "LocalStructure", min: 0, max: 2, step: 0.05, fallback: 1, percent: true },
  tone: { ini: "LocalTone", min: 0, max: 2, step: 0.05, fallback: 1, percent: true },
  // The model reads -1 as "follow the structure strength".
  skin: { ini: "SkinStructure", min: 0, max: 2, step: 0.05, fallback: -1, percent: true, follow: -1 },
  autoMask: { ini: "AutoMask", fallback: true, toggle: true },
  guard: { ini: "MaxRatio", min: 1, max: 8, step: 0.5, fallback: 2 },
  exposure: { ini: "WhitePointTrim", min: 0.25, max: 4, step: 0.05, fallback: 1 },
};
export const dlss5Defaults = Object.fromEntries(Object.entries(DLSS5_PARAMETERS).map(([name, item]) => [name, item.fallback]));

export function validDlss5Value(name, value) {
  const item = Object.hasOwn(DLSS5_PARAMETERS, name) && DLSS5_PARAMETERS[name];
  if (!item) return false;
  if (item.toggle) return typeof value === "boolean";
  if (typeof value !== "number" || !Number.isFinite(value)) return false;
  return item.choices ? item.choices.includes(value) : value === item.follow || (value >= item.min && value <= item.max);
}

// The in-game switch: a Windows virtual key and the keys held with it (1 Ctrl, 2 Alt, 4 Shift). Key 0 is none.
export const DLSS5_HOTKEY = { key: 0x75, modifiers: 1 };
const NAMED = {
  Insert: [0x2d, "Insert"], Delete: [0x2e, "Delete"], Home: [0x24, "Home"], End: [0x23, "End"], PageUp: [0x21, "Page Up"], PageDown: [0x22, "Page Down"],
  Pause: [0x13, "Pause"], ScrollLock: [0x91, "Scroll Lock"], NumpadAdd: [0x6b, "Num +"], NumpadSubtract: [0x6d, "Num -"], NumpadMultiply: [0x6a, "Num *"],
  NumpadDivide: [0x6f, "Num /"], NumpadDecimal: [0x6e, "Num ."]
};
function virtualKey(code) {
  if (/^F([1-9]|1\d|2[0-4])$/.test(code)) return 0x6f + Number(code.slice(1));
  if (/^Key[A-Z]$/.test(code)) return code.charCodeAt(3);
  if (/^Digit\d$/.test(code)) return code.charCodeAt(5);
  if (/^Numpad\d$/.test(code)) return 0x60 + Number(code.slice(6));
  return NAMED[code]?.[0] || 0;
}
// A letter or digit alone would fire while playing or typing, so those need a held key.
const needsModifier = key => (key >= 0x30 && key <= 0x39) || (key >= 0x41 && key <= 0x5a);
export function validDlss5Hotkey(value) {
  if (value?.key === 0) return true;
  const { key, modifiers } = value || {};
  if (!Number.isInteger(key) || !Number.isInteger(modifiers) || modifiers < 0 || modifiers > 7) return false;
  return !!keyName(key) && (!needsModifier(key) || (modifiers & 3) > 0);
}
export function dlss5HotkeyFromEvent(event) {
  const value = { key: virtualKey(event.code), modifiers: (event.ctrlKey ? 1 : 0) | (event.altKey ? 2 : 0) | (event.shiftKey ? 4 : 0) };
  return value.key && validDlss5Hotkey(value) ? value : null;
}
function keyName(key) {
  if (key >= 0x70 && key <= 0x87) return "F" + (key - 0x6f);
  if (needsModifier(key)) return String.fromCharCode(key);
  if (key >= 0x60 && key <= 0x69) return "Num " + (key - 0x60);
  return Object.values(NAMED).find(item => item[0] === key)?.[1] || "";
}
export function dlss5HotkeyLabel({ key, modifiers } = {}) {
  if (!key) return "";
  return [modifiers & 1 && "Ctrl", modifiers & 2 && "Alt", modifiers & 4 && "Shift", keyName(key)].filter(Boolean).join(" + ");
}
