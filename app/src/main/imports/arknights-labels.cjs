"use strict";

const fs = require("node:fs");
const path = require("node:path");
const labels = require("../mods/arknights-import-labels.cjs");
const store = require("../mods/store.cjs");

// Only inspect a private, link-checked import stage. An ordinary author's
// tags.json is left alone even if its title, date or notes match an old import.
function importRule(payload, destination) {
  const read = name => {
    const file = path.join(payload, name);
    const stat = fs.lstatSync(file, { throwIfNoEntry: false });
    if (stat?.isFile() && stat.size <= 8 * 1024 * 1024) return fs.readFileSync(file);
    return null;
  };
  try {
    const tags = read("tags.json");
    if (!tags) return null;
    const author = JSON.parse(tags);
    if (!labels.knownBatch(author)) return null;
    const document = name => JSON.parse(read(name) || "null");
    const manifest = document(".qaqr-resources.json");
    if (manifest?.schemaVersion !== 1 || !Array.isArray(manifest.resources)) return null;
    // A name supplied for a new installation may be a deliberate edit. Only
    // the offline migration has the original install record for name changes.
    return labels.decide({
      author, sourceHash: store.digest(tags), name: labels.folderName(destination),
      source: document(".qaqr-source.json"), ownership: document(".qaqr-import-owned.json"),
      conversion: document(".qaqr-conversion.json"), resources: manifest.resources
    });
  } catch { return null; } // Incomplete provenance never justifies hiding anything.
}

module.exports = { importRule };
