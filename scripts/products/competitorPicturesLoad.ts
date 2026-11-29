// Puts the catalog's competitor pictures (scripts/products/competitorPictures.json)
// in CompetitorPicture (0275): this machine's database, or with --prod the
// production one over scripts/prod-sql.sh, once a deploy has made the table.
// Upserts by name, so it is safe to run again.
//
//   npx tsx scripts/products/competitorPicturesLoad.ts [--prod]
//
// After --prod, the pin pages show them as their cache turns over (hours).

import '../env';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import * as db from '@/server/db';
import type { CatalogRow } from './competitorPicturesUpload';

const catalog: Record<string, CatalogRow> = JSON.parse(readFileSync(path.join(import.meta.dirname, 'competitorPictures.json'), 'utf8'));
const rows = Object.entries(catalog).map(([key, r]) => ({ key, ...r }));

// One statement over the rows as JSON.
const upsert = (json: string) => `INSERT INTO "CompetitorPicture" ("key", "name", "imageUrl", "sourceUrl", "pageUrl")
SELECT r."key", r."name", r."imageUrl", r."sourceUrl", r."pageUrl"
FROM jsonb_to_recordset(${json}::jsonb) AS r("key" text, "name" text, "imageUrl" text, "sourceUrl" text, "pageUrl" text)
ON CONFLICT ("key") DO UPDATE SET "name" = EXCLUDED."name", "imageUrl" = EXCLUDED."imageUrl",
  "sourceUrl" = EXCLUDED."sourceUrl", "pageUrl" = EXCLUDED."pageUrl"`;

async function run() {
  if (process.argv.includes('--prod')) {
    // Dollar quoting, with a tag the data must not contain.
    const tag = '$pictures$';
    const data = JSON.stringify(rows);
    if (data.includes(tag)) throw new Error('the catalog holds the quoting tag');
    const sql = `${upsert(tag + data + tag)};\nSELECT count(*) AS pictures FROM "CompetitorPicture";\n`;
    execFileSync(path.join(import.meta.dirname, '../prod-sql.sh'), { input: sql, stdio: ['pipe', 'inherit', 'inherit'] });
  } else {
    await db.query(upsert('$1'), [JSON.stringify(rows)]);
    const [{ count }] = await db.query<{ count: string }>('SELECT count(*) AS count FROM "CompetitorPicture"');
    console.log(`${rows.length} loaded; the table has ${count}`);
  }
  process.exit(0);
}
run().catch((err) => {
  console.error(err.message ?? err);
  process.exit(1);
});
