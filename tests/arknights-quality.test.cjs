const test = require('node:test');
const assert = require('node:assert/strict');
const { createQuality, permits } = require('../app/src/main/games/arknights/quality.cjs');
const { createModPreview } = require('../app/src/main/games/arknights/preview.cjs');
const path = require('node:path');
const fs = require('node:fs');
const os = require('node:os');
const id = 'char_4163_rosesa';
const base = 'chararts/' + id + '.ab';
const battle = base + '::battle::' + id, home = base + '::base::' + id;
const characterName = 'Demo';

test('the master and operator switches preserve part choices across restart', () => {
  let saved;
  const create = () => createQuality({ get: () => saved, save: v => { saved = v; }, characterIds: () => [id,'char_001_test'] });
  const q = create();
  assert.equal(permits(q.read(), home), true);
  q.state({scope:'part', part:battle, enabled:false});
  q.state({scope:'operator', characterName, enabled:false});
  q.state({scope:'global', enabled:false});
  assert.equal(permits(q.read(), 'skinpack/char_002_example.ab'), false);
  const after = create();
  after.state({scope:'global', enabled:true});
  assert.equal(permits(after.read(), home), false);
  assert.equal(permits(after.read(), 'chararts/char_001_test.ab'), false);
  after.state({scope:'operator', characterName, enabled:true});
  assert.equal(permits(after.read(), home), true);
  assert.equal(permits(after.read(), battle), false);
  assert.throws(() => after.state({scope:'part', part:'../fake.ab', enabled:false}));
});

test('before, after and per-part choices read independent cached images', async t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'quality-preview-'));
  t.after(() => fs.rmSync(root, {recursive:true,force:true}));
  const ids = ['a'.repeat(16), 'b'.repeat(16)], key = 'c'.repeat(24);
  const source = { kind:'mod', characterName, modName:'sample' };
  let saved;
  const q = createQuality({get:()=>saved,save:v=>{saved=v;},characterIds:()=>[id]});
  const requests=[];
  const api = createModPreview({
    paths:()=>({root, library:root, gamePath:''}),resolveMod:()=>root, supported:()=>true, quality:q.read,
    sections:()=>[],characterIds:()=>[id],inspectMod:()=>({key,request:{source:root}}),
    async ask(req) {
      if (req.action === 'preview-index') return {items:ids.map((id,i)=>({id,kind:'spine',bundle:base,role:i?'build':'front',name:(i?'build_':'front_')+'char_4163_rosesa'}))};
      requests.push([req.enhance,req.items]);
      const results = {};
      for (const id of req.items) {
        const dir=path.join(req.output,id);
        fs.mkdirSync(dir,{recursive:true});
        results[id]={image:req.enhance?'hd.png':'raw.png'};
        fs.writeFileSync(path.join(dir,'result.json'),JSON.stringify(results[id]));
      }
      return {results};
    }
  });
  await api.open(source);
  q.state({scope:'part', part:battle, enabled:false});
  const group = await api.extract({source,key,ids});
  assert.deepEqual(ids.map(id=>group.results[id].image),['raw.png','hd.png']);
  q.state({scope:'global',enabled:false});
  const before = await api.extract({source,key,ids});
  const after = await api.extract({source,key,ids,enhance:true});
  for (const id of ids) {
    assert.equal(before.results[id].image,'raw.png');
    assert.equal(after.results[id].image,'hd.png');
    assert.notEqual(before.results[id].base,after.results[id].base);
  }
  assert.equal(requests.length,4);
});
