"use strict";

const fs = require("node:fs");
const crypto = require("node:crypto");
function fileHash(file) {
  try {
    return crypto.createHash("sha256").update(fs.readFileSync(file)).digest("hex");
  } catch {
    return null;
  }
}
module.exports = { fileHash };
