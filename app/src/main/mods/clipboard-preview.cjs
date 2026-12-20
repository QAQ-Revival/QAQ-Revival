"use strict";

const i18n = require("../../shared/i18n/core.cjs");
const MAX_BYTES = 64 * 1024 * 1024;
const ENCODE_TIMEOUT_MS = 15_000;
const PNG = Buffer.from("89504e470d0a1a0a", "hex");
const invalid = () => Error(i18n.t("backend.ipc.mods.invalidImageData"));

function format(bytes) {
  if (!bytes?.length || bytes.length > MAX_BYTES) return null;
  if (bytes.subarray(0, 8).equals(PNG)) return "png";
  if (bytes[0] === 0xff && bytes[1] === 0xd8) return "jpeg";
  if (bytes.toString("latin1", 0, 2) === "BM") return "bmp";
  if (bytes.length >= 14 && /^GIF8[79]a$/.test(bytes.toString("latin1", 0, 6)) && bytes.at(-1) === 0x3b) return "gif";
  if (bytes.length >= 20 && bytes.toString("latin1", 0, 4) === "RIFF" && bytes.readUInt32LE(4) + 8 === bytes.length &&
      /^WEBPVP8[ LX]$/.test(bytes.toString("latin1", 8, 16))) return "webp";
  return null;
}
function animatedPng(bytes) {
  // APNG's animation control chunk precedes the first image. Don't search inside pixel data.
  for (let at = 8; at + 12 <= bytes.length; ) {
    const size = bytes.readUInt32BE(at), chunk = bytes.toString("latin1", at + 4, at + 8);
    if (chunk === "IDAT") return false;
    if (chunk === "acTL" && size === 8 && at + 20 <= bytes.length) return true;
    at += size + 12;
  }
  return false;
}

function fromDataUrl(url) {
  if (typeof url !== "string" || url.length > Math.ceil(MAX_BYTES / 3) * 4 + 64) throw invalid();
  const match = /^data:image\/(png|apng|jpe?g|webp|gif|bmp);base64,([a-z0-9+/]+={0,2})$/i.exec(url);
  if (!match) throw Error(i18n.t("backend.ipc.mods.unsupportedImageFormat"));
  const bytes = Buffer.from(match[2], "base64");
  const mime = match[1].toLowerCase().replace(/^jpg$/, "jpeg").replace(/^apng$/, "png");
  if (format(bytes) !== mime) throw invalid();
  return bytes;
}

function fromClipboard(clipboard) {
  // readImage exposes just one bitmap. Prefer original animated formats if the source offers them.
  const formats = clipboard.availableFormats();
  for (const mime of ["gif", "webp", "apng", "png"]) {
    const name = formats.find(value => [mime, "image/" + mime].includes(value.toLowerCase()));
    if (!name) continue;
    let bytes;
    try { bytes = clipboard.readBuffer(name); }
    catch { continue; } // Some native formats are only exposed as a bitmap.
    if (format(bytes) === (mime === "apng" ? "png" : mime)) return bytes;
  }
  const image = clipboard.readImage();
  return image.isEmpty() ? null : image.toPNG();
}

// Executed in a blank, sandboxed Chromium view. The only input is a data URL rebuilt from
// whitelisted image bytes. No page, preload, file access or clipboard access is needed here.
async function toWebP(source, preserve) {
  const image = new globalThis.Image();
  image.src = source;
  await image.decode();
  const { naturalWidth: width, naturalHeight: height } = image;
  if (!width || !height || width * height > 64 * 1024 * 1024) return null;
  if (preserve) return true; // Decode for validation, without flattening or re-encoding.
  const canvas = globalThis.document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  canvas.getContext("2d", { alpha: true }).drawImage(image, 0, 0);
  return canvas.toDataURL("image/webp", 0.92);
}

async function encode(bytes, WebContentsView) {
  const mime = format(bytes);
  if (!mime) throw invalid();
  const preserve = mime === "gif" || mime === "webp" || (mime === "png" && animatedPng(bytes));
  // An unattached view needs offscreen rendering as well as unthrottled background work
  // for image.decode() to finish when the manager is hidden.
  const view = new WebContentsView({ webPreferences: {
    sandbox: true, contextIsolation: true, nodeIntegration: false,
    offscreen: true, backgroundThrottling: false
  } });
  const contents = view.webContents;
  // A single deadline covers loading and encoding so one hung view cannot block later pastes.
  const timedOut = Error(i18n.t("common.errors.timeout"));
  let timer;
  const deadline = new Promise((_, reject) => {
    timer = setTimeout(() => reject(timedOut), ENCODE_TIMEOUT_MS);
  });
  try {
    await Promise.race([contents.loadURL("about:blank"), deadline]);
    const source = "data:image/" + mime + ";base64," + bytes.toString("base64");
    const code = "(" + toWebP.toString() + ")(" + JSON.stringify(source) + ", " + preserve + ")";
    const result = await Promise.race([contents.executeJavaScriptInIsolatedWorld(1001, [{ code }]), deadline]);
    if (preserve && result === true) return { bytes, ext: "." + mime };
    // Canvas falls back to PNG when an encoder is unavailable. Never label those bytes WebP.
    if (!result?.startsWith("data:image/webp;base64,")) throw invalid();
    return { bytes: fromDataUrl(result), ext: ".webp" };
  } catch (error) {
    throw error === timedOut ? error : invalid();
  } finally {
    clearTimeout(timer);
    if (!view.webContents.isDestroyed()) view.webContents.close();
  }
}

module.exports = { fromDataUrl, fromClipboard, encode };
