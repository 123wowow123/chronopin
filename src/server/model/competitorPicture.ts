// Pictures of competing products with no pin of their own (CompetitorPicture,
// 0275), keyed by name.

import { createHash } from 'node:crypto';
import * as db from '../db';
import { getBlobUrl, uploadThumb } from '../azureBlob';
import { competitorTile } from '../competitorTile';
import { downloadImage } from '../image';

export type CompetitorPictureInput = { name: string; imageSource: string; imagePage: string };

export const competitorKey = (name: string) => name.trim().toLowerCase();

// Downloads the source picture, stores its tile and replaces the name's row.
export async function saveCompetitorPicture({ name, imageSource, imagePage }: CompetitorPictureInput): Promise<string> {
  const tile = await competitorTile(await downloadImage(imageSource));
  const key = competitorKey(name);
  const slug = key.normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 60) || 'item';
  const blob = `competitor-pictures/${slug}-${createHash('sha256').update(tile).digest('hex').slice(0, 12)}.webp`;
  await uploadThumb(blob, tile, 'image/webp', 'public, max-age=31536000, immutable');
  const url = getBlobUrl(blob);
  const check = await fetch(url, { signal: AbortSignal.timeout(20_000) });
  if (!check.ok) throw new Error(`${name}: the stored picture does not download (${check.status})`);
  await db.query(
    `INSERT INTO "CompetitorPicture" ("key", "name", "imageUrl", "sourceUrl", "pageUrl") VALUES ($1, $2, $3, $4, $5)
     ON CONFLICT ("key") DO UPDATE SET "name" = EXCLUDED."name", "imageUrl" = EXCLUDED."imageUrl",
       "sourceUrl" = EXCLUDED."sourceUrl", "pageUrl" = EXCLUDED."pageUrl", "utcCreatedDateTime" = now()`,
    [key, name.trim(), url, imageSource, imagePage],
  );
  return url;
}

// The rows of a competitors body that name a picture. A picture that cannot be
// stored is reported, never fatal: the list itself is already saved.
export async function saveCompetitorPictures(body: unknown): Promise<{ saved: number; failed: string[] }> {
  let saved = 0;
  const failed: string[] = [];
  const https = (v: unknown): v is string => typeof v === 'string' && /^https:\/\/[a-z0-9.-]+\.[a-z]{2,}(\/\S*)?$/i.test(v);
  for (const item of Array.isArray(body) ? (body as Record<string, unknown>[]) : []) {
    if (item?.imageSource === undefined) continue;
    const name = typeof item.name === 'string' ? item.name.trim() : '';
    if (!name || !https(item.imageSource) || !https(item.imagePage)) {
      failed.push(`${name || 'a row'}: imageSource and imagePage are both https addresses`);
      continue;
    }
    try {
      await saveCompetitorPicture({ name, imageSource: item.imageSource, imagePage: item.imagePage });
      saved++;
    } catch (err) {
      failed.push(`${name}: ${(err as Error).message}`);
    }
  }
  return { saved, failed };
}
