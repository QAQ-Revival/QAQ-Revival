"use strict";

const fs = require("node:fs/promises");
const path = require("node:path");
const iconv = require("iconv-lite");
const { spawn } = require("node:child_process");
const label = /(?:解[压壓](?:密)?[码碼]|密[码碼]|口令|\b(?:password|passcode|pwd))[\s_:=：为為是-]+(?:["“]([^"”\r\n]{1,128})["”]|([^\s,，;；。】\])）]{1,128}))/gi;
const note = /^(?:readme.*|password|pwd|解[压壓].*|密[码碼]|必[读讀]|[说說]明)(?:\.txt|\.md)?$/i;
function decode(data) {
  const utf8 = data.toString("utf8");
  return utf8.includes("\ufffd") ? iconv.decode(data, "gb18030") : utf8;
}

// The packaged reader can stream an unencrypted note even when the actual
// bundle needs a password. Close stdin, bound output and never extract it to disk.
function embeddedNotes(file) {
  return new Promise(resolve => {
    const proc = spawn(require("./zip.cjs").get7zaPath(),
      ["x", "-so", "-y", "-r", file, "*.txt", "*.md", "README"], {
        windowsHide: true, stdio: ["ignore", "pipe", "ignore"], timeout: 5000,
      });
    const chunks = [];
    let length = 0;
    proc.stdout.on("data", bytes => {
      length += bytes.length;
      if (length <= 32768) chunks.push(bytes);
      else proc.kill();
    });
    proc.on("error", () => resolve(""));
    proc.on("close", () => resolve(decode(Buffer.concat(chunks))));
  });
}

// Only inspect explicit password hints when extraction asks for a password.
// Read the ZIP comment from the tail without buffering the entire archive.
async function supplied(file) {
  const values = new Set();
  function parse(text, single = false) {
    text = text.trim();
    const matches = [...text.matchAll(label)];
    if (!matches.length && single && /^\S{1,128}$/.test(text) && !text.includes("://")) values.add(text);
    for (const match of matches) values.add(match[1] || match[2]);
  }
  const stem = path.basename(file, path.extname(file));
  parse(stem);
  if (/\.zip$/i.test(file)) {
    const handle = await fs.open(file, "r");
    try {
      const { size } = await handle.stat();
      const tail = Buffer.alloc(Math.min(size, 65557));
      await handle.read(tail, 0, tail.length, size - tail.length);
      const i = tail.lastIndexOf(Buffer.from([80, 75, 5, 6]));
      if (i >= 0 && i + 22 <= tail.length && i + 22 + tail.readUInt16LE(i + 20) === tail.length)
        parse(decode(tail.subarray(i + 22)));
    } finally { await handle.close(); }
  }
  if (/\.(zip|7z)$/i.test(file)) parse(await embeddedNotes(file));
  // Only named sidecars of this package; no recursive scan of the user's disk.
  const dir = path.dirname(file);
  for (const name of [stem + ".txt", "README.txt", "README.md", "密码.txt", "解压密码.txt", "password.txt"]) {
    const filename = path.join(dir, name);
    try {
      const stat = await fs.lstat(filename);
      if (!stat.isFile() || stat.size > 32768) continue;
      const text = decode(await fs.readFile(filename));
      if (!text.includes("\0")) parse(text, note.test(name) || name === stem + ".txt");
    } catch { /* A missing note just leaves manual entry available. */ }
  }
  return [...values].slice(0, 8);
}

module.exports = { supplied };
