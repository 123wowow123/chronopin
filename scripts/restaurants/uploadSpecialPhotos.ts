// Upload specials photos to production Cloudflare R2 (img.chronopin.com/thumb/) before
// switching the catalogs. Uses R2_* from .env.local.
import '../env';
process.env.USE_R2 = '1';
import { createHash } from 'node:crypto';
import { readFile, writeFile, unlink } from 'node:fs/promises';
import { getBlobUrl, isR2Enabled, thumbExists, uploadThumb } from '@/server/azureBlob';

if (!isR2Enabled()) throw new Error('Missing R2_ENDPOINT / R2_BUCKET / R2_ACCESS_KEY_ID / R2_SECRET_ACCESS_KEY in .env.local');
const catalogs = ['src/server/data/restaurantMenus.json', 'src/server/data/restaurantSpecials.json'];
const loaded = await Promise.all(catalogs.map(async (path) => ({ path, records: JSON.parse(await readFile(path, 'utf8')) })));
const replacements = new Map<string, string>();
for (const { records } of loaded) {
  for (const record of records) {
    const src: string | undefined = record.photo?.src;
    if (!src?.startsWith('/restaurant-images/') || replacements.has(src)) continue;
    const buffer = await readFile(`public${src}`);
    const hash = createHash('sha256').update(buffer).digest('hex');
    const name = src.slice(1).replace(/\.webp$/, `-${hash.slice(0, 16)}.webp`);
    if (!(await thumbExists(name))) {
      await uploadThumb(name, buffer, 'image/webp', 'public, max-age=31536000, immutable');
    }
    const url = getBlobUrl(name);
    const response = await fetch(url);
    if (!response.ok || response.headers.get('content-type') !== 'image/webp') throw new Error(`Photo is not publicly available: ${name}`);
    const remote = Buffer.from(await response.arrayBuffer());
    if (createHash('sha256').update(remote).digest('hex') !== hash) throw new Error(`Photo verification failed: ${name}`);
    replacements.set(src, url);
    console.log(`Verified ${name}`);
  }
}
// Update only after every upload has passed the public download check.
for (const { path, records } of loaded) {
  for (const record of records) {
    if (record.photo && replacements.has(record.photo.src)) record.photo.src = replacements.get(record.photo.src);
  }
  await writeFile(path, JSON.stringify(records, null, 2) + '\n');
}
// A shared photo may still be used by a different guide. Keep those files.
const otherCatalogs = ['src/server/data/topRestaurants.json', 'src/server/data/regionalRestaurants.json', 'scripts/restaurants/mediaBackfill.json'];
const remaining = (await Promise.all(otherCatalogs.map((path) => readFile(path, 'utf8')))).join('\n');
for (const src of replacements.keys()) {
  if (!remaining.includes(JSON.stringify(src))) await unlink(`public${src}`);
}
console.log(`Moved ${replacements.size} specials photos to Azure Blob Storage.`);
