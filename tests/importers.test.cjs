"use strict";

// The 3DMigoto importers QAQR installs and starts by itself: their official packages, their folders, how each game is
// started, the game settings Mods depend on, and the one-time takeover from the XXMI Launcher.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const crypto = require("node:crypto");
const AdmZip = require("../app/node_modules/adm-zip");
const { createOfficialPackages, fromApi, fromFeed, PACKAGES } = require("../app/src/main/install/official-packages.cjs");
const { PROFILES } = require("../app/src/main/games/importers/profiles.cjs");
const files = require("../app/src/main/games/importers/files.cjs");
const gameSettings = require("../app/src/main/games/importers/game-settings.cjs");
const { createImporterService } = require("../app/src/main/games/importers/service.cjs");
const { migrateLauncherSettings, findLauncherSettings } = require("../app/src/main/games/importers/migration.cjs");

function workspace(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "qaqr-importers-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  return root;
}
function write(file, content = "") {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, content);
  return file;
}
const text = file => fs.readFileSync(file, "utf8");
const CONFIG = "[Loader]\r\ntarget = other.exe\r\nloader = XXMI Launcher.exe\r\n\r\n[Hunting]\r\nhunting = 2\r\n\r\n[Rendering]\r\ntexture_hash = 1\r\n";
// A Core package as install/official-packages.cjs hands it over.
function bundle(root, contents) {
  return { files: Object.fromEntries(Object.entries(contents).map(([name, content]) => [name, write(path.join(root, "package", name), content)])) };
}

test("official packages are taken from GitHub only with the author's signature, and kept for use offline", async t => {
  const root = workspace(t), { privateKey, publicKey } = crypto.generateKeyPairSync("ec", { namedCurve: "secp384r1" });
  const real = PACKAGES.EFMI.key;
  t.after(() => { PACKAGES.EFMI.key = real; });
  const zip = new AdmZip();
  zip.addFile("d3dx.ini", Buffer.from(CONFIG));
  zip.addFile("Core/EFMI/main.ini", Buffer.from("global $version = 1.51"));
  let bytes = zip.toBuffer(), online = true;
  const signature = crypto.sign("sha256", bytes, privateKey).toString("base64");
  const release = { tag_name: "v1.5.1", prerelease: true, body: `Text\r\n## Signature\r\n- ${signature}\r\n`, assets: [{ name: "EFMI-PACKAGE-v1.5.1.zip" }] };
  const fetch = async url => {
    if (!online) throw Error("offline");
    const body = url.includes("api.github.com") ? Buffer.from(JSON.stringify([release])) : url.endsWith("/v1.5.1/EFMI-PACKAGE-v1.5.1.zip") ? bytes : null;
    return { ok: !!body, status: body ? 200 : 404, headers: new Map(), body: body && [body] };
  };
  const open = () => createOfficialPackages({ storeRoot: path.join(root, "store"), fetch })("EFMI");
  // The archive is not the one the author signed: these keys do not match.
  await assert.rejects(open().download(), { code: "signatureInvalid" });
  assert.deepEqual(open().versions(), []);
  PACKAGES.EFMI.key = publicKey.export({ type: "spki", format: "der" }).toString("base64");
  const good = bytes;
  bytes = Buffer.concat([bytes, Buffer.from([0])]);
  await assert.rejects(open().download(), { code: "signatureInvalid" });
  bytes = good;
  const got = await open().download();
  assert.equal(got.manifest.version, "1.5.1");
  assert.equal(text(got.files["Core/EFMI/main.ini"]), "global $version = 1.51");
  online = false;
  const later = open();
  assert.equal(later.active().manifest.version, "1.5.1");
  assert.equal(later.state("1.5.0").updateAvailable, true);
  assert.equal(later.state("1.5.1").updateAvailable, false);
  assert.ok((await later.check({ force: true })).error, "the failed check is told");
  assert.equal(later.state("1.5.0").latest, "1.5.1", "and what was found before still counts");
  fs.writeFileSync(got.files["d3dx.ini"], "changed");
  assert.throws(() => open().active(), { code: "missing" });
});

test("the release page keeps a signature with its tag when both API and feed fail", async t => {
  const signature = "QUJD".repeat(10);
  const fetch = async url => url === "https://github.com/SpectrumQT/EFMI-Package/releases"
    ? new Response(`<section id="release-v9.9"></section><section id="release-v1.5.1"><h2>Signature</h2><ul><li>${signature}</li></ul></section>`)
    : new Response("", { status: 429 });
  const pkg = createOfficialPackages({ storeRoot: workspace(t), fetch })("EFMI");
  assert.deepEqual((await pkg.check()).latest, { version: "1.5.1", signature });
});

test("a release counts only with a signature and its own archive, from the API or from the feed", () => {
  const signature = "QUJD".repeat(10), body = `x\r\n## Signature\r\n- ${signature}\r\n`, assets = [{ name: "P-v2.0.0.zip" }];
  assert.deepEqual(fromApi([
    { tag_name: "v3.0.0", draft: true, body, assets: [{ name: "P-v3.0.0.zip" }] }, { tag_name: "v2.1.0", body, assets },
    { tag_name: "v2.0.0", body, assets }, { tag_name: "v1.0.0", body: "none", assets: [{ name: "P-v1.0.0.zip" }] }
  ], "P-v%s.zip"), [{ version: "2.0.0", signature }]);
  const entry = html => `<entry><link href="https://github.com/a/b/releases/tag/v2.0.0"/><content type="html">${html}</content></entry>`;
  assert.deepEqual(fromFeed(entry(`&lt;h2&gt;Signature&lt;/h2&gt;\n&lt;ul&gt;\n&lt;li&gt;${signature}&lt;/li&gt;`) + entry("nothing")), [{ version: "2.0.0", signature }]);
});

test("installing a Core writes its files, runs its deletions, and keeps d3dx.ini and what is the user's", t => {
  const root = workspace(t), folder = path.join(root, "EFMI"), at = name => path.join(folder, name);
  const core = bundle(root, {
    "d3dx.ini": CONFIG, "README.md": "no", "Core/EFMI/main.ini": "global $version = 1.51",
    "ShaderFixes/new.txt": "new",
    "Core/auto_update.xcmd": "[PreInstall]\ndelete = Core\\Old\\\ndelete = Mods\\Mine\ndelete = ..\\..\\Core\n[PreLaunch]\ndelete = ShaderFixes\\help.ini\n"
  });
  write(at("Core/Old/deep/file.ini"));
  write(at("Mods/Mine/mod.ini"), "mine");
  write(at("ShaderFixes/own.txt"), "own");
  files.installCore(folder, "endfield", core);
  assert.equal(fs.existsSync(at("Core/Old/deep/file.ini")), false);
  assert.equal(text(at("Mods/Mine/mod.ini")), "mine");
  assert.equal(text(at("ShaderFixes/own.txt")), "own");
  assert.equal(fs.existsSync(at("README.md")), false);
  assert.match(text(at("d3dx.ini")), /hunting = 0\r\n/, "a new d3dx.ini starts without shader hunting");
  fs.writeFileSync(at("d3dx.ini"), CONFIG);
  assert.equal(files.installCore(folder, "endfield", core), 0, "nothing is written twice");
  assert.equal(text(at("d3dx.ini")), CONFIG);

  write(at("ShaderFixes/help.ini"));
  files.prepareConfig(folder, "endfield", { target: "Endfield.exe", screen: { width: 3840, height: 2160 } });
  const config = text(at("d3dx.ini"));
  for (const line of ["target = Endfield.exe", "loader = EFMRLoader.exe", "texture_hash = 0", "track_region_hashes = 1", "screen_width = 3840", "hunting = 2"]) assert.ok(config.includes(line + "\r\n"), line);
  assert.equal(fs.existsSync(at("ShaderFixes/help.ini")), false);
});

test("each game starts the way its importer needs it", t => {
  const root = workspace(t), start = (id, options) => PROFILES[id].start({ args: [], ...options });
  const endfield = path.join(root, "Endfield.exe");
  assert.deepEqual(start("endfield", { gamePath: endfield, backend: "dx11", launchParent: "Games.exe", args: ["-force-vulkan", "-x"] }),
    { program: endfield, target: "Endfield.exe", parent: "Games.exe", args: ["-force-d3d11", "-x"] });
  assert.deepEqual(start("endfield", { gamePath: endfield, backend: "vulkan", args: ["-force-d3d11"] }).args, []);

  const waves = write(path.join(root, "ww/Wuthering Waves.exe")), client = path.join(root, "ww/Client/Binaries/Win64/Client-Win64-Shipping.exe");
  assert.equal(start("wuthering-waves", { gamePath: waves }), null, "without its client there is nothing to start");
  write(client);
  for (const tier of ["HD", "UHD"]) fs.mkdirSync(path.join(root, "ww/Client/Content", tier), { recursive: true });
  assert.deepEqual(start("wuthering-waves", { gamePath: waves }),
    { program: waves, process: "Client-Win64-Shipping.exe", target: "Client-Win64-Shipping.exe", args: ["-dx11", "-krqlv=uhd"] });
  assert.deepEqual(start("wuthering-waves", { gamePath: client, resourceTier: "hd", args: ["-SkipSplash", "-dx12"] }),
    { program: client, target: "Client-Win64-Shipping.exe", args: ["-SkipSplash", "-dx11", "-krqlv=hd"] });
  assert.ok(start("wuthering-waves", { gamePath: waves, resourceTier: "sd" }).args.includes("-krqlv=uhd"), "never a tier that is not installed");

  const genshin = start("genshin-impact", { gamePath: path.join(root, "YuanShen.exe") });
  assert.deepEqual([genshin.method, genshin.start, genshin.target, genshin.folder], ["hook", "shell", "YuanShen.exe", null]);
  const rail = path.join(root, "epic/Games/Star Rail/StarRail.exe");
  assert.equal(start("honkai-star-rail", { gamePath: rail }).folder, null);
  write(path.join(root, "epic/launcher_epic.exe"));
  assert.equal(start("honkai-star-rail", { gamePath: rail }).folder, path.join(root, "epic"));
});

function serviceFixture(t, options = {}) {
  const root = workspace(t), folder = path.join(root, "GIMI"), gamePath = write(path.join(root, "game/YuanShen.exe")), calls = [];
  const loader = write(path.join(root, "EFMRLoader.exe"));
  const service = createImporterService({
    resolveRoot: () => folder,
    install: async () => {
      calls.push("install");
      for (const name of ["d3d11.dll", "Core/GIMI/main.ini"]) write(path.join(folder, name));
      write(path.join(folder, "d3dx.ini"), CONFIG);
    },
    loaderPackage: { active: () => ({ files: { "EFMRLoader.exe": loader } }) },
    startLoader: async (file, cwd, argv) => {
      calls.push(argv);
      const request = argv[argv.indexOf("--request") + 1];
      write(path.join(folder, "loader-status.json"), JSON.stringify({ request, state: "loaded", pid: 7, error: 0, ...options.status }));
      return { success: true };
    },
    runningPrograms: () => options.running || [],
    adjustSettings: async (...words) => { calls.push(["adjust", words[0]]); if (options.settings) throw options.settings; },
    pollInterval: 1
  });
  return { root, folder, gamePath, calls, service, game: { id: "genshin-impact", gamePath } };
}
test("a start installs what is missing, names the game and hands the loader its way in", async t => {
  const f = serviceFixture(t);
  const plan = await f.service.prepareLaunch(f.game, { args: ["-popupwindow"] });
  assert.match(text(path.join(f.folder, "d3dx.ini")), /target = YuanShen\.exe\r\nloader = EFMRLoader\.exe/);
  assert.deepEqual(await f.service.launch(plan, { earlier: ["C:\\first.dll"] }), { success: true, pid: 7 });
  const argv = f.calls.at(-1), after = name => argv[argv.indexOf(name) + 1];
  assert.deepEqual([f.calls[0], f.calls[1]], ["install", ["adjust", "genshin-impact"]]);
  assert.deepEqual(["--game", "--dll", "--method", "--start", "--before", "--arg"].map(after),
    [f.gamePath, path.join(f.folder, "d3d11.dll"), "hook", "shell", "C:\\first.dll", "-popupwindow"]);
  // Genshin's own options: a copy of the game, a remote thread, or a start by hand.
  const copy = write(path.join(f.root, "game/g0123456789abcdef.exe"));
  const other = await f.service.prepareLaunch({ ...f.game, adjustGameSettings: false }, { replace: copy, method: "direct", manual: true });
  assert.deepEqual([other.program, other.target, other.method, other.start], [copy, path.basename(copy), null, "manual"]);
  assert.equal(f.calls.filter(call => call === "install" || call[0] === "adjust").length, 2, "installed once, and the switch keeps the game's settings");
});
test("a running game stops the start, and settings that cannot be changed are only told", async t => {
  const busy = serviceFixture(t, { running: [{ name: "YuanShen.exe" }] });
  await assert.rejects(busy.service.prepareLaunch(busy.game), /YuanShen\.exe/);
  assert.deepEqual(busy.calls, []);
  const f = serviceFixture(t, { settings: Object.assign(Error("no"), { code: "startOnce" }), status: { state: "error", error: 183 } });
  const plan = await f.service.prepareLaunch(f.game);
  assert.match(plan.notice, /画质设置/);
  await assert.rejects(f.service.launch(plan), /3DMigoto/);
});

test("Wuthering Waves gets its ray tracing off and keeps the mesh distance of the tuning page", async t => {
  const { DatabaseSync } = require("node:sqlite");
  const root = workspace(t), gamePath = write(path.join(root, "Wuthering Waves.exe")), file = path.join(root, "Client/Saved/LocalStorage/LocalStorage.db");
  write(path.join(root, "Client/Config/UserEngine.ini"), "[ConsoleVariables]\r\nr.Kuro.SkeletalMesh.DistanceLODBaseFOV=384\r\n");
  const engine = write(path.join(root, "Client/Saved/Config/WindowsNoEditor/Engine.ini"), "[Core.System]\r\nPaths=a\r\n");
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const read = () => {
    const database = new DatabaseSync(file);
    try { return Object.fromEntries(database.prepare("SELECT key, value FROM LocalStorage").all().map(row => [row.key, row.value])); } finally { database.close(); }
  };
  const database = new DatabaseSync(file);
  database.exec("CREATE TABLE LocalStorage(key text primary key not null , value text not null); INSERT INTO LocalStorage VALUES('RayTracing','1'),('ImageDetail','2')");
  database.close();
  await gameSettings.adjust("wuthering-waves", { gamePath });
  assert.deepEqual(read(), { RayTracing: "0", RayTracedReflection: "0", RayTracedGI: "0", SkinDamageMode: "0", ImageDetail: "2" });
  assert.match(text(engine), /^\[Core\.System\]\r\nPaths=a\r\n[\s\S]*\[ConsoleVariables\]\r\nr\.Kuro\.SkeletalMesh\.DistanceLODBaseFOV=384/);
  const { mtimeMs } = fs.statSync(engine);
  await gameSettings.adjust("wuthering-waves", { gamePath });
  assert.equal(fs.statSync(engine).mtimeMs, mtimeMs, "a value that is right is left alone");
});
test("Zenless Zone Zero's settings file is read and written in the game's own format", async t => {
  const root = workspace(t), gamePath = path.join(root, "ZenlessZoneZero.exe");
  await assert.rejects(async () => gameSettings.adjust("zzz", { gamePath }), { code: "startOnce" });
  const before = { $Type: "MoleMole.GeneralLocalDataItem", list: [1, "@A~\\\""], SystemSettingDataMap: { 3: { $Type: "t", Version: 4, Data: 1 }, 7: { Data: 9 } } };
  const file = write(path.join(root, "ZenlessZoneZero_Data/Persistent/LocalStorage/GENERAL_DATA.bin"), gameSettings.encodeZzz("\r\n" + gameSettings.layoutZzz(before)));
  await gameSettings.adjust("zzz", { gamePath });
  const after = JSON.parse(gameSettings.decodeZzz(fs.readFileSync(file)));
  assert.deepEqual(after.list, before.list);
  assert.deepEqual(after.SystemSettingDataMap[3], { $Type: "t", Version: 4, Data: 3 });
  assert.deepEqual([7, 99, 13162].map(id => after.SystemSettingDataMap[id].Data), [9, 1, 0]);
  // As the XXMI Launcher's own code writes it.
  const known = Buffer.from("0001000000ffffffff01000000000000000601000000645864d0ad79d189ceb54e47494cd1bb4f2ad1954f45cea542483fd1c14d7742d19b7ed1a3ceb54e474b2fd0970e67d0904d5fcebf39676fd1a154754ed1b654d1a3ceb55f4b6464d0950e67d0904d45cebf421e17d0b4115864d1b654d1a3ceb5336a63130b", "hex");
  assert.ok(gameSettings.encodeZzz("\r\n" + gameSettings.layoutZzz({ Name: "Z@9", A: [1, true] })).equals(known));
  assert.throws(() => gameSettings.decodeZzz(known.subarray(0, 30)), { code: "unknownFormat" });
});
test("Genshin Impact's character resolution is fixed without touching anything else", () => {
  const settings = { other: "x", graphicsData: JSON.stringify({ customVolatileGrades: [{ key: 21, value: 2 }, { key: 1, value: 5 }] }), globalPerfData: JSON.stringify({ saveItems: [] }) };
  const values = {}, registry = { readBinary: (key, name) => values[key + name] || null, writeBinary: (key, name, bytes) => { values[key + name] = bytes; } };
  const key = "SOFTWARE\\miHoYo\\原神GENERAL_DATA_h2389025596";
  assert.throws(() => gameSettings.adjust("genshin-impact", { registry }), { code: "startOnce" });
  values[key] = Buffer.from(JSON.stringify(settings) + "\0");
  gameSettings.adjust("genshin-impact", { registry });
  const bytes = values[key], next = JSON.parse(bytes.subarray(0, -1));
  assert.equal(bytes.at(-1), 0);
  assert.equal(next.other, "x");
  assert.deepEqual(JSON.parse(next.graphicsData).customVolatileGrades, [{ key: 21, value: 1 }, { key: 1, value: 5 }]);
  assert.deepEqual(JSON.parse(next.globalPerfData).saveItems, [{ entryType: 21, index: 0, itemVersion: "OSRELWin5.0.0" }]);
  gameSettings.adjust("genshin-impact", { registry });
  assert.equal(values[key], bytes, "settings that are right are not written");
});

test("the settings of the XXMI Launcher are taken over once, and the launcher is left as it is", t => {
  const root = workspace(t), launcher = path.join(root, "XXMI"), executable = path.join(launcher, "Resources/Bin/XXMI Launcher.exe");
  const game = path.join(root, "ww"), fallback = path.join(root, "data/XXMI/GIMI/Mods");
  write(path.join(game, "Wuthering Waves.exe"));
  fs.mkdirSync(path.join(launcher, "MyGIMI/Mods"), { recursive: true });
  const file = write(path.join(launcher, "XXMI Launcher Config.json"), JSON.stringify({ Importers: {
    WWMI: { Importer: { importer_folder: "WWMI/", game_folder: game, use_launch_options: true, launch_options: "-SkipSplash", resource_tier: "HD", resource_tier_warned: true, mesh_lod_distance_lod_base_fov: 384 } },
    GIMI: { Importer: { importer_folder: "MyGIMI/", configure_game: false } }
  } }));
  const before = text(file), own = path.join(root, "own/Mods");
  const config = {
    xxmiPath: executable, efmiPath: "", managedXxmiRoot: launcher, randomLaunch: { manager: true, xxmi: false },
    games: [
      { id: "wuthering-waves", modLoaderPath: executable, modFolderPath: own, gamePath: "", launchArgs: "" },
      { id: "genshin-impact", modLoaderPath: executable, modFolderPath: fallback, gamePath: "g.exe", launchArgs: "--nogui --xxmi GIMI -popupwindow" },
      { id: "arknights", modLoaderPath: "", modFolderPath: "a" }
    ]
  };
  const options = { isUnusedDefault: folder => folder === fallback };
  assert.equal(migrateLauncherSettings(config, options), true);
  assert.deepEqual(config, { randomLaunch: { manager: true }, games: [
    { id: "wuthering-waves", modFolderPath: own, gamePath: path.join(game, "Wuthering Waves.exe"), launchArgs: "-SkipSplash", wuwaResourceTier: "hd" },
    { id: "genshin-impact", modFolderPath: path.join(launcher, "MyGIMI/Mods"), gamePath: "g.exe", launchArgs: "-popupwindow", adjustGameSettings: false },
    { id: "arknights", modFolderPath: "a" }
  ] });
  assert.match(text(path.join(game, "Client/Config/UserEngine.ini")), /DistanceLODBaseFOV=384/);
  assert.equal(text(file), before);
  assert.equal(migrateLauncherSettings(config, options), false);
  const fresh = { id: "genshin-impact", modFolderPath: fallback, gamePath: "g.exe" };
  assert.equal(findLauncherSettings(fresh, { ...options, roots: [path.join(root, "nowhere"), launcher] }), true);
  assert.equal(fresh.modFolderPath, path.join(launcher, "MyGIMI/Mods"));
});
