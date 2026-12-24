"use strict";

// The NVIDIA driver's own profile of a game: DLSS model, quality and frame generation overrides, the settings the
// NVIDIA App writes. Nothing is loaded into the game. The driver is the only record of a choice, so what is shown is
// always what the next launch gets, whoever changed it last.
const path = require("node:path");
const childProcess = require("node:child_process");

// Identifiers and values from NVIDIA's public NvApiDriverSettings.h.
const SETTINGS = {
  srOverride: 0x10e41e01, srPreset: 0x10e41df3, srMode: 0x10afb768,
  rrOverride: 0x10e41e02, rrPreset: 0x10e41df7, rrMode: 0x10bd9423,
  fgOverride: 0x10e41e03, slOverride: 0x10e41e06,
  fgMode: 0x10308298, fgCount: 0x104d6667, fgTarget: 0x10cf4125
};
const LATEST = 0xffffff, FG_DYNAMIC = 4, TARGET_REFRESH_RATE = 0x01000000;
const PRESETS = { k: 11, l: 12, m: 13 };
const QUALITY = { performance: 0, balanced: 1, quality: 2, game: 3, dlaa: 4, ultra: 5 };
const FIXED = ["2", "3", "4", "5", "6"];
const keyOf = (table, value) => Object.keys(table).find(key => table[key] === value);

// How many frames DLSS shows per rendered one, by generation: RTX 40 doubles, RTX 50 goes up to six.
function gpuGeneration(name) {
  const series = /\bRTX\s*(\d)0\d0\b/i.exec(name || "")?.[1];
  return { series: series ? Number(series) * 10 : 0, maxFrames: series >= "5" ? 6 : series === "4" ? 2 : 1 };
}

// `values`: { name: { value, own } | null }. `own` is set in the game's profile; the rest comes from the global one.
function describe(values) {
  const own = name => values[name]?.own === true, value = name => values[name]?.value;
  const model = () => {
    if (!own("srOverride") && !own("srPreset")) return "inherit";
    if (value("srOverride") !== 1) return "game";
    return value("srPreset") === LATEST ? "latest" : keyOf(PRESETS, value("srPreset")) || "custom";
  };
  const frames = () => {
    if (!own("fgCount") && !own("fgMode")) return "inherit";
    if (value("fgMode") === FG_DYNAMIC) return "dynamic";
    if (!value("fgMode") && !value("fgCount")) return "game";
    const shown = String((value("fgCount") || 0) + 1);
    return !value("fgMode") && FIXED.includes(shown) ? shown : "custom";
  };
  return {
    model: model(),
    quality: own("srMode") ? keyOf(QUALITY, value("srMode")) || "custom" : "inherit",
    frames: frames(),
    // What following the global profile amounts to. The driver only tells while the game has no value of its own.
    global: {
      model: model() !== "inherit" ? null : value("srOverride") !== 1 ? "game" : value("srPreset") === LATEST ? "latest"
        : value("srPreset") ? String.fromCharCode(64 + value("srPreset")) : "game",
      frames: frames() !== "inherit" ? null : value("fgMode") === FG_DYNAMIC ? "dynamic" : value("fgCount") ? String(value("fgCount") + 1) : "game"
    }
  };
}

// The settings a choice writes; null removes one, which hands it back to the global profile.
function changes(change, { maxFrames }) {
  const result = {};
  const put = (names, value) => { for (const name of names) result[name] = value; };
  if (Object.hasOwn(change, "model")) {
    if (change.model === "inherit") put(["srOverride", "srPreset", "rrOverride", "rrPreset"], null);
    else if (change.model === "game") put(["srOverride", "srPreset", "rrOverride", "rrPreset"], 0);
    else {
      const preset = change.model === "latest" ? LATEST : PRESETS[change.model];
      if (!preset) throw Error("Invalid DLSS model");
      put(["srOverride", "rrOverride"], 1);
      // Ray reconstruction has presets of its own; it only ever follows to the latest.
      result.srPreset = preset;
      result.rrPreset = LATEST;
    }
  }
  if (Object.hasOwn(change, "quality")) {
    if (change.quality !== "inherit" && !Object.hasOwn(QUALITY, change.quality)) throw Error("Invalid DLSS quality");
    put(["srMode", "rrMode"], change.quality === "inherit" ? null : QUALITY[change.quality]);
  }
  if (Object.hasOwn(change, "frames")) {
    const { frames } = change;
    if (frames === "inherit") put(["fgOverride", "slOverride", "fgMode", "fgCount", "fgTarget"], null);
    else if (frames === "game") {
      put(["fgMode", "fgCount", "fgTarget"], 0);
      put(["fgOverride", "slOverride"], null);
    } else {
      const dynamic = frames === "dynamic";
      if (dynamic ? maxFrames < 3 : !FIXED.includes(frames) || Number(frames) > maxFrames) throw Error("Unsupported frame generation multiplier");
      // Older games ship a frame generation DLL without the higher multipliers, so the driver's newer one is used.
      put(["fgOverride", "slOverride"], 1);
      result.fgMode = dynamic ? FG_DYNAMIC : 0;
      result.fgCount = dynamic ? 0 : Number(frames) - 1;
      result.fgTarget = dynamic ? TARGET_REFRESH_RATE : 0;
    }
  }
  if (!Object.keys(result).length) throw Error("No driver setting to change");
  return result;
}

const SCRIPT = String.raw`
$ErrorActionPreference = 'Stop'
trap { @{ failed = $_.Exception.GetBaseException().Message } | ConvertTo-Json -Compress; exit 0 }
$cards = @(Get-CimInstance Win32_VideoController | Where-Object { $_.Name -match 'NVIDIA' })
if (-not $cards.Count) { '{"vendor":"other"}'; exit 0 }
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class QaqrDriverProfile {
  [DllImport("nvapi64.dll", EntryPoint = "nvapi_QueryInterface", CallingConvention = CallingConvention.Cdecl)] static extern IntPtr Query(uint id);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int Plain();
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int Create(out IntPtr session);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int Session(IntPtr session);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int Find(IntPtr session, [MarshalAs(UnmanagedType.LPWStr)] string name, out IntPtr profile, IntPtr application);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int Read(IntPtr session, IntPtr profile, uint id, IntPtr setting);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int Write(IntPtr session, IntPtr profile, IntPtr setting);
  [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int Remove(IntPtr session, IntPtr profile, uint id);
  const int SettingSize = 12320, ApplicationSize = 20492;
  static T Get<T>(uint id) {
    IntPtr address = Query(id);
    if (address == IntPtr.Zero) throw new Exception("nvapi " + id.ToString("x8"));
    return Marshal.GetDelegateForFunctionPointer<T>(address);
  }
  static IntPtr Block(int size, int version) {
    IntPtr memory = Marshal.AllocHGlobal(size);
    for (int i = 0; i < size; i += 4) Marshal.WriteInt32(memory, i, 0);
    Marshal.WriteInt32(memory, 0, size | (version << 16));
    return memory;
  }
  static void Check(int status, string step) { if (status != 0) throw new Exception(step + " " + status); }
  // location, value; null when neither the profile nor the global one has the setting.
  static int[] Value(IntPtr session, IntPtr profile, uint id) {
    IntPtr setting = Block(SettingSize, 1);
    try {
      if (Get<Read>(0x73bf8338)(session, profile, id, setting) != 0) return null;
      return new int[] { Marshal.ReadInt32(setting, 4108), Marshal.ReadInt32(setting, 8220) };
    } finally { Marshal.FreeHGlobal(setting); }
  }
  static void Put(IntPtr session, IntPtr profile, uint id, uint value) {
    IntPtr setting = Block(SettingSize, 1);
    try {
      Marshal.WriteInt32(setting, 4100, unchecked((int)id));
      Marshal.WriteInt32(setting, 8220, unchecked((int)value));
      Check(Get<Write>(0x577dd202)(session, profile, setting), "write " + id.ToString("x8"));
    } finally { Marshal.FreeHGlobal(setting); }
  }
  static void Clear(IntPtr session, IntPtr profile, uint id) {
    int[] current = Value(session, profile, id);
    if (current == null || current[0] != 0) return;
    // A setting NVIDIA predefines for the game cannot be deleted, only put back.
    if (Get<Remove>(0xe4a26362)(session, profile, id) != 0) Check(Get<Remove>(0x53f0381e)(session, profile, id), "restore " + id.ToString("x8"));
  }
  static string Text(int[] value) { return value == null ? "-" : value[0] + "," + unchecked((uint)value[1]); }
  public static string Run(string executable, string[] ids, string[] writes, string[] expected) {
    Check(Get<Plain>(0x0150e828)(), "nvapi");
    IntPtr session;
    Check(Get<Create>(0x0694d52e)(out session), "session");
    IntPtr application = Block(ApplicationSize, 4);
    try {
      Check(Get<Session>(0x375dbd6b)(session), "load");
      IntPtr profile;
      if (Get<Find>(0xeee566b2)(session, executable, out profile, application) != 0) return "null";
      if (writes.Length > 0) {
        // Saving stores the whole session, so one that came up without its settings must never be saved.
        for (int i = 0; i < expected.Length; i++) if (Text(Value(session, profile, uint.Parse(ids[i]))) != expected[i]) throw new Exception("incomplete settings");
        foreach (string item in writes) {
          string[] pair = item.Split('=');
          if (pair[1] == "-") Clear(session, profile, uint.Parse(pair[0])); else Put(session, profile, uint.Parse(pair[0]), uint.Parse(pair[1]));
        }
        Check(Get<Session>(0xfcbc7e14)(session), "save");
      }
      var json = new StringBuilder("{");
      foreach (string id in ids) {
        int[] found = Value(session, profile, uint.Parse(id));
        if (json.Length > 1) json.Append(',');
        json.Append('"').Append(id).Append("\":").Append(found == null ? "null" : "[" + found[0] + "," + unchecked((uint)found[1]) + "]");
      }
      return json.Append('}').ToString();
    } finally {
      Marshal.FreeHGlobal(application);
      Get<Session>(0xdad9cff8)(session);
    }
  }
}
'@
$request = $env:QAQR_DRIVER_REQUEST | ConvertFrom-Json
$values = [QaqrDriverProfile]::Run($request.executable, [string[]]@($request.ids), [string[]]@($request.writes), [string[]]@($request.expected))
$card = $cards[0]
"{""vendor"":""nvidia"",""gpu"":$($card.Name | ConvertTo-Json -Compress),""driver"":$($card.DriverVersion | ConvertTo-Json -Compress),""values"":$values}"
`;

function runScript(request) {
  const powershell = path.join(process.env.SystemRoot || "C:\\Windows", "System32/WindowsPowerShell/v1.0/powershell.exe");
  return new Promise((resolve, reject) => childProcess.execFile(powershell, ["-NoProfile", "-NonInteractive", "-EncodedCommand", Buffer.from(SCRIPT, "utf16le").toString("base64")], {
    windowsHide: true, timeout: 20000, maxBuffer: 1024 * 1024, env: { ...process.env, QAQR_DRIVER_REQUEST: JSON.stringify(request) }
  }, (error, stdout) => {
    try {
      if (error) throw Error(error.killed ? "PowerShell timed out" : `PowerShell ${error.code}`);
      const result = JSON.parse(String(stdout).trim().split(/\r?\n/).at(-1));
      if (result.failed) throw Error(result.failed);
      resolve(result);
    } catch (failure) { reject(failure); }
  }));
}
// Windows numbers a driver 32.0.16.2147 that NVIDIA calls 621.47.
function driverVersion(text) {
  const digits = String(text || "").split(".").slice(-2).join("").slice(-5);
  return /^\d{5}$/.test(digits) ? `${digits.slice(0, 3)}.${digits.slice(3)}` : null;
}

function createDriverProfile({ run = runScript } = {}) {
  const ids = Object.values(SETTINGS).map(String);
  // One session in several hundred reports success and holds no setting at all, not even the global ones.
  async function load(executable) {
    const read = () => run({ executable, ids, writes: [], expected: [] });
    const result = await read();
    return result.values && ids.every(id => !result.values[id]) ? read() : result;
  }
  function present(result) {
    if (result.vendor !== "nvidia") return { supported: false, gpu: null, driver: null, profile: null, maxFrames: 1, series: 0 };
    const values = result.values && Object.fromEntries(Object.entries(SETTINGS).map(([name, id]) => {
      const found = result.values[id];
      return [name, found ? { own: found[0] === 0, value: found[1] } : null];
    }));
    return { supported: true, gpu: result.gpu, driver: driverVersion(result.driver), ...gpuGeneration(result.gpu), profile: values ? describe(values) : null };
  }
  return {
    read: async executable => present(await load(executable)),
    async write(executable, change) {
      const attempt = async () => {
        const loaded = await load(executable), before = present(loaded);
        if (!before.profile) throw Error("No driver profile");
        return present(await run({
          executable, ids, expected: ids.map(id => loaded.values[id]?.join() ?? "-"),
          writes: Object.entries(changes(change, before)).map(([name, value]) => `${SETTINGS[name]}=${value === null ? "-" : value}`)
        }));
      };
      const next = await attempt().catch(error => {
        if (!/incomplete settings/.test(error.message)) throw error;
        return attempt();
      });
      // Read back from the driver: a value it did not keep must not be reported as set.
      for (const [name, value] of Object.entries(change)) if (value !== "inherit" && next.profile?.[name] !== value) throw Error(`The driver kept ${name}=${next.profile?.[name]}`);
      return next;
    }
  };
}

module.exports = { createDriverProfile, describe, changes, gpuGeneration, driverVersion, SETTINGS };
