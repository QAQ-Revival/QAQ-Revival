"use strict";

const path = require("path");
const fs = require("fs");
function getIniFiles(dir, fileList = []) {
  const files = fs.readdirSync(dir, {
    withFileTypes: true
  });
  files.forEach(entry => {
    const filePath = path.join(dir, entry.name);
    const isDirectory = entry.isDirectory() || entry.isSymbolicLink() && fs.statSync(filePath).isDirectory();
    if (isDirectory) {
      getIniFiles(filePath, fileList);
    } else {
      if (path.extname(entry.name).toLowerCase() === ".ini") {
        fileList.push(filePath);
      }
    }
  });
  return fileList;
}
async function getIniFilesAsync(dir, fileList = []) {
  const files = await fs.promises.readdir(dir, {
    withFileTypes: true
  });
  for (const entry of files) {
    const filePath = path.join(dir, entry.name);
    let isDirectory = entry.isDirectory();
    if (!isDirectory && entry.isSymbolicLink()) {
      try {
        isDirectory = (await fs.promises.stat(filePath)).isDirectory();
      } catch (_) {
        isDirectory = false;
      }
    }
    if (isDirectory) {
      await getIniFilesAsync(filePath, fileList);
    } else if (path.extname(entry.name).toLowerCase() === ".ini") {
      fileList.push(filePath);
    }
  }
  return fileList;
}

const MANIFEST = "ef-vulkan.mod";
const SCRIPT_FILE = /(\.(ini|efvk|efpart)|[\\/]ef-vulkan\.mod)$/i;
const fileKey = file => path.resolve(file).toLowerCase();

// The native Vulkan runtime reads `entry = X.ini` as X.efvk with its `part`
// files appended. A manifest that names a missing file is rejected there and
// the package falls back to its INI files, so it is ignored here as well.
function readManifest(manifest, available) {
  let text;
  try { text = fs.readFileSync(manifest, "utf8"); } catch (_) { return null; }
  const dir = path.dirname(manifest);
  const entries = [];
  for (const raw of text.replace(/^\uFEFF/, "").split(/\r?\n/)) {
    const line = raw.split(";")[0].trim();
    const match = line.match(/^(entry|part)\s*=\s*(.+)$/i);
    if (!match) continue;
    const target = path.resolve(dir, match[2].trim());
    if (match[1].toLowerCase() === "entry") {
      if (path.extname(target).toLowerCase() !== ".ini") return null;
      const efvk = available.get(fileKey(target.slice(0, -4) + ".efvk"));
      if (!efvk) return null;
      entries.push({ file: efvk, parts: [], logical: target });
    } else {
      const part = available.get(fileKey(target));
      if (!entries.length || !part) return null;
      entries[entries.length - 1].parts.push(part);
    }
  }
  return entries;
}

// Scripts a loader reads from these files: native entries first (.efvk and
// parts), INI files as the fallback for whatever no valid manifest replaces.
function selectScripts(files) {
  const available = new Map(files.map(file => [fileKey(file), file]));
  const replaced = new Set();
  const scripts = [];
  for (const file of files) {
    if (path.basename(file).toLowerCase() !== MANIFEST) continue;
    for (const entry of readManifest(file, available) || []) {
      replaced.add(fileKey(entry.logical));
      scripts.push(entry);
    }
  }
  for (const file of files) {
    if (path.extname(file).toLowerCase() === ".ini" && !replaced.has(fileKey(file))) scripts.push({ file, parts: [], logical: file });
  }
  return scripts.sort((a, b) => a.file.localeCompare(b.file));
}
function collectScriptFiles(dir, fileList = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const filePath = path.join(dir, entry.name);
    const isDirectory = entry.isDirectory() || entry.isSymbolicLink() && fs.statSync(filePath).isDirectory();
    if (isDirectory) collectScriptFiles(filePath, fileList);
    else if (SCRIPT_FILE.test(filePath)) fileList.push(filePath);
  }
  return fileList;
}
function getModScripts(dir) {
  return selectScripts(collectScriptFiles(dir));
}
function readScript(script, read = file => fs.readFileSync(file, "utf8")) {
  return [script.file, ...script.parts].map(file => read(file).replace(/^\uFEFF/, "")).join("\n");
}
module.exports = {
  getIniFiles,
  getIniFilesAsync,
  getModScripts,
  isScriptFile: file => SCRIPT_FILE.test(file),
  readScript,
  selectScripts
};
