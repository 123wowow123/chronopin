import type { CleanOutlook, OutlookPick } from '@/lib/stockOutlook';
import * as db from '../db';

type Row = Omit<OutlookPick, 'generatedAt'> & { utcGeneratedDateTime: Date };

// The two picks (StockOutlook, 0278), bullish first.
export async function getStockOutlook(): Promise<OutlookPick[]> {
  const rows = await db.query<Row>(`SELECT "side", "symbol", "name", to_char("weekOf", 'YYYY-MM-DD') AS "weekOf", "rationale", "evidence", "utcGeneratedDateTime" FROM "StockOutlook" ORDER BY "side"`);
  return rows.map(({ utcGeneratedDateTime, ...row }) => ({ ...row, generatedAt: new Date(utcGeneratedDateTime).toISOString() }));
}

// Each run replaces the sides it names.
export async function saveStockOutlook(picks: CleanOutlook[]): Promise<void> {
  await db.transaction(async (query) => {
    for (const p of picks) {
      await query(
        `INSERT INTO "StockOutlook" ("side", "symbol", "name", "weekOf", "rationale", "evidence", "utcGeneratedDateTime")
         VALUES ($1, $2, $3, $4, $5, $6::jsonb, now())
         ON CONFLICT ("side") DO UPDATE SET "symbol" = EXCLUDED."symbol", "name" = EXCLUDED."name", "weekOf" = EXCLUDED."weekOf",
           "rationale" = EXCLUDED."rationale", "evidence" = EXCLUDED."evidence", "utcGeneratedDateTime" = now()`,
        [p.side, p.symbol, p.name, p.weekOf, p.rationale, JSON.stringify(p.evidence)],
      );
    }
  });
}
