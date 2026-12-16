import type { CleanWeekForecast } from '@/lib/stockWeekForecast';
import * as db from '../db';

export type WeekForecastRow = { symbol: string; predictedPct: number; reason: string; generatedAt: string };

type Row = Omit<WeekForecastRow, 'generatedAt'> & { utcGeneratedDateTime: Date };

// The forecasts for the week starting `weekOf`, for the symbols asked.
export async function weekForecasts(weekOf: string, symbols: string[]): Promise<WeekForecastRow[]> {
  const rows = await db.query<Row>(
    `SELECT "symbol", "predictedPct"::float8 AS "predictedPct", "reason", "utcGeneratedDateTime" FROM "StockWeekForecast" WHERE "weekOf" = $1 AND "symbol" = ANY($2)`,
    [weekOf, symbols],
  );
  return rows.map(({ utcGeneratedDateTime, ...row }) => ({ ...row, generatedAt: new Date(utcGeneratedDateTime).toISOString() }));
}

export async function saveWeekForecasts(items: CleanWeekForecast[]): Promise<void> {
  await db.transaction(async (query) => {
    for (const f of items) {
      await query(
        `INSERT INTO "StockWeekForecast" ("symbol", "weekOf", "predictedPct", "reason", "utcGeneratedDateTime") VALUES ($1, $2, $3, $4, now())
         ON CONFLICT ("symbol", "weekOf") DO UPDATE SET "predictedPct" = EXCLUDED."predictedPct", "reason" = EXCLUDED."reason", "utcGeneratedDateTime" = now()`,
        [f.symbol, f.weekOf, f.predictedPct, f.reason],
      );
    }
  });
}
