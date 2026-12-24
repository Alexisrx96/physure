'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const zlib = require('node:zlib');

const root = path.resolve(__dirname, '..');
const labJs = fs.readFileSync(path.join(root, 'physure-cli', 'assets', 'lab.js'), 'utf8');
const runtime = JSON.parse(
  fs.readFileSync(path.join(root, 'physure-cli', 'assets', 'runtime.json'), 'utf8')
);

const marker = 'const workerCode = String.raw`';
const start = labJs.indexOf(marker);
assert.notEqual(start, -1, 'workerCode marker not found in lab.js');
const bodyStart = start + marker.length;
const end = labJs.indexOf('`;', bodyStart);
assert.notEqual(end, -1, 'workerCode closing backtick not found in lab.js');
const workerCode = labJs.slice(bodyStart, end);

const glue = zlib.gunzipSync(Buffer.from(runtime.glue, 'base64')).toString('utf8');
const wasm = zlib.gunzipSync(Buffer.from(runtime.wasm, 'base64'));

let lastMsg = null;
const ctx = {
  console,
  TextDecoder,
  TextEncoder,
  postMessage(msg) {
    lastMsg = msg;
  },
};
ctx.self = ctx;
vm.createContext(ctx);
vm.runInContext(`${glue}\n${workerCode}`, ctx);

function dispatch(data) {
  lastMsg = null;
  ctx.self.onmessage({ data });
  assert.ok(lastMsg, 'worker did not post a message');
  assert.equal(lastMsg.error, undefined, `worker error: ${lastMsg.error}`);
  return lastMsg.results;
}

const source = ['x = 2', 'y = x * 3', 'z = 4', 'w = z + 5'].join('\n');
const defaults = { mode: 'correlated', charts: true };

const rowVal = (rows, line) => {
  const r = rows.find((item) => item.line === line);
  assert.ok(r, `missing row for line ${line}`);
  return r.value ?? r.mean ?? r.nominal;
};

// 1. Initialize and verify selective plan
const [initial] = dispatch({
  init: true,
  wasm,
  source,
  defaults,
  batch: [{}],
});

assert.ok(ctx.self.labPlan, 'labPlan not initialized');
assert.equal(ctx.self.labPlan.ok, true, 'labPlan should be ok');
assert.equal(ctx.self.labPlan.verified, true, 'labPlan should be verified');
assert.equal(rowVal(initial, 2), 6, 'initial y should be 6');
assert.equal(rowVal(initial, 4), 9, 'initial w should be 9');

const initialCacheSize = ctx.self.labPlan.cache.size;
assert.equal(initialCacheSize, 2, 'expected 2 cached component entries');

// 2. Update line 1 only: y changes, w stays cached, cache grows by 1
const [updated] = dispatch({
  batch: [{ inputs: { 1: 10 } }],
});

assert.equal(rowVal(updated, 2), 30, 'updated y should be 30');
assert.equal(rowVal(updated, 4), 9, 'unchanged w should remain 9');
assert.equal(
  ctx.self.labPlan.cache.size,
  initialCacheSize + 1,
  'expected exactly one additional cache key'
);

const sizeAfterUpdate = ctx.self.labPlan.cache.size;

// 3. Invalid string input raises a worker error (checked via direct onmessage)
const raw = (data) => {
  lastMsg = null;
  ctx.self.onmessage({ data });
  assert.ok(lastMsg, 'worker did not post a message');
  return lastMsg;
};
assert.ok(raw({ batch: [{ inputs: { 1: '10 m' } }] }).error, 'string input should raise a worker error');
assert.equal(ctx.self.labPlan.cache.size, sizeAfterUpdate, 'string error must not mutate cache');

// 4. Unknown keys raise worker errors (checked via direct onmessage)
for (const badInputs of [{ 0: 5 }, { 99: 5 }, { foo: 5 }]) {
  assert.ok(raw({ batch: [{ inputs: badInputs }] }).error, 'unknown key should raise a worker error');
  assert.equal(ctx.self.labPlan.cache.size, sizeAfterUpdate, 'unknown key must not mutate cache');
}

// 5. Unit source fallback: fresh init after resetting labPlan
ctx.self.labPlan = null;
const [unitSource] = dispatch({
  init: true,
  wasm,
  source: 'x = 2 m\ny = x * 3',
  defaults,
  batch: [{}],
});
assert.ok(Array.isArray(unitSource), 'unit source should fall back to full evaluation');
assert.notEqual(ctx.self.labPlan?.ok, true, 'unit source should not produce a selective plan');

console.log('verify_selective: PASS');
