// Compare two already running local production builds. Use a unique cursor
// for each miss, and repeat it immediately for an independently timed hit.
import assert from 'node:assert/strict';
import { gzipSync } from 'node:zlib';

const ports = [13701, 13703];
const rows = {};
async function run(which, path, label) {
  const start = performance.now();
  const res = await fetch('http://127.0.0.1:' + ports[which] + path, {
    headers: {accept: path === '/' ? 'text/html' : 'application/json', cookie: 'tz=UTC'},
    redirect: 'error',
  });
  const bytes = Buffer.from(await res.arrayBuffer());
  const ms = performance.now() - start;
  assert.equal(res.status, 200);
  if (label) (rows[label] ??= []).push(ms);
  return { bytes, cache: res.headers.get('x-timeline-cache'), link: res.headers.get('link'), count: res.headers.get('x-range-count') };
}

function verify(a,b) {
  assert.equal(a.link,b.link);
  assert.equal(a.count,b.count);
  assert.ok(a.bytes.equals(b.bytes), 'Response body mismatch');
}

for (const which of [0,1]) {
  const home = await run(which, '/');
  console.log({port:ports[which],html:home.bytes.length,gzip:gzipSync(home.bytes).length});
  for (const endpoint of ['main','pins']) await run(which, '/api/'+endpoint);
}
for (let i=0;i<24;i++) {
  for (const which of [i%2,1-i%2]) await run(which, '/', which ? 'home branch' : 'home base');
}
const seed = Date.now() % 1000000;
for (const endpoint of ['main','pins']) {
  for (let i=0; i<30; i++) {
    const cursor = new Date(Date.UTC(2026,11,1+i,12,0,0,seed)).toISOString();
    const path = '/api/'+endpoint+'?from_date_time='+cursor+'&last_pin_id=1';
    const base = () => run(0,path,endpoint+' base');
    const miss = () => run(1,path,endpoint+' miss');
    const [a,b] = i%2 ? [await base(),await miss()] : [await miss(),await base()].reverse();
    const hit = await run(1,path,endpoint+' hit');
    assert.equal(b.cache,'MISS');
    assert.equal(hit.cache,'HIT');
    assert.ok(JSON.parse(a.bytes).pins.length > 0);
    verify(a,b);
    verify(a,hit);
  }
}
for (const [label, samples] of Object.entries(rows)) {
  samples.sort((a,b)=>a-b);
  const quantile = p => samples[Math.ceil(samples.length*p)-1].toFixed(2);
  console.log(label, samples.length, 'median ms',quantile(.5),'p95 ms',quantile(.95));
}

// A warmed read burst. Alternate order to reduce first-run bias.
const burst = '/api/main?from_date_time=2026-12-21T12:00:00.000Z&last_pin_id=1';
const expected = await run(0,burst);
verify(expected, await run(1,burst));
for (const which of [0,1,1,0]) {
  const start = performance.now();
  await Promise.all(Array.from({length: 6}, async () => {
    for (let i=0;i<15;i++) {
      const page = await run(which,burst);
      if (which) assert.equal(page.cache,'HIT');
      verify(expected,page);
    }
  }));
  console.log(ports[which], 'warm requests/s at concurrency 6', Math.round(90000/(performance.now()-start)));
}
