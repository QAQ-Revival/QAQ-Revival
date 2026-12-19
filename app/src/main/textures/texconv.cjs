"use strict";

// The texture conversion backend for optimize.cjs: Microsoft's texconv from DirectXTex, shipped in runtime-resources.
// It is run only when its SHA-256 matches the release below.
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const childProcess = require("node:child_process");

// microsoft/DirectXTex release "dec2026", texconv.exe file version 2026.12.15.2, MIT (runtime-resources/LICENSE-DirectXTex.txt).
// Upgrading means replacing runtime-resources/texconv.exe and updating both values here together.
const TEXCONV = Object.freeze({
  version: "2026.12.15.2",
  sha256: "0b45ededa2cd2ef99e90bdbbc4c201ed96e1cf6497ce188c8a6aedca91f7fa3c"
});

// Formats texconv may encode on the GPU; on a failed GPU run these are retried with the CPU codec.
const GPU_FORMATS = /^(BC6H|BC7)_/;
const MIN_TIMEOUT_MS = 2 * 60 * 1000;
// Time allowed per million output pixels on top of the minimum, sized for the CPU BC7 codec.
const MS_PER_MEGAPIXEL = 15 * 1000;

const sha256 = file => crypto.createHash("sha256").update(fs.readFileSync(file)).digest("hex");

// The arguments for one conversion. Format names carry sRGB: an _SRGB source keeps _SRGB, so texconv neither adds
// nor removes a gamma step, and no -srgb flag is passed. Output always gets the DX10 header so the format read back
// is exactly the one requested. Alpha is filtered separately because Mods keep masks and data in it.
function texconvArgs({ input, outputDir, format, width, height, mips, gpu = true }) {
  return [
    "-nologo", "-y", "-dx10", "-sepalpha",
    "-f", format, "-w", String(width), "-h", String(height), "-m", String(mips),
    ...(gpu ? [] : ["-nogpu"]),
    "-o", outputDir, "--", input
  ];
}

const timeoutFor = ({ width, height }) => MIN_TIMEOUT_MS + Math.ceil(width * height / 1e6) * MS_PER_MEGAPIXEL;

// Runs texconv once. Resolves after it exits with 0; rejects after the process is gone on failure, timeout or cancel.
function runOnce(executable, args, { signal, timeoutMs, onChild }) {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) return reject(Object.assign(Error("canceled"), { canceled: true }));
    const child = childProcess.spawn(executable, args, { windowsHide: true, shell: false, stdio: ["ignore", "pipe", "pipe"] });
    onChild?.(child);
    let output = "", stop = null;
    const collect = chunk => { output = (output + chunk.toString()).slice(-4000); };
    child.stdout.on("data", collect);
    child.stderr.on("data", collect);
    const end = reason => {
      if (stop) return;
      stop = reason;
      child.kill();
    };
    const onAbort = () => end("canceled");
    signal?.addEventListener("abort", onAbort, { once: true });
    const timer = setTimeout(() => end("timeout"), timeoutMs);
    child.on("error", error => {
      stop ||= "spawn";
      output += error.message;
      // A process that never started has nothing to wait for.
      if (!child.pid) {
        clearTimeout(timer);
        signal?.removeEventListener("abort", onAbort);
        reject(Error(`texconv: ${error.message}`));
      }
    });
    child.on("close", code => {
      clearTimeout(timer);
      signal?.removeEventListener("abort", onAbort);
      if (stop === "canceled") return reject(Object.assign(Error("canceled"), { canceled: true }));
      if (stop === "timeout") return reject(Error("timeout"));
      if (code === 0 && !stop) return resolve(output);
      reject(Object.assign(Error(`texconv ${code ?? stop}: ${output.trim().split(/\r?\n/).slice(-3).join(" ")}`), { retryable: true }));
    });
  });
}

// executable: path of texconv.exe. expected: the pinned release (overridable only for tests).
function createTexconvBackend({ executable, expected = TEXCONV, onChild } = {}) {
  let verified = null;
  // Hashes again whenever the file's size or time changes.
  function verify() {
    let stat;
    try {
      stat = fs.statSync(executable);
    } catch {
      return "missing";
    }
    const stamp = `${stat.size}:${stat.mtimeMs}`;
    if (verified?.stamp !== stamp) verified = { stamp, ok: sha256(executable) === expected.sha256 };
    return verified.ok ? null : "checksum";
  }
  return {
    id: "texconv",
    label: `texconv ${expected.version}`,
    async probe() {
      const problem = executable ? verify() : "missing";
      return problem ? { available: false, reason: problem } : { available: true };
    },
    // Writes `output` only; the input is read. texconv names its output after the input, so it writes into a
    // private folder beside `output` and the result is moved into place.
    async convert({ input, output, format, width, height, mips, signal }) {
      const problem = verify();
      if (problem) throw Error(problem);
      const outputDir = `${output}.texconv`;
      await fs.promises.rm(outputDir, { recursive: true, force: true });
      await fs.promises.mkdir(outputDir, { recursive: true });
      try {
        const job = { input, outputDir, format, width, height, mips };
        const options = { signal, timeoutMs: timeoutFor(job), onChild };
        try {
          await runOnce(executable, texconvArgs(job), options);
        } catch (error) {
          if (!error.retryable || !GPU_FORMATS.test(format)) throw error;
          await runOnce(executable, texconvArgs({ ...job, gpu: false }), options);
        }
        const produced = path.join(outputDir, `${path.basename(input, path.extname(input))}.dds`);
        await fs.promises.rename(produced, output);
      } finally {
        await fs.promises.rm(outputDir, { recursive: true, force: true });
      }
    }
  };
}

module.exports = { TEXCONV, createTexconvBackend, texconvArgs, timeoutFor };
