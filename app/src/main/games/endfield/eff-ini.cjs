"use strict";

// Single values of EFF's eff.ini, read and written in place.

// Changes one [Hotkeys] value in place and leaves every other line of eff.ini as it was.
function writeEffValue(text, key, value) {
  const eol = text.includes("\r\n") ? "\r\n" : "\n", bom = text.startsWith("﻿") ? "﻿" : "";
  const lines = text.replace(/^﻿/, "").split(/\r?\n/);
  let section = "", last = -1, found = false;
  for (let i = 0; i < lines.length && !found; i++) {
    const line = lines[i].trim();
    if (line.startsWith("[") && line.endsWith("]")) {
      if (section === "hotkeys") break;
      section = line.slice(1, -1).trim().toLowerCase();
      if (section === "hotkeys") last = i;
    } else if (section === "hotkeys" && line) {
      if (!line.startsWith(";") && !line.startsWith("#") && line.slice(0, line.indexOf("=")).trim().toLowerCase() === key) {
        lines[i] = `${key}=${value}`;
        found = true;
      } else last = i;
    }
  }
  if (!found && last >= 0) lines.splice(last + 1, 0, `${key}=${value}`);
  else if (!found) {
    while (lines.length && !lines.at(-1).trim()) lines.pop();
    lines.push(...(lines.length ? [""] : []), "[Hotkeys]", `${key}=${value}`, "");
  }
  return bom + lines.join(eol);
}
// eff.ini [Hotkeys] menu_only: Mods' own keys stop responding and only the Ins panel and the control pipe change them.
function menuOnly(text) {
  let section = "";
  for (const raw of text.replace(/^\uFEFF/, "").split(/\r?\n/)) {
    const line = raw.trim();
    if (line.startsWith("[") && line.endsWith("]")) section = line.slice(1, -1).trim().toLowerCase();
    else if (section === "hotkeys" && line.includes("=") && line.slice(0, line.indexOf("=")).trim().toLowerCase() === "menu_only") {
      return /^(?:true|1)$/i.test(line.slice(line.indexOf("=") + 1).trim());
    }
  }
  return false;
}
module.exports = { writeEffValue, menuOnly };
