// Stores the looked-at competitor pictures (CompetitorPicture, 0275): renders
// each tile, uploads it to the production thumb container, reads the public
// blob back and records it in scripts/products/competitorPictures.json, which
// competitorPicturesLoad.ts puts in a database. Requires an Azure CLI login.
//
//   npx tsx scripts/products/competitorPicturesUpload.ts <dir>
//
// <dir>/found.json from competitorPicturesGather.ts. Run it only after every
// tile on the sheets has been looked at.

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { BlobServiceClient, StorageSharedKeyCredential } from '@azure/storage-blob';
import { competitorTile } from '@/server/competitorTile';
import type { Found } from './competitorPicturesGather.types';

export type CatalogRow = { name: string; imageUrl: string; sourceUrl: string; pageUrl: string };
const CATALOG = path.join(import.meta.dirname, 'competitorPictures.json');

const dir = path.resolve(process.argv[2]);
const found: Record<string, Found> = JSON.parse(readFileSync(path.join(dir, 'found.json'), 'utf8'));
const catalog: Record<string, CatalogRow> = existsSync(CATALOG) ? JSON.parse(readFileSync(CATALOG, 'utf8')) : {};
const account = 'chronopin';
const key = execFileSync('az', ['storage', 'account', 'keys', 'list', '--subscription', '9cbdc0e0-b85f-4267-b19a-6fd55f4e2af5', '-n', account, '--query', '[0].value', '-o', 'tsv'], { encoding: 'utf8' }).trim();
const container = new BlobServiceClient(`https://${account}.blob.core.windows.net`, new StorageSharedKeyCredential(account, key)).getContainerClient('thumb');

async function one(k: string, f: Found) {
  const tile = await competitorTile(readFileSync(path.join(dir, f.file!)), f.whole);
  const hash = createHash('sha256').update(tile).digest('hex');
  const slug = k.normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 60) || 'item';
  const blob = container.getBlockBlobClient(`competitor-pictures/${slug}-${hash.slice(0, 12)}.webp`);
  if (!(await blob.exists())) await blob.uploadData(tile, { blobHTTPHeaders: { blobContentType: 'image/webp', blobCacheControl: 'public, max-age=31536000, immutable' } });
  const res = await fetch(blob.url, { signal: AbortSignal.timeout(30_000) });
  if (!res.ok || createHash('sha256').update(Buffer.from(await res.arrayBuffer())).digest('hex') !== hash) throw new Error(`blob does not read back: ${blob.url}`);
  catalog[k] = { name: f.name, imageUrl: blob.url, sourceUrl: f.source!, pageUrl: f.page! };
}

async function run() {
  const queue = Object.entries(found).filter(([, f]) => f.file);
  const total = queue.length;
  const failed: string[] = [];
  let done = 0;
  const save = () => writeFileSync(CATALOG, `${JSON.stringify(Object.fromEntries(Object.entries(catalog).sort(([a], [b]) => a.localeCompare(b))), null, 1)}\n`);
  await Promise.all(
    Array.from({ length: 6 }, async () => {
      for (let next = queue.shift(); next; next = queue.shift()) {
        await one(...next).catch((err) => failed.push(`${next[0]}: ${(err as Error).message}`));
        if (++done % 100 === 0) {
          save();
          console.log(`${done}/${total}`);
        }
      }
    }),
  );
  save();
  for (const line of failed) console.log(line);
  console.log(`${total - failed.length} of ${total} uploaded and read back; catalog has ${Object.keys(catalog).length}`);
  process.exit(failed.length ? 1 : 0);
}
run();
