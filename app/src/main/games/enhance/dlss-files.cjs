"use strict";

// What a game's own folder says about DLSS, and the DLSS 5 model a user supplies.
const fs = require("node:fs");
const path = require("node:path");
const childProcess = require("node:child_process");
const NAMES = { "nvngx_dlss.dll": "upscaling", "nvngx_dlssd.dll": "rayReconstruction", "nvngx_dlssg.dll": "frameGeneration", "nvngx_dlssnr.dll": "neuralRendering" };
const MODEL = "nvngx_dlssnr.dll";
// Folders of game content. They hold no libraries and most of the files.
const CONTENT = /^(?:content|paks?|streamingassets|persistent|persistentdata|saved|webcaches?|anticheatexpert|crashsight.*|logs?|mods|.*\.app)$/i;
const MAX_DEPTH = 9, MAX_FOLDERS = 4000;

function findDlss(root) {
  const found = {};
  if (!root || !fs.existsSync(root)) return found;
  let level = [root], folders = 0;
  // Breadth first, so the copy the game loads wins over one buried in a backup.
  for (let depth = 0; level.length && depth <= MAX_DEPTH; depth++) {
    const next = [];
    for (const directory of level) {
      if (++folders > MAX_FOLDERS) return found;
      let entries;
      try { entries = fs.readdirSync(directory, { withFileTypes: true }); } catch { continue; }
      for (const entry of entries) {
        const kind = entry.isFile() && NAMES[entry.name.toLowerCase()];
        if (kind) found[kind] ||= path.join(directory, entry.name);
        else if (entry.isDirectory() && !CONTENT.test(entry.name)) next.push(path.join(directory, entry.name));
      }
    }
    level = next;
  }
  return found;
}

function readSignature(file) {
  const powershell = path.join(process.env.SystemRoot || "C:\\Windows", "System32/WindowsPowerShell/v1.0/powershell.exe");
  const script = "$s = Get-AuthenticodeSignature -LiteralPath $env:QAQR_SIGNED_FILE; @{ status = \"$($s.Status)\"; subject = \"$($s.SignerCertificate.Subject)\"; version = \"$((Get-Item -LiteralPath $env:QAQR_SIGNED_FILE).VersionInfo.FileVersionRaw)\" } | ConvertTo-Json -Compress";
  // A module path inherited from PowerShell 7 keeps Windows PowerShell from loading its own security module.
  const env = { ...process.env, QAQR_SIGNED_FILE: file };
  for (const name of Object.keys(env)) if (name.toLowerCase() === "psmodulepath") delete env[name];
  return new Promise((resolve, reject) => childProcess.execFile(powershell, ["-NoProfile", "-NonInteractive", "-EncodedCommand", Buffer.from(script, "utf16le").toString("base64")], {
    windowsHide: true, timeout: 30000, env
  }, (error, stdout) => {
    try { if (error) throw error; resolve(JSON.parse(String(stdout).trim())); } catch (failure) { reject(failure); }
  }));
}
// The model runs inside the game, so only NVIDIA's own file is taken: signed, intact and the right library.
async function inspectModel(file, { signature = readSignature } = {}) {
  const bytes = fs.readFileSync(file);
  if (!bytes.includes(Buffer.from("DLSSNR"))) return { ok: false, reason: "notModel" };
  const signed = await signature(file);
  if (signed.status !== "Valid" || !/(?:^|,\s*)O=NVIDIA Corporation(?:,|$)/i.test(signed.subject || "")) return { ok: false, reason: "notSigned" };
  return { ok: true, version: signed.version || null };
}

module.exports = { findDlss, inspectModel, MODEL };
