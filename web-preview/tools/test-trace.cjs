// Run only the separate Node-target test binding. It must not be copied to dist.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const wasm = require(path.resolve(process.argv[2]));
const fixtures = path.resolve(process.argv[3]);
const reference = path.resolve(__dirname, '../../rust/fixtures/reference');
for (const name of ['minimal-text', 'final-round']) {
  const file = `${name}.siq`;
  const result = JSON.parse(wasm.fixture_traces(fs.readFileSync(path.join(fixtures,file)),file));
  const classic = fs.readFileSync(path.join(reference,`${name}.Classic.jsonl`),'utf8');
  assert.equal(result.classic,classic,`${name}: actual WASM Classic vs C# golden`);
  if (name==='minimal-text') assert.equal(result.model,fs.readFileSync(path.join(reference,`${name}.model.jsonl`),'utf8'),'actual WASM model vs C# golden');
  console.log(`${name}: ${classic.trimEnd().split('\n').length} exact Classic JSONL lines`);
}
const host = new wasm.WebHost(fs.readFileSync(path.join(fixtures,'host-text.siq')),'["Alice","Bob"]');
const original = host.audience_snapshot();
assert.throws(()=>host.choose(0,0,9,0));assert.equal(host.audience_snapshot(),original);
host.choose(0,0,0,1);assert.equal(JSON.parse(host.host_snapshot()).expectedAnswer,'56');assert(!host.audience_snapshot().includes('56'));
assert.throws(()=>host.next(0));host.judge(1,0,true);assert.equal(JSON.parse(host.audience_snapshot()).players[0].score,'200');
assert.throws(()=>host.judge(1,0,true));assert.equal(JSON.parse(host.audience_snapshot()).players[0].score,'200');
host.free();console.log('Actual WASM action, score and stale guards pass');
