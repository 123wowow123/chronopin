import type { CleanWeekForecast } from '@/lib/stockWeekForecast';
import * as db from '../db';

export type WeekForecastRow = {
  symbol: string;
  predictedPct: number;
  latestPredictedPct: number | null;
  reason: string;
  createdAt: string;
  updatedAt: string;
};

type Row = Omit<WeekForecastRow, 'createdAt' | 'updatedAt'> & { utcCreatedDateTime: Date; utcGeneratedDateTime: Date };

// The forecasts for the week starting `weekOf`, for the symbols asked.
export async function weekForecasts(weekOf: string, symbols: string[]): Promise<WeekForecastRow[]> {
  const rows = await db.query<Row>(
    `SELECT "symbol", "predictedPct"::float8 AS "predictedPct", "latestPredictedPct"::float8 AS "latestPredictedPct", "reason", "utcCreatedDateTime", "utcGeneratedDateTime"
     FROM "StockWeekForecast" WHERE "weekOf" = $1 AND "symbol" = ANY($2)`,
    [weekOf, symbols],
  );
  return rows.map(({ utcCreatedDateTime, utcGeneratedDateTime, ...row }) => ({
    ...row,
    createdAt: new Date(utcCreatedDateTime).toISOString(),
    updatedAt: new Date(utcGeneratedDateTime).toISOString(),
  }));
}

// First save for (symbol, weekOf) locks `predictedPct` and `utcCreatedDateTime`;
// later saves for the same week record the updated percentage in `latestPredictedPct`,
// refresh `reason`, and bump `utcGeneratedDateTime`.
export async function saveWeekForecasts(items: CleanWeekForecast[]): Promise<void> {
  await db.transaction(async (query) => {
    for (const f of items) {
      await query(
        `INSERT INTO "StockWeekForecast" ("symbol", "weekOf", "predictedPct", "reason", "utcCreatedDateTime", "utcGeneratedDateTime") VALUES ($1, $2, $3, $4, now(), now())
         ON CONFLICT ("symbol", "weekOf") DO UPDATE SET "latestPredictedPct" = EXCLUDED."predictedPct", "reason" = EXCLUDED."reason", "utcGeneratedDateTime" = now()`,
        [f.symbol, f.weekOf, f.predictedPct, f.reason],
      );
    }
  });
}
