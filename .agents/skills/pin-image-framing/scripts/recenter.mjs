// Re-crops one pin picture so its subject sits in the middle, on production.
// node .agents/skills/pin-image-framing/scripts/recenter.mjs --pin 17588 --medium 26600 --box 0,150,1200,480 [--out preview.webp] [--apply]
// Without --apply it only writes the preview. Uploading needs an Azure CLI login; saving needs .scrape/admin.token.
import fs from 'node:fs';
import crypto from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { parseArgs } from 'node:util';
import sharp from 'sharp';
import { BlobServiceClient, StorageSharedKeyCredential } from '@azure/storage-blob';

const { values: a } = parseArgs({ options: { pin: { type: 'string' }, medium: { type: 'string' }, box: { type: 'string' }, out: { type: 'string' }, apply: { type: 'boolean' } } });
const base = 'https://www.chronopin.com';
const blobBase = 'https://chronopin.blob.core.windows.net/thumb/';
const getPin = async () => (await fetch(`${base}/api/pins/${a.pin}`, { headers: { 'User-Agent': 'chronopin-media/1.0' } })).json();

const pin = await getPin();
const medium = pin.media?.find((m) => String(m.id) === a.medium);
if (!medium) throw Error(`pin ${a.pin} media: ${(pin.media ?? []).map((m) => m.id).join(', ')}`);
if (String(medium.type) !== '1') throw Error('only pictures (type 1) can be re-cropped');
const oldUrl = /^https?:/.test(medium.thumbName) ? medium.thumbName : blobBase + medium.thumbName;
const res = await fetch(oldUrl);
if (!res.ok) throw Error(`download ${res.status} ${oldUrl}`);
const input = Buffer.from(await res.arrayBuffer());
const { width, height } = await sharp(input).metadata();
const [left, top, w, h] = (a.box ?? '').split(',').map(Number);
if (![left, top, w, h].every(Number.isInteger)) throw Error(`--box left,top,width,height (picture is ${width}x${height})`);
const out = await sharp(input).extract({ left, top, width: w, height: h }).webp({ quality: 86 }).toBuffer();
if (a.out) fs.writeFileSync(a.out, out);
console.log(`${width}x${height} -> ${w}x${h}`);
if (!a.apply) process.exit(0);

const token = fs.readFileSync('.scrape/admin.token', 'utf8').trim();
const call = async (method, path, body) => {
  const r = await fetch(base + path, { method, headers: { 'Content-Type': 'application/json', 'User-Agent': 'chronopin-media/1.0', Authorization: `Bearer ${token}` }, body: JSON.stringify(body) });
  if (!r.ok) throw Error(`${method} ${path}: ${r.status} ${(await r.text()).slice(0, 300)}`);
};
const key = execFileSync('az', ['storage', 'account', 'keys', 'list', '--subscription', '9cbdc0e0-b85f-4267-b19a-6fd55f4e2af5', '-n', 'chronopin', '--query', '[0].value', '-o', 'tsv']).toString().trim();
const container = new BlobServiceClient('https://chronopin.blob.core.windows.net', new StorageSharedKeyCredential('chronopin', key)).getContainerClient('thumb');
// The new blob sits where the old one did (same folder, so it gets the same renditions), under its own hash.
const oldName = oldUrl.startsWith(blobBase) ? decodeURIComponent(oldUrl.slice(blobBase.length)) : '';
const folder = oldName.includes('/') ? oldName.slice(0, oldName.lastIndexOf('/') + 1) : '';
const hash = crypto.createHash('sha256').update(out).digest('hex');
const name = `${folder}centered-${a.pin}-${hash.slice(0, 16)}.webp`;
const blob = container.getBlockBlobClient(name);
if (!(await blob.exists())) await blob.uploadData(out, { blobHTTPHeaders: { blobContentType: 'image/webp', blobCacheControl: 'public, max-age=31536000, immutable' } });
const check = Buffer.from(await (await fetch(blob.url)).arrayBuffer());
if (crypto.createHash('sha256').update(check).digest('hex') !== hash) throw Error(`blob verify failed ${name}`);

const thumbName = /^https?:/.test(medium.thumbName) ? blob.url : name;
const patch = { thumbName, thumbWidth: w, thumbHeight: h };
// Only when the original was that same stored blob; an outside source URL stays.
if (medium.originalUrl === oldUrl) Object.assign(patch, { originalUrl: blob.url, originalWidth: w, originalHeight: h });
await call('PATCH', `/api/admin/db/Medium?id=${medium.id}`, patch);
await call('POST', '/api/admin/pins/expire', { ids: [Number(a.pin)] });
const saved = (await getPin()).media.find((m) => m.id === medium.id);
console.log(saved?.thumbName === thumbName && saved.authorName === medium.authorName ? 'ok' : 'READBACK MISMATCH', thumbName, `(was ${medium.thumbName})`);
