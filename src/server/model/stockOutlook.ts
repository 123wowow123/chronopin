import type { CleanOutlook, OutlookPick, OutlookRecord } from '@/lib/stockOutlook';
import * as db from '../db';

type Row = Omit<OutlookPick, 'generatedAt'> & { utcGeneratedDateTime: Date };

// The two picks (StockOutlook, 0278), bullish first.
export async function getStockOutlook(): Promise<OutlookPick[]> {
  const rows = await db.query<Row>(`SELECT "side", "symbol", "name", to_char("weekOf", 'YYYY-MM-DD') AS "weekOf", "rationale", "evidence", "utcGeneratedDateTime" FROM "StockOutlook" ORDER BY "side"`);
  return rows.map(({ utcGeneratedDateTime, ...row }) => ({ ...row, generatedAt: new Date(utcGeneratedDateTime).toISOString() }));
}

// Each run replaces the sides it names, and keeps them in the history.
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
      await query(
        `INSERT INTO "StockOutlookHistory" ("side", "symbol", "name", "weekOf", "rationale", "evidence")
         VALUES ($1, $2, $3, $4, $5, $6::jsonb)
         ON CONFLICT ("weekOf", "side", "symbol") DO UPDATE SET "name" = EXCLUDED."name",
           "rationale" = EXCLUDED."rationale", "evidence" = EXCLUDED."evidence", "utcGeneratedDateTime" = now()`,
        [p.side, p.symbol, p.name, p.weekOf, p.rationale, JSON.stringify(p.evidence)],
      );
    }
  });
}

// The newest `weeks` weeks of picks (StockOutlookHistory, 0284): newest week
// first, bullish before bearish, then in the order picked.
export async function outlookHistory(weeks = 26): Promise<OutlookRecord[]> {
  const rows = await db.query<Omit<OutlookRecord, 'pickedAt'> & { utcPickedDateTime: Date }>(
    `SELECT to_char("weekOf", 'YYYY-MM-DD') AS "weekOf", "side", "symbol", "name", "rationale", "evidence", "utcPickedDateTime"
     FROM "StockOutlookHistory"
     WHERE "weekOf" IN (SELECT DISTINCT "weekOf" FROM "StockOutlookHistory" ORDER BY "weekOf" DESC LIMIT $1)
     ORDER BY "StockOutlookHistory"."weekOf" DESC, "side" DESC, "utcPickedDateTime"`,
    [weeks],
  );
  return rows.map(({ utcPickedDateTime, ...row }) => ({ ...row, pickedAt: new Date(utcPickedDateTime).toISOString() }));
}
