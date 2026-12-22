const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const store = require("../app/src/main/mods/store.cjs");
const files = require("../app/src/main/games/arknights/files.cjs");
const layout = require("../app/src/main/games/arknights/layout.cjs");
const filing = require("../app/src/main/games/arknights/filing.cjs");
const migration = require("../app/src/main/games/arknights/migration.cjs");
const deployment = require("../app/src/main/games/arknights/deployment.cjs");
const { place, versionName } = require("../app/src/main/games/arknights/placement.cjs");
const { upkeep } = require("../app/src/main/games/arknights/upkeep.cjs");

const context = {
  operators: { char_249_mlyss: "缪尔赛思", char_002_amiya: "阿米娅", char_1037_amiya3: "阿米娅" },
  sections: { 缪尔赛思: [{ nameZh: "漫步于黄金之梦", aliases: ["char_249_mlyss_boc#8"] }] },
  index: {
    stories: { act1: { title: "长夜临光" } }, refs: { "avg/images/75_i02.ab": { storyIds: ["act1"] } },
    albums: { "avg/imgs/avg_img_40_0.ab": { "40_i01": ["act1"], "40_i02": ["act1"] } },
    names: { namecards: { nc_one: "移星桂冠" } },
  },
};
const chararts = "chararts/char_249_mlyss.ab", skinpack = "skinpack/char_249_mlyss.ab", album = "avg/imgs/avg_img_40_0.ab";

function library(t) {
  const root = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), "ark-layout-"));
  const data = path.join(root, "data"), mods = path.join(data, "Arknights", "Mods");
  const old = process.env.QAQR_DATA_DIR;
  process.env.QAQR_DATA_DIR = data;
  fs.mkdirSync(mods, { recursive: true });
  t.after(() => {
    store.close();
    if (old === undefined) delete process.env.QAQR_DATA_DIR; else process.env.QAQR_DATA_DIR = old;
    fs.rmSync(root, { recursive: true, force: true });
  });
  // A package the way an import leaves it: resources in a folder of their own, bindings in the database.
  function add(relative, input, extra = {}) {
    const dir = path.join(mods, ...relative.split("/")), mark = store.digest(relative).slice(0, 16), place = path.join(dir, "resources", mark);
    fs.mkdirSync(place, { recursive: true });
    for (const [target] of input) fs.writeFileSync(path.join(place, target), relative + target);
    for (const [name, content] of Object.entries(extra)) fs.writeFileSync(path.join(dir, name), content);
    fs.writeFileSync(path.join(place, files.RESOURCE_MANIFEST), JSON.stringify({ schemaVersion: 1, resources: input.map(([target, bundle]) => ({ file: target, target, bundle })) }));
    for (const item of files.storeBindings(dir)) fs.unlinkSync(path.join(dir, item.relative));
    return dir;
  }
  const names = () => layout.characterFolders(mods).flatMap(entry => layout.versions(entry.root).map(version => entry.name + "/" + version.name)).sort();
  const check = async () => upkeep(mods, { inventory: await layout.inventory(mods, () => null), context });
  return { data, mods, root: path.join(data, "Arknights"), add, names, check };
}
const outfit = [["illust_char_249_mlyss_boc#8.png", skinpack], ["front_char_249_mlyss_boc#8.png", skinpack], ["front_char_249_mlyss_boc#8.skel", skinpack], ["build_char_249_mlyss_boc#8.png", skinpack]];

test("each kind of thing has its own place, named as the game names it", () => {
  const at = (key, hint) => { const { category, item, part } = place(key, context, hint); return [category, item, part].filter(Boolean).join("/"); };
  assert.equal(at(chararts + "::illustration::char_249_mlyss_2"), "operators/缪尔赛思/原皮 · 立绘 · 精二");
  assert.equal(at(skinpack + "::battle::char_249_mlyss_boc#8"), "operators/缪尔赛思/漫步于黄金之梦 · 战斗小人");
  assert.equal(at("arts/dynchars/char_249_mlyss_2.ab::dynamic::char_249_mlyss"), "operators/缪尔赛思/原皮 · 动态立绘");
  assert.equal(at("audio/sound_beta_2/voice_cn/char_249_mlyss.ab"), "operators/缪尔赛思/语音 · 中文");
  assert.equal(at("avg/characters/avg_1037_amiya3_1.ab"), "operators/阿米娅/剧情立绘 医疗 1");
  assert.equal(at("avg/characters/avg_npc_1234_2.ab"), "npcs/NPC 1234/立绘 2");
  assert.equal(at(album + "::picture::40_i02"), "albums/图集 40 · 1（长夜临光）/CG 02");
  assert.equal(at("avg/images/75_i02.ab"), "pictures/75 · CG 02（长夜临光）");
  assert.equal(at("arts/ui/namecardskin/[uc]nc_one.ab"), "namecards/移星桂冠");
  assert.equal(at("?随手放的"), "other/随手放的");
  const known = ["缪尔赛思", "漫步于黄金之梦 · 立绘"];
  assert.equal(versionName("缪尔赛思 · 漫步于黄金之梦 · 立绘＋小人（α版）", known), "α版");
  assert.equal(versionName("缪尔赛思 · 漫步于黄金之梦 · 动态立绘（姿态差分）·局部资源（本地导入）", known), "局部资源 · 姿态差分");
  assert.equal(versionName("缪尔赛思 · 漫步于黄金之梦 · 立绘", known), "");
});

test("an older library is cut by part on its own, one version stays on per part, and it can be taken back", t => {
  const { mods, root, add, names } = library(t);
  const first = add("缪尔赛思/缪尔赛思 · 漫步于黄金之梦 · 立绘＋小人（A版）", outfit, { "readme.txt": "作者 A" });
  store.set(store.owner(first), "metadata", JSON.stringify({ notes: "我的备注" }));
  const second = add("缪尔赛思/缪尔赛思 · 漫步于黄金之梦 · 立绘＋小人（B版）", outfit);
  store.set(store.owner(second), "arknights-bundles", JSON.stringify([skinpack + "::battle::char_249_mlyss_boc#8"]));
  add("NPC/DISABLED_剧情立绘 · NPC 1234 · 1", [["avg_npc_1234_1__texture_1.png", "avg/characters/avg_npc_1234_1.ab"]]);
  add("其他/剧情 CG · 图集 40（本地导入）", [["avg_img_40_0__texture_40_i01.png", album], ["avg_img_40_0__texture_40_i02.png", album], ["avg_img_40_0__texture_40_i02[alpha].png", album]]);
  add("名片/名片 · 移星桂冠", [["[uc]nc_one__texture_bg.png", "arts/ui/namecardskin/[uc]nc_one.ab"]]);
  const destination = path.join(root, "Resources");
  const entries = ["缪尔赛思/缪尔赛思 · 漫步于黄金之梦 · 立绘＋小人（B版）", "名片/名片 · 移星桂冠"].map(name => ({ name, path: path.join(mods, name) }));
  deployment.deploy({ entries, library: mods, destination, gamePath: "" });
  const tree = () => fs.readdirSync(mods, { recursive: true }).filter(name => fs.statSync(path.join(mods, name)).isFile()).sort();
  const before = tree(), rows = () => store.sql("SELECT owner,field,value FROM preferences ORDER BY owner,field").all();
  const known = rows();
  assert.ok(migration.needed(mods));
  const result = migration.migrate({ library: mods, root, destination, context });
  assert.deepEqual(result.failed, []);
  assert.deepEqual(names(), [
    "NPC/DISABLED_NPC 1234›立绘 1›版本 1",
    "剧情图集/图集 40 · 1（长夜临光）›CG 01›本地导入", "剧情图集/图集 40 · 1（长夜临光）›CG 02›本地导入",
    "名片/移星桂冠›版本 1",
    "缪尔赛思/DISABLED_漫步于黄金之梦 · 基建小人›B版", "缪尔赛思/DISABLED_漫步于黄金之梦 · 战斗小人›A版", "缪尔赛思/DISABLED_漫步于黄金之梦 · 立绘›B版",
    "缪尔赛思/漫步于黄金之梦 · 基建小人›A版", "缪尔赛思/漫步于黄金之梦 · 战斗小人›B版", "缪尔赛思/漫步于黄金之梦 · 立绘›A版",
  ]);
  // The lists kept by name are converted next; only then is the library done.
  assert.equal(layout.state(mods).state, "settings");
  assert.deepEqual(migration.migrate({ library: mods, root, destination, context }).packages, result.packages);
  layout.mark(mods);
  assert.ok(!migration.needed(mods));
  const art = path.join(mods, "干员/缪尔赛思/漫步于黄金之梦 · 立绘/A版"), battle = path.join(mods, "干员/缪尔赛思/漫步于黄金之梦 · 战斗小人/B版");
  assert.equal(files.assertLoadable(art).resources.length, 1);
  assert.equal(files.assertLoadable(battle).resources.length, 2);
  assert.equal(fs.readFileSync(path.join(art, "readme.txt"), "utf8"), "作者 A");
  assert.equal(JSON.parse(store.get(store.owner(art), "metadata")).notes, "我的备注");
  // The name card only moved: its deployed copy is taken over, not made again.
  const marker = JSON.parse(fs.readFileSync(path.join(destination, deployment.MARKER), "utf8"));
  const card = path.join(mods, "名片/移星桂冠/版本 1");
  assert.ok(Object.values(marker.sources).some(([file]) => files.inside(file, card) && fs.existsSync(file)));
  const old = result.packages.find(item => item.modName.endsWith("（B版）"));
  assert.deepEqual(old.versions.map(item => item.characterName + "/" + item.modName).sort(), ["缪尔赛思/漫步于黄金之梦 · 基建小人›B版", "缪尔赛思/漫步于黄金之梦 · 战斗小人›B版", "缪尔赛思/漫步于黄金之梦 · 立绘›B版"]);
  assert.ok(migration.backupInfo(root).bytes > 0);
  assert.deepEqual(migration.restore({ library: mods, root }).missing, []);
  assert.deepEqual(tree(), before);
  assert.deepEqual(rows(), known);
  migration.migrate({ library: mods, root, destination, context });
  migration.removeBackup(root);
  assert.equal(migration.backupInfo(root), null);
  assert.equal(store.sql("SELECT COUNT(*) AS n FROM preferences WHERE owner LIKE 'arknights-layout/%'").get().n, 0);
});

test("a migration that stops anywhere goes on where it was", t => {
  const { mods, root, add, names } = library(t);
  for (const version of ["A", "B", "C"]) add(`缪尔赛思/缪尔赛思 · 漫步于黄金之梦 · 立绘＋小人（${version}版）`, outfit);
  const rename = fs.renameSync;
  // Every rename in turn is the one that never happens.
  for (let stop = 1; stop < 40; stop++) {
    let count = 0;
    fs.renameSync = (...args) => { if (++count === stop) throw Object.assign(Error("stopped"), { code: "STOP" }); return rename(...args); };
    try { migration.migrate({ library: mods, root, context, progress() { if (count >= stop) throw Error("stopped"); } }); } catch { /* The process ended here. */ }
    finally { fs.renameSync = rename; }
    if (layout.state(mods)?.state === "settings") break;
  }
  migration.migrate({ library: mods, root, context });
  assert.equal(names().length, 9);
  assert.equal(names().filter(name => !name.includes("DISABLED_")).length, 3);
  for (const entry of layout.versions(layout.characterRoot(mods, "缪尔赛思"))) assert.ok(files.inspect(entry.path).identities.every(item => item.bundle === skinpack));
  assert.ok(!fs.existsSync(path.join(mods, layout.PENDING)));
});

test("a library tidied by hand is recognised: renamed, moved, copied and added folders, and one version in use", async t => {
  const { mods, root, add, names, check } = library(t);
  add("缪尔赛思/缪尔赛思 · 漫步于黄金之梦 · 立绘＋小人（A版）", outfit);
  add("缪尔赛思/DISABLED_缪尔赛思 · 漫步于黄金之梦 · 立绘＋小人（B版）", outfit);
  migration.migrate({ library: mods, root, context });
  layout.mark(mods);
  assert.equal(await check(), null);
  const operator = path.join(mods, "干员/缪尔赛思"), part = path.join(operator, "漫步于黄金之梦 · 立绘");
  fs.renameSync(path.join(part, "A版"), path.join(part, "我最喜欢的"));
  fs.renameSync(part, path.join(operator, "金色立绘"));
  fs.renameSync(path.join(operator, "漫步于黄金之梦 · 战斗小人/DISABLED_B版"), path.join(operator, "漫步于黄金之梦 · 战斗小人/B版"));
  fs.cpSync(path.join(operator, "漫步于黄金之梦 · 基建小人/A版"), path.join(operator, "漫步于黄金之梦 · 基建小人/DISABLED_改色"), { recursive: true });
  // A version in a folder of one's own naming stays where it was put, as long as it lies with what it is of.
  const own = add("干员/缪尔赛思/我的动态立绘/自制", [["dyn_illust_char_249_mlyss.png", "arts/dynchars/char_249_mlyss_2.ab"]]);
  add("干员/阿米娅/放错了/自制", [["avg_npc_1234_1__texture_1.png", "avg/characters/avg_npc_1234_1.ab"]]);
  for (const place of [own, path.join(mods, "干员/阿米娅/放错了/自制")]) store.sql("DELETE FROM preferences WHERE owner=? AND field=?").run(store.owner(place), filing.FOLDER);
  // A loose folder dropped at the top, named the way the converted resources are.
  fs.mkdirSync(path.join(mods, "新下载"));
  fs.writeFileSync(path.join(mods, "新下载/illust_char_249_mlyss_boc#8.png"), "new");
  const changed = await check();
  assert.deepEqual(changed.failed, []);
  assert.equal(changed.switchedOff, 1);
  assert.deepEqual(names(), [
    "缪尔赛思/DISABLED_漫步于黄金之梦 · 基建小人›B版", "缪尔赛思/DISABLED_漫步于黄金之梦 · 基建小人›改色",
    "缪尔赛思/DISABLED_漫步于黄金之梦 · 战斗小人›A版", "缪尔赛思/DISABLED_金色立绘›B版", "缪尔赛思/DISABLED_金色立绘›新下载",
    "缪尔赛思/我的动态立绘›自制", "缪尔赛思/漫步于黄金之梦 · 基建小人›A版", "缪尔赛思/漫步于黄金之梦 · 战斗小人›B版", "缪尔赛思/金色立绘›我最喜欢的",
  ].concat("NPC/DISABLED_NPC 1234›立绘 1›自制").sort());
  for (const entry of layout.versions(operator)) assert.ok(files.assertLoadable(entry.path).resources.length, entry.name);
  assert.equal(await check(), null);
});
