"use strict";
const path = require("node:path");
function getDataRoot() {
  if (!process.env.QAQR_DATA_DIR) throw Error("Supply the data directory before opening the database");
  return path.resolve(process.env.QAQR_DATA_DIR);
}
const IMPORTERS = Object.freeze({ endfield: "EFMI", "genshin-impact": "GIMI", "zzz": "ZZMI", "wuthering-waves": "WWMI", "honkai-star-rail": "SRMI" });
module.exports = { IMPORTERS, getDataRoot };
