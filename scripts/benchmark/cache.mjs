// Exercise the private local test service only, including stale fill races.
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';

const url = 'http://127.0.0.1:17080';
const id = randomBytes(32).toString('hex');
const get = () => fetch(url+'/page/'+id);
const cold = await get();
assert.equal(cold.status,404);
const epoch = cold.headers.get('x-generation');
const body = '地球 🌎 '.repeat(8000);
const put = () => fetch(url+'/page/'+epoch+'/'+id,{method:'PUT',body});
assert.equal((await put()).status,204);
assert.equal(await (await get()).text(),body);
assert.equal((await fetch(url+'/invalidate',{method:'POST'})).status,204);
assert.equal((await put()).status,409);
assert.equal((await get()).status,404);
assert.equal((await fetch(url+'/page/invalid')).status,400);
console.log('Cache round trip, invalidation, late write and key validation passed.');
