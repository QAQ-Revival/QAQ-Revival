"use strict";

// The names filing a package needs, as plain data: operators by their id, each operator's
// outfits, and the game's story index with its tables where it has been read.
const GAME = "arknights";

function build(index) {
  const catalog = require("../../characters/catalog.cjs");
  const { getOfficialAppearanceSections } = require("../../characters/skins.cjs");
  const operators = {}, sections = {};
  const learn = (id, name) => {
    if (!id || !name || operators[id]) return;
    operators[id] = name;
    sections[name] ||= getOfficialAppearanceSections(name, GAME).map(({ nameZh, name: title, aliases }) => ({ nameZh, name: title, aliases }));
  };
  for (const pair of catalog.getCharacterConfigForGame(GAME).characterNameMap?.pairs || []) {
    for (const alias of [pair.en, ...(pair.aliases || [])]) {
      const id = /^char_\d+_[a-z0-9]+$/i.exec(String(alias))?.[0].toLowerCase();
      if (id) learn(id, catalog.getCharacterMappingEntry(alias, GAME)?.displayName || pair.zh);
    }
  }
  for (const [name, ids] of require("./operators.cjs").extra) for (const id of ids) learn(id, name);
  // The game itself knows operators the catalogue has not been updated for.
  for (const [id, entry] of Object.entries(index?.names?.operators || {})) learn(id, entry.name);
  return { operators, sections, index: index || null };
}

let cached;
// `index` identifies the build: a newer story index, or another catalogue, makes new names.
function context(index) {
  const roster = require("../../characters/catalog.cjs").getCharacterConfigForGame(GAME);
  if (cached?.index !== index || cached?.roster !== roster) cached = { index, roster, value: build(index) };
  return cached.value;
}

module.exports = { build, context };
