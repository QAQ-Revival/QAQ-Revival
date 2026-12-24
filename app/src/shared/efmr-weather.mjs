// Squad weather as it looks on the characters. The game's character shader draws rain and both wetness channels as one
// layer of water at the strongest of them, and any rain makes its drops run. Snow is a second layer on top.
const amount = value => Number(value) || 0; // "off" leaves a channel to the game
const water = ["squad_rain", "squad_wet", "squad_wet_global"];

export function waterState(settings) {
  const known = water.filter(field => settings[field] !== undefined);
  const rain = amount(settings.squad_rain);
  if (rain > 0) return { mode: "running", strength: rain };
  const wet = Math.max(amount(settings.squad_wet), amount(settings.squad_wet_global));
  if (wet > 0) return { mode: "still", strength: wet };
  return { mode: known.every(field => settings[field] === "off") ? "game" : "dry", strength: 1 };
}

// The options that give one look. Still drops hold the rain at zero, or the game's own rain would set them running.
export function waterValues(settings, mode, strength) {
  const wet = settings.squad_wet_global === undefined ? "squad_wet" : "squad_wet_global";
  const values = Object.fromEntries(water.filter(field => settings[field] !== undefined)
    .map(field => [field, mode === "dry" ? "0" : "off"]));
  if (mode === "running") values.squad_rain = String(strength);
  if (mode === "still") Object.assign(values, { squad_rain: "0", [wet]: String(strength) });
  return values;
}

export function snowState(settings) {
  const snow = amount(settings.squad_snow);
  return { mode: settings.squad_snow === "off" ? "game" : snow > 0 ? "snow" : "none", strength: snow || 1 };
}
export const snowValues = (mode, strength) => ({ squad_snow: mode === "game" ? "off" : mode === "none" ? "0" : String(strength) });
