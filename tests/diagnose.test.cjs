"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { createHash } = require("node:crypto");
const AdmZip = require("../app/node_modules/adm-zip");
const { main } = require("../tools/diagnose.cjs");
const { loaderCapabilities } = require("../app/src/main/system/diagnostic-capabilities.cjs");
const { cameraSettings } = require("../app/src/main/games/endfield/native-camera.cjs");
const { nativeOptions } = require("../app/src/main/games/endfield/native-settings.cjs");
const { EFMR_MARK, VULKAN_MARK } = require("../app/src/main/install/mi-forks.cjs");

const secret = "PrivateSample_123456";
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
function dll(revision, marker = EFMR_MARK) {
  const fixed = Buffer.alloc(24);
  fixed.writeUInt32LE(0xfeef04bd);
  fixed.writeUInt32LE(0x10001, 8);
  fixed.writeUInt32LE(revision, 12);
  fixed.writeUInt32LE(0x20000, 16);
  fixed.writeUInt32LE(35 * 65536 + revision, 20);
  return Buffer.concat([fixed, marker]);
}

function fixture(t) {
  const parent = path.resolve(__dirname, "../test-results");
  fs.mkdirSync(parent, { recursive: true });
  const root = fs.mkdtempSync(path.join(parent, "diagnose-"));
  t.after(() => {
    assert.equal(path.dirname(fs.realpathSync(root)), fs.realpathSync(parent));
    fs.rmSync(root, { recursive: true, force: true });
  });
  const at = name => path.join(root, name);
  function write(name, value) {
    fs.mkdirSync(path.dirname(at(name)), { recursive: true });
    fs.writeFileSync(at(name), typeof value === "string" || Buffer.isBuffer(value) ? value : JSON.stringify(value));
  }
  const env = { QAQR_USER_DATA: at("profile"), QAQR_DATA_DIR: at("store") };
  function run(args = [], exitCode = 0) {
    const output = [];
    assert.equal(main(["--install", root, ...args], env, line => output.push(line)), exitCode);
    assert.equal(output.length, 1);
    assert.ok(!output[0].includes(root) && !output[0].includes(secret));
    return args.includes("--json") ? JSON.parse(output[0]) : output[0];
  }
  function pack(dir, source, files, extra) {
    for (const [file, data] of Object.entries(files)) write(dir + "/" + file, data);
    write(dir + "/component.json", { source: "https://github.com/QAQ-Revival/" + source,
      files: Object.fromEntries(Object.entries(files).map(([file, data]) => [file, sha(data)])), ...extra });
  }
  function efmr(revision, commit, downloaded = false) {
    const dir = downloaded ? "store/Components/efmr/" + commit : "local-components/efmr";
    pack(dir, "EFMR", { "efmr.dll": dll(revision), "EFMRLoader.exe": "loader" },
      { sourceCommit: commit, version: "1.1.0." + revision, vendor: "nvidia", backend: "vulkan-native", private: secret });
  }
  write("resources/app/package.json", { version: "1.3.0" });
  write("resources/app/out/main/index.js", "throw Error('must not load installed code')");
  write("QAQ-Revival.exe", "stub");
  return { root, at, write, run, pack, efmr };
}

test("a legacy executable is sufficient only in a legacy installation", t => {
  const { write, run, at } = fixture(t);
  const executable = () => run(["--json"]).manager.executable;
  assert.equal(executable(), true);
  write("release-manifest.json", { files: { "Mira.exe": {}, "QAQ-Revival.exe": {} } });
  assert.equal(executable(), false);
  write("Mira.exe", "main");
  fs.unlinkSync(at("QAQ-Revival.exe"));
  assert.equal(executable(), true);
});

test("offline diagnostics identify XXMI builds under either organization and reject unrelated forks", t => {
  const { write, run } = fixture(t);
  write("profile/config.json", { games: [{ id: "endfield" }] });
  write("store/XXMI/EFMI/d3dx.ini", "");
  for (const name of ["Mira-Tools", "QAQ-Revival", "unrelated"]) {
    write("store/XXMI/EFMI/d3d11.dll", Buffer.from(name + "/XXMI-Libs-Package", "utf16le"));
    const { backend, fork } = run(["--json"]).loaders.efmi;
    assert.deepEqual([backend, fork], name === "unrelated" ? [null, null] : ["dx11", true]);
  }
});

test("offline report separates selected package, disk files, last log, and launch switches", t => {
  const { write, run, efmr } = fixture(t);
  efmr(253, "a".repeat(40));
  efmr(261, "b".repeat(40), true);
  write("profile/config.json", { activeGameId: "endfield", games: [{ id: "endfield", primaryLoader: "efmr" }] });
  write("store/EFMR/efmr.dll", dll(253));
  write("store/EFMR/EFMRLoader.exe", "loader");
  write("store/EFMR/efmr-hdr.ini", "[hdr]\nenabled=on\n");
  write("store/EFMR/efmr.log", "EFMR ready 1.1.0.252 123456789abc\r\n" + secret);
  write("store/EFF/eff.dll", dll(14, Buffer.from("EFF_ExternalData_v1")));
  write("store/EFF/disabled", "");
  const { manager, components, loaders, findings } = run(["--json"]);
  assert.equal(manager.version, "1.3.0");
  assert.equal(components.efmr.origin, "downloaded");
  assert.equal(loaders.efmr.packageVersion, "1.1.0.261");
  assert.equal(loaders.efmr.version, "1.1.0.253");
  assert.equal(loaders.efmr.build, null);
  assert.equal(loaders.efmr.versionMatchesPackage, false);
  assert.equal(loaders.efmr.runtimeMatchesPackage, false);
  assert.equal(loaders.efmr.loaderMatchesPackage, true);
  assert.equal(loaders.efmr.lastLog.version, "1.1.0.252");
  assert.equal(loaders.efmr.capabilities.find(row => row.id === "depthOfField").supported, false);
  assert.equal(loaders.efmr.enabled, true);
  assert.equal(loaders.efmr.hdrEnabled, true);
  assert.equal(loaders.efmi.enabled, false);
  assert.equal(loaders.eff.enabled, false);
  assert.equal(loaders.eff.version, "2.0.35.14");
  assert.equal(loaders.eff.capabilities[0].supported, true);
  for (const code of ["packageMismatch", "logMismatch", "versionTooOld"]) assert.ok(findings.some(item => item.code === code && item.advice));
  assert.match(run(), /磁盘 DLL 1\.1\.0\.253/);
  write("store/EFMR/efmr.dll", dll(261));
  write("store/EFMR/EFMRLoader.exe", "other");
  const sameVersion = run(["--json"]).loaders.efmr;
  assert.equal(sameVersion.versionMatchesPackage, true);
  assert.equal(sameVersion.matchesPackage, false);
  assert.equal(sameVersion.build, null);
  write("store/EFMR/EFMRLoader.exe", "loader");
  assert.equal(run(["--json"]).loaders.efmr.build, "b".repeat(12));
});

test("legacy primary, the importer beside the Mods folder, HDR, EFF and explicit direct launch are independent", t => {
  const { at, write, run } = fixture(t);
  const config = { games: [{ id: "endfield", gamePath: at("Endfield.exe"), modFolderPath: at("alternate/Mods") }] };
  write("profile/config.json", config);
  write("alternate/d3dx.ini", "");
  write("alternate/d3d11.dll", dll(5, Buffer.concat([VULKAN_MARK, Buffer.from("Local\\QAQR.Activity.v1.%u", "utf16le")])));
  write("store/RenoDX/Endfield/state.json", { protocol: 1, mode: "native" });
  write("store/EFF/eff.dll", dll(13, Buffer.from("EFF_ExternalData_v1")));
  const { loaders, findings } = run(["--json"]);
  assert.equal(loaders.efmi.enabled, true);
  assert.equal(loaders.efmi.installed, true);
  assert.equal(loaders.efmi.backend, "vulkan");
  assert.equal(loaders.efmi.capabilities[0].supported, true);
  assert.equal(loaders.eff.capabilities[0].supported, false);
  assert.equal(loaders["endfield-hdr"].enabled, true);
  for (const code of ["effVulkan", "externalLoaderMissing", "hdrMismatch"]) assert.ok(findings.some(item => item.code === code));
  assert.ok(!findings.some(item => item.code === "importerIncomplete"));
  // Without a Mods folder of its own the importer belongs into the data folder, where there is none yet.
  delete config.games[0].modFolderPath;
  write("profile/config.json", config);
  write("store/RenoDX/Endfield/state.json", { protocol: 1, mode: "off" });
  const missing = run(["--json"]);
  assert.equal(missing.loaders.efmi.installed, false);
  assert.equal(missing.loaders["endfield-hdr"].enabled, false);
  assert.ok(missing.findings.some(item => item.code === "importerIncomplete" && item.target === "efmi"));
  config.games[0].disabledLoaders = ["efmi"];
  write("profile/config.json", config);
  const direct = run(["--json"]);
  assert.equal(direct.games.find(row => row.id === "endfield").launchMode, "DIRECT");
  assert.equal(direct.loaders.efmi.enabled, false);
  assert.equal(direct.loaders.eff.enabled, true);
  assert.ok(!direct.findings.some(item => item.code === "effVulkan"));
});

test("unknowns stay unknown, CLI only exports allowlisted diagnostics and never replaces a file", t => {
  const { at, run, write, pack, efmr } = fixture(t);
  const unknown = run(["--json"]);
  assert.equal(unknown.manager.config, "missing");
  assert.equal(unknown.loaders.efmr.enabled, null);
  assert.equal(unknown.loaders.efmr.capabilities[0].supported, null);
  assert.equal(fs.existsSync(at("profile")), false);
  assert.equal(fs.existsSync(at("store")), false);
  write("profile/config.json", { clientId: secret, activeGameId: secret, games: [
    { id: "endfield", name: secret, modFolderPath: "\\\\network\\" + secret + "\\Mods", launchArgs: "--key " + secret },
    { id: secret, gamePath: "C:\\Users\\" + secret + "\\private" }
  ] });
  write("store/EFMR/loader-status.json", { state: "error", request: secret, pid: 123456789 });
  write("store/EFMR/efmr.log", "token=" + secret);
  write("store/EFMR/Mods/" + secret + "/mod.ini", secret);
  pack("local-components/arknights-tools", "Arknights-Mod-Tools",
    { "loader/ArkLoader.exe": "loader", "loader/ArkRuntime.dll": "runtime", "ArknightsTools/ArknightsTools.exe": "worker" },
    { protocol: 1, version: secret, capabilities: ["preview-serve-v1", secret] });
  efmr(261, "a".repeat(40));
  write("local-components/efmr/efmr.dll", "tampered");
  const config = fs.readFileSync(at("profile/config.json"));
  const target = at(secret + ".zip");
  const args = ["--export", target, "--json", "--data-dir", at("store"), "--user-data", at("profile")];
  const report = run(args);
  assert.equal(report.manager.activeGameId, null);
  assert.equal(report.components.efmr.status, "invalid");
  assert.equal(report.loaders.efmr.lastLaunch, "error");
  assert.equal(report.loaders.efmr.lastLog, null);
  assert.equal(report.loaders.arknights.version, null);
  assert.equal(report.loaders.arknights.capabilities.find(row => row.id === "preview").supported, true);
  assert.equal(report.loaders.arknights.capabilities.find(row => row.id === "multiReload").supported, false);
  const archive = fs.readFileSync(target), zip = new AdmZip(archive);
  assert.deepEqual(zip.getEntries().map(entry => entry.entryName).sort(), ["diagnosis.json", "summary.json"]);
  assert.deepEqual(JSON.parse(zip.readAsText("diagnosis.json")), report);
  for (const entry of zip.getEntries()) assert.doesNotMatch(entry.getData().toString(), /PrivateSample|123456789|[A-Z]:\\/i);
  assert.match(run(args, 1).error, /未覆盖/);
  assert.deepEqual(fs.readFileSync(target), archive);
  assert.deepEqual(fs.readFileSync(at("profile/config.json")), config);
  assert.match(run(["--json", "--export", at("store/EFMR/Mods/report.zip")], 2).error, /Mod/);
  assert.match(run(["--json", "--" + secret], 2).error, /参数/);
});

test("feature boundaries agree with the settings readers, including unknown versions", t => {
  const { root } = fixture(t);
  const rows = loaderCapabilities("efmr");
  for (const row of rows) {
    assert.equal(row.supported, null);
    const revision = Number(row.minimumVersion.split(".").at(-1));
    for (const n of [revision - 1, revision]) {
      const version = "1.1.0." + n;
      const camera = cameraSettings(root, version).features || {}, options = nativeOptions(root, version);
      const expected = { control: n >= 248, depthOfField: !!camera.dof, cameraPath: !!camera.path, cameraPad: !!camera.pad,
        outline: "outline" in options, squadWeather: ["squad_rain", "squad_wet", "squad_snow"].every(key => key in options),
        squadGlobalWetness: "squad_wet_global" in options, shortcuts: "reload_key" in options,
        slotOutline: "outline_color_1" in options && "outline_width_4" in options, dollyZoom: !!camera.dolly };
      assert.equal(loaderCapabilities("efmr", { version }).find(item => item.id === row.id).supported, expected[row.id], row.id);
    }
  }
  assert.equal(loaderCapabilities("eff", { version: "2.0.35" })[0].supported, false);
  assert.equal(loaderCapabilities("eff", { version: "unknown" })[0].supported, null);
});
