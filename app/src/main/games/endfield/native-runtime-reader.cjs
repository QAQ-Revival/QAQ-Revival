'use strict';

const fs = require('node:fs/promises');
const path = require('node:path');
const { createHash } = require('node:crypto');
const { scan, snapshot } = require('./native-runtime.cjs');

const CHUNK = 64 * 1024, BUDGET = 8 * 1024 * 1024;
const identity = s => [s.dev, s.ino, s.birthtimeNs].join('/');
const stamp = s => [s.size, s.mtimeNs, s.ctimeNs].join('/');

async function block(file, position, length) {
  const bytes = Buffer.allocUnsafe(length);
  let n = 0;
  while (n < length) {
    const { bytesRead } = await file.read(bytes, n, length - n, position + n);
    if (!bytesRead) throw Error('short read');
    n += bytesRead;
  }
  return bytes;
}

// The runtime truncates the same filename on launch. A larger size and the
// same inode alone do not establish an append. Keep only an in-memory guard
// for the header and the previous boundary, never log text or a path.
async function guard(file, offset) {
  if (!offset) return null;
  const hash = createHash('sha256');
  hash.update(await block(file, 0, Math.min(96, offset)));
  if (offset > 96) {
    const n = Math.min(256, offset - 96);
    hash.update(await block(file, offset - n, n));
  }
  return hash.digest('hex');
}

// One reader per EFMI service. Nothing is read by the regular update poll.
function createRuntimeReader(io = fs) {
  let cache, pending;

  async function read(root, complete) {
    const file = path.join(root, 'ef-vulkan.log');
    const info = await io.lstat(file, { bigint: true });
    const size = Number(info.size);
    if (!info.isFile() || !Number.isSafeInteger(size) || !size) return null;
    const id = identity(info), updated = stamp(info);
    const prior = cache?.id === id ? cache : null;
    if (prior?.updated === updated && !prior.partial) return prior;

    const handle = await io.open(file, 'r');
    try {
      const actual = await handle.stat({ bigint: true });
      if (!actual.isFile() || id !== identity(actual) || actual.size < info.size) return null;
      let cursor = null;
      if (prior && (prior.updated === updated || size > prior.size) &&
          prior.guard === await guard(handle, prior.cursor.offset)) cursor = prior.cursor;
      // Explicit checks read up to the initial size, yielding to the event
      // loop between chunks. Newer appends wait for the next request.
      let remaining = complete ? size : BUDGET - 2 * (96 + 256);
      let partial = true;
      while (remaining > 0) {
        const start = cursor?.offset || 0;
        const length = Math.min(CHUNK, remaining, size - start);
        if (!length) { partial = false; break; }
        const bytes = await block(handle, start, length);
        cursor = scan(bytes, cursor);
        // scan() may rewind to the beginning of a partial line. A
        // complete snapshot must account for those overlapping bytes.
        remaining = complete ? size - cursor.offset : remaining - length;
        if (start + length === size) { partial = false; break; }
        if (cursor.offset === start) break;
      }
      const checkpoint = await guard(handle, cursor.offset);
      const final = await handle.stat({ bigint: true });
      if (final.size < info.size || (final.size === info.size && stamp(final) !== updated)) return null;
      return { id, updated, size, partial, cursor, guard: checkpoint };
    } finally {
      await handle.close();
    }
  }

  return async function inspect(root, local, manifest, { complete = false } = {}) {
    if (local?.backend !== 'vulkan-native' || !root) return null;
    // Closing and reopening the panel can overlap an in-flight request.
    // Keep the directory only for the lifetime of this one read.
    if (pending?.root !== root) {
      const task = { root, value: read(root, complete).catch(() => null) };
      pending = task;
      task.value.then(value => {
        if (pending === task) { cache = value; pending = null; }
      });
    }
    const current = await pending.value;
    return snapshot(local, manifest, current?.cursor, current?.partial ?? false);
  };
}

module.exports = { createRuntimeReader };
