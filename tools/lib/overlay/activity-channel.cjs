'use strict';

const fs = require('node:fs');
const path = require('node:path');
const MARKER = Buffer.from('Local\\QAQR.Activity.v1.%u', 'utf16le');
const capabilities = new Map();


function supportsActivityChannel(root) {
  const file = path.join(root, 'd3d11.dll');
  try {
    const stat = fs.statSync(file);
    const fingerprint = `${stat.ino}:${stat.size}:${stat.mtimeMs}:${stat.ctimeMs}`;
    if (capabilities.get(file)?.fingerprint !== fingerprint) {
      capabilities.set(file, { fingerprint, supported: stat.size <= 32 * 1024 * 1024 && fs.readFileSync(file).includes(MARKER) });
    }
    return capabilities.get(file).supported;
  } catch { return false; }
}
module.exports = { supportsActivityChannel };
