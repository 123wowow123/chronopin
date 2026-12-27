// Upload dish photos (local files) to production Cloudflare R2 (img.chronopin.com/thumb/) as WebP and verify public readback.
// Usage: tsx scripts/restaurants/uploadDishPhotos.ts <blob-prefix> <file>...   (uses R2_* from .env.local)
// With the prefix "auto" each file goes under restaurant-dishes/<its folder name> (one folder per venue).
// Also uploads its 240/640/1280 WebP renditions (npm run images:prepared backfills).
// Prints one JSON line per file: { file, src, width, height }.
import '../env';
process.env.USE_R2 = '1';
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { basename, dirname } from 'node:path';
import sharp from 'sharp';
import { getBlobUrl, isR2Enabled, thumbExists, uploadThumb } from '@/server/azureBlob';
import { uploadPreparedRenditions } from '@/server/preparedImages';

const [prefix, ...files] = process.argv.slice(2);
if (!prefix || !files.length) throw new Error('Usage: uploadDishPhotos.ts <blob-prefix> <file>...');
if (!isR2Enabled()) throw new Error('Missing R2_ENDPOINT / R2_BUCKET / R2_ACCESS_KEY_ID / R2_SECRET_ACCESS_KEY in .env.local');
for (const file of files) {
  const { data, info } = await sharp(await readFile(file)).rotate().resize({ width: 1200, height: 1200, fit: 'inside', withoutEnlargement: true }).webp({ quality: 82 }).toBuffer({ resolveWithObject: true });
  const hash = createHash('sha256').update(data).digest('hex');
  const name = `${prefix === 'auto' ? `restaurant-dishes/${basename(dirname(file))}` : prefix}/${basename(file).replace(/\.[^.]+$/, '').replace(/[^a-zA-Z0-9_-]/g, '-')}-${hash.slice(0, 16)}.webp`;
  if (!(await thumbExists(name))) await uploadThumb(name, data, 'image/webp', 'public, max-age=31536000, immutable');
  const url = getBlobUrl(name);
  const response = await fetch(url);
  if (!response.ok) throw new Error(`Blob download failed (${response.status}): ${url}`);
  if (createHash('sha256').update(Buffer.from(await response.arrayBuffer())).digest('hex') !== hash) throw new Error(`Blob bytes differ: ${url}`);
  // The renditions the site serves it from (src/lib/preparedImage.ts).
  await uploadPreparedRenditions(null, name, data);
  console.log(JSON.stringify({ file, src: url, width: info.width, height: info.height }));
}
