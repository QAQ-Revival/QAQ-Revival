"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { Readable } = require("node:stream");
const { pipeline } = require("node:stream/promises");
const fsp = fs.promises;
const managerFile = /^manager-(\d{4}-\d\d-\d\d)\.log$/;
const header = /^\[(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d(?:\.\d{3})?)\] \[(INFO|WARN|ERROR)\] (.*)$/;
const areas = ["import", "mod", "settings", "game", "system"];
const choices = [0, 3, 7, 30];

function dayStamp(date) {
  return [date.getFullYear(), String(date.getMonth() + 1).padStart(2, "0"), String(date.getDate()).padStart(2, "0")].join("-");
}

// Older logs include multiline stack traces. Read from the tail and decode
// UTF-8 only once a complete line is available.
async function* reverseLines(file) {
  const handle = await fsp.open(file, "r");
  try {
    let end = (await handle.stat()).size;
    let tail = Buffer.alloc(0);
    while (end) {
      const size = Math.min(65536, end);
      const buffer = Buffer.allocUnsafe(size);
      end -= size;
      const { bytesRead } = await handle.read(buffer, 0, size, end);
      let stop = bytesRead;
      for (let i = stop - 1; i >= 0; i--) {
        if (buffer[i] !== 10) continue;
        const bytes = buffer.subarray(i + 1, stop);
        if (bytes.length || tail.length) yield Buffer.concat([bytes, tail]).toString("utf8").replace(/\r$/, "");
        tail = Buffer.alloc(0);
        stop = i;
      }
      tail = Buffer.concat([buffer.subarray(0, stop), tail]);
    }
    if (tail.length) yield tail.toString("utf8").replace(/\r$/, "");
  } finally {
    await handle.close();
  }
}

async function* entries(file) {
  const body = [];
  for await (const line of reverseLines(file)) {
    const fields = header.exec(line);
    if (!fields) { body.push(line); continue; }
    const [, stamp, level, text] = fields;
    const area = areas.find(key => text.startsWith("[" + key + "] ")) || "system";
    const title = text.replace(/^\[(import|mod|settings|game|system)\] /, "");
    yield { time: Date.parse(stamp.replace(" ", "T") + "Z"), level, area, title, detail: body.reverse().join("\n") };
    body.length = 0;
  }
}

function createHistory(directory, now = () => new Date()) {
  const preference = path.join(directory, "retention.json");
  let days = 7;
  let day = dayStamp(now());
  let waiting = [];
  let scheduled = false;
  let writes = Promise.resolve();
  const serialize = job => {
    const next = writes.then(job);
    writes = next.catch(error => console.error("Manager log:", error.message));
    return next;
  };
  async function files() {
    const list = await fsp.readdir(directory, { withFileTypes: true });
    return list.filter(x => x.isFile() && managerFile.test(x.name)).map(x => x.name).sort().reverse();
  }
  async function prune() {
    if (days === 0) return;
    const oldest = new Date(now());
    oldest.setDate(oldest.getDate() - days + 1);
    const before = "manager-" + dayStamp(oldest) + ".log";
    for (const name of await files()) if (name < before) await fsp.unlink(path.join(directory, name));
  }
  function flush() {
    if (!waiting.length) return writes;
    const batch = waiting;
    waiting = [];
    const target = path.join(directory, "manager-" + day + ".log");
    serialize(() => fsp.appendFile(target, batch.join(""), "utf8"));
    return writes;
  }
  function append(text) {
    const today = dayStamp(now());
    if (day !== today) {
      flush();
      day = today;
      serialize(prune);
    }
    waiting.push(text + "\n");
    if (!scheduled) {
      scheduled = true;
      setImmediate(() => { scheduled = false; flush(); });
    }
  }
  async function* matching({ area, level, query } = {}) {
    const needle = String(query || "").trim().toLowerCase();
    for (const name of await files()) {
      for await (const entry of entries(path.join(directory, name))) {
        if (area && area !== entry.area || level && level !== entry.level) continue;
        if (needle && !(entry.title + "\n" + entry.detail + "\n" + entry.area).toLowerCase().includes(needle)) continue;
        yield entry;
      }
    }
  }
  return {
    initialize() {
      fs.mkdirSync(directory, { recursive: true });
      try {
        const saved = JSON.parse(fs.readFileSync(preference, "utf8"));
        if (choices.includes(saved.days)) days = saved.days;
      } catch (error) {
        if (error.code !== "ENOENT") days = 0;
      }
      day = dayStamp(now());
      serialize(prune);
    },
    append,
    flush,
    async list(filter = {}) {
      await flush();
      const offset = Math.max(0, Number(filter.offset) || 0);
      const rows = [];
      let n = 0;
      for await (const entry of matching(filter)) {
        if (n++ < offset) continue;
        if (rows.length >= 100) return { rows, more: true, days };
        rows.push(entry);
      }
      return { rows, more: false, days };
    },
    setRetention(value) {
      if (!choices.includes(value)) throw Error("Invalid log retention");
      return serialize(async () => {
        await fsp.writeFile(preference, JSON.stringify({ days: value }), "utf8");
        days = value;
        await prune();
        return { days };
      });
    },
    clear() {
      flush();
      return serialize(async () => {
        for (const name of await files()) await fsp.unlink(path.join(directory, name));
      });
    },
    async export(filter, destination) {
      await flush();
      if (path.dirname(path.resolve(destination)).toLowerCase() === path.resolve(directory).toLowerCase()) throw Error("Choose a location outside the log directory");
      let count = 0;
      async function* lines() {
        yield "\uFEFF";
        for await (const entry of matching(filter)) {
          yield new Date(entry.time).toISOString() + " [" + entry.level + "] [" + entry.area + "] " + entry.title + "\n" + entry.detail + "\n\n";
          count++;
        }
      }
      await pipeline(Readable.from(lines()), fs.createWriteStream(destination));
      return { count };
    },
  };
}
module.exports = { createHistory };
