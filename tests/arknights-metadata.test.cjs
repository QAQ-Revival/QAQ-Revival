"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
const tool = require("../tools/arknights-metadata.cjs");
const labels = require("../tools/lib/mods/arknights-import-labels.cjs");
const store = require("../tools/lib/mods/store.cjs");
const note = "从本地 arknights 资源目录转换；按当前 PC 资源绑定。";
const name = "剧情 CG · 图集 74（本地导入）";
const tags = ["本地导入", "2026-11-14"];
const q = { classificationSource: "arknights-resources", appearanceAssignedAt: "2026-11-14T13:20:00Z",
  appearanceSectionId: "arknights:shared", arknightsScope: { sectionId: "arknights:shared" }, batchId: labels.LOCAL };
const resource = { file: "album/picture.png", bundle: "avg/images/74.ab", target: "img.png" };
const digest = store.digest("picture");
const conversion = { schemaVersion: 1, sourceRoot: "fixture/arknights", kind: "bundle",
  plans: [{ target: resource.file, bundle: resource.bundle, resource: resource.target, sha256: digest }] };
const binding = JSON.stringify({ schemaVersion: 1, resources: [resource] });
function fixture(t, author = { tags, notes: note, qaqm: q }) {
  const temp = fs.realpathSync(os.tmpdir()), root = fs.mkdtempSync(path.join(temp, "ark-labels-"));
  const data = path.join(root, "data"), library = path.join(data, "Arknights/Mods"), mod = path.join(library, "其他", "DISABLED_" + name);
  const receipts = path.join(root, "records");
  const opts = { data, receipts, plan: path.join(root,"plan.json"), backup: path.join(root,"rollback.json") };
  const previous = [process.env.QAQR_USER_DATA, process.env.QAQR_DATA_DIR];
  process.env.QAQR_USER_DATA = path.join(root, "profile");
  process.env.QAQR_DATA_DIR = data;
  t.after(() => {
    store.close();
    for (const [i, key] of ["QAQR_USER_DATA","QAQR_DATA_DIR"].entries()) {
      if (previous[i] === undefined) delete process.env[key]; else process.env[key] = previous[i];
    }
    assert.equal(path.dirname(fs.realpathSync(root)), temp);
    fs.rmSync(root, { recursive: true, force: true });
  });
  const write = (file, bytes) => { fs.mkdirSync(path.dirname(file), {recursive:true}); fs.writeFileSync(file, bytes); };
  write(path.join(mod, resource.file), "picture");
  const row = { id:1, character:"其他", name, sectionId:q.appearanceSectionId, resources:[{file:resource.file,sha256:digest}], target:mod };
  write(path.join(receipts, "arknights-import-20261114/import-plan.json"), JSON.stringify([row]));
  write(path.join(receipts, "arknights-import-20261114/apply-journal.jsonl"), JSON.stringify({ id:1, event:"imported", path:mod }));
  write(path.join(receipts, "arknights-mod-cleanup-20261114/rename-plan.json"), "[]");
  const owner = store.owner(mod);
  const source = store.archive(owner, "tags.json", Buffer.from(JSON.stringify(author)));
  store.set(owner, "tagsSource", source);
  store.set(owner, "conversion", JSON.stringify(conversion));
  store.set(owner, "arknights-bindings", binding);
  store.set(owner, "selection", ":custom");
  store.set(owner, "image", Buffer.from("manual cover"));
  store.set(owner, "metadata", JSON.stringify({sourceUrl:"https://example.org/item",hotkeyAliases:{ A:"manual" }}));
  function plan() {
    store.close();
    const result = tool.audit(opts);
    write(opts.plan, JSON.stringify(result));
    return result;
  }
  return { opts, source, owner, name, mod, library, root, write, plan, read: () => labels.present(author,source,name,JSON.parse(store.get(owner,labels.FIELD) || "null")) };
}

test("a verified old install gets reversible labels without changing user fields, folders, tags, bindings or covers", t => {
  const f = fixture(t);
  const before = f.read();
  const report = f.plan();
  assert.deepEqual(report.groups, {cg:1});
  assert.equal(report.stats.tags,2);
  assert.equal(report.stats.notes,1);
  assert.equal(report.stats.titles,1);
  assert.equal(tool.apply(f.opts).changed,1);
  assert.deepEqual(f.read(), { ...before, tags:[], notes:"", importDisplayName:"剧情 CG · 图集 74" });
  assert.equal(store.get(f.owner, "tagsSource"), f.source);
  assert.equal(store.get(f.owner, "arknights-bindings"), binding);
  assert.equal(Buffer.from(store.get(f.owner, "image")).toString(), "manual cover");
  assert.equal(fs.readFileSync(path.join(f.mod, resource.file), "utf8"), "picture");
  assert(fs.existsSync(f.mod));
  store.close();
  assert.equal(tool.audit(f.opts).stats.affected,0);
  assert.equal(tool.rollback(f.opts).changed,1);
  assert.deepEqual(f.read(), before);
  assert.equal(store.get(f.owner,labels.FIELD), undefined);
});

test("a collision keeps its distinguishing label, and an author cannot forge title hints", t => {
  const f=fixture(t,{ tags, notes:note, qaqm:q, importDisplayName:"override", importNameConflict:true });
  fs.mkdirSync(path.join(path.dirname(f.mod),"剧情 CG · 图集 74"));
  assert.equal(f.read().importDisplayName,undefined);
  assert.equal(f.read().importNameConflict,undefined);
  assert.equal(f.plan().stats.titleCollisions,1);
  tool.apply(f.opts);
  assert.equal(f.read().importNameConflict,true);
  assert.equal(f.read().importDisplayName,undefined);
});

test("a changed binding or missing receipt invalidates the plan without a partial write", t => {
  const f = fixture(t);
  f.plan();
  store.set(f.owner,"arknights-bindings",JSON.stringify({schemaVersion:1,resources:[{...resource,bundle:"other.ab"}]}));
  store.close();
  assert.throws(() => tool.apply(f.opts), /预检/);
  assert(!fs.existsSync(f.opts.backup));
  assert.equal(tool.audit(f.opts).stats.affected,0);
  store.set(f.owner,"arknights-bindings",binding);
  store.close();
  f.write(path.join(f.opts.receipts,"arknights-import-20261114/apply-journal.jsonl"), "");
  assert.equal(tool.audit(f.opts).stats.affected,0);
});

test("collection archive labels require the original batch, ownership and source agreement", () => {
  const sha = store.digest("resources"), stamp = store.digest("canonical");
  const automatic = ["one.7z","two.zip"];
  const receipt = {
    author:{ tags: automatic, notes:"author wrote this", qaqm: { ...q, batchId:labels.COLLECTION, resourceFingerprint:sha, canonicalResourcesSha256:stamp } },
    name:"Name (PC)", sourceHash:store.digest("archived"), resources:[resource],
    source:{ schemaVersion:1, batch:labels.COLLECTION, groupIds:["g"], sourceArchives:["folder/one.7z","two.zip","copy/one.7z"], resourceFingerprint:sha, canonicalResourcesSha256:stamp },
    ownership:{ batch:labels.COLLECTION, groupId:"g" }, conversion:{...conversion,groupId:"g",resourceFingerprint:sha}
  };
  const rule = labels.decide(receipt);
  assert.deepEqual(labels.present(receipt.author,receipt.sourceHash,receipt.name,rule), {tags:[]});
  assert.equal(labels.decide({...receipt, author:{...receipt.author,tags:[...automatic,"manual"]}}),null);
  assert.equal(labels.decide({...receipt, ownership:{...receipt.ownership,groupId:"unrelated"}}),null);
  assert.equal(labels.decide({...receipt, metadata:{tags:automatic}}),null);
  assert.deepEqual(labels.present(receipt.author,store.digest("changed"),receipt.name,rule),{});
});

test("pending voice status and recovered variant distinctions stay visible", () => {
  const issue = "当前 QAQR 不支持 AudioClip 语音转换与加载。";
  const name = "澄闪 · 中文语音（本地导入·待支持）";
  const author = { tags:["本地导入","语音"], notes:issue,
    qaqm:{...q, migrationStatus:"pending", sourceFile:"voice_cn/demo.ab", sourceSha256:digest, importIssue:issue} };
  const record = { author, sourceHash:digest, name, originalName:name, pending:true };
  const rule = labels.decide(record);
  assert.equal(rule.displayName,"澄闪 · 中文语音（待支持）");
  assert.equal(author.qaqm.importIssue, issue);
  assert.equal(author.qaqm.migrationStatus,"pending");
  assert.equal(labels.decide({...record,pending:false}),null);
  const variant = "剧情立绘 · 阿米娅（本地导入·方案B）";
  const recovered = labels.decide({ ...record, name:variant, originalName:variant, pending:false,
    author:{tags:["本地导入","剧情立绘"],notes:"version differences",qaqm:{...q,recoveredConcatenatedBundle:true,segment:2}},
    resources:[resource],conversion:{success:true,selectedIds:["2"],plans:[{...conversion.plans[0],id:"2"}]} });
  assert.equal(recovered.displayName,"剧情立绘 · 阿米娅（方案B）");
  assert.equal(recovered.hideNotes,undefined);
});

test("rollback keeps a later toggle and refuses a changed recovery record", t => {
  const f=fixture(t);
  f.plan();
  tool.apply(f.opts);
  const enabled=path.join(path.dirname(f.mod),f.name);
  fs.renameSync(f.mod,enabled);
  const before=fs.readFileSync(f.opts.backup);
  const backup=JSON.parse(before);
  backup.rows[0][2]="tampered";
  fs.writeFileSync(f.opts.backup, JSON.stringify(backup));
  assert.throws(() => tool.rollback(f.opts), /校验/);
  fs.writeFileSync(f.opts.backup,before);
  assert.equal(tool.rollback(f.opts).changed,1);
  assert.equal(store.get(store.owner(enabled),labels.FIELD), undefined);
  assert(fs.existsSync(enabled));
});
