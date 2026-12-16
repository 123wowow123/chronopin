import * as db from '../db';

// Stored Google search interest per stock (StockSearchInterest, 0280): the lines
// on the Notable trades page. Only a line read within `maxAgeHours` and for the
// same span counts.
export async function getSearchInterest(symbols: string[], days: number, maxAgeHours: number): Promise<Map<string, number[]>> {
  if (!symbols.length) return new Map();
  const rows = await db.query<{ symbol: string; series: number[] }>(
    `SELECT "symbol", "series" FROM "StockSearchInterest"
     WHERE "symbol" = ANY($1) AND "days" = $2 AND "utcReadDateTime" > now() - make_interval(hours => $3)`,
    [symbols, days, maxAgeHours],
  );
  return new Map(rows.map((r) => [r.symbol, r.series]));
}

export async function saveSearchInterest(rows: { symbol: string; series: number[] }[], days: number): Promise<void> {
  for (const { symbol, series } of rows) {
    await db.query(
      `INSERT INTO "StockSearchInterest" ("symbol", "days", "series", "utcReadDateTime") VALUES ($1, $2, $3::jsonb, now())
       ON CONFLICT ("symbol") DO UPDATE SET "days" = EXCLUDED."days", "series" = EXCLUDED."series", "utcReadDateTime" = now()`,
      [symbol, days, JSON.stringify(series)],
    );
  }
}
