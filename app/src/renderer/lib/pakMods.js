// Pak Mods replace Unreal packages. They have no ini, so what reads or repairs one (the fixer, INI rollback, keys,
// remembered options) does not apply to them.
const isPakMod = (mod) => mod?.modType === "pak";
// Whether a game's Mods are Pak Mods.
const usesPak = (game) => !!game?.modLoaders?.some((loader) => loader.id === "pak");

export { isPakMod, usesPak };
