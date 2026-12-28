import { mondayOf, weekActual } from '@/lib/stockWeekForecast';
import { json, route } from '@/server/http';
import { getStockOutlook } from '@/server/model/stockOutlook';
import { weekForecasts } from '@/server/model/stockWeekForecast';
import { fetchDailyBars } from '@/server/stocks';

// The week's top bullish and bearish stock, as the news job last projected them,
// each with `week`: this week's locked initial forecast move in percent (null
// until saved), when it was first created (`predictedAt`), any later updated
// forecast (`latestPredicted`, `updatedAt`), its reason, and the move made so
// far as a fraction.
// GET /api/trades/outlook
export const GET = route(async () => {
  const picks = await getStockOutlook();
  // A weekend run can already be projecting next Monday.
  const out = await Promise.all(
    picks.map(async (p) => {
      const [bars, [f]] = await Promise.all([
        fetchDailyBars(p.symbol).catch(() => []),
        weekForecasts(p.weekOf, [p.symbol]).catch(() => []),
      ]);
      return {
        ...p,
        week: {
          predicted: f?.predictedPct ?? null,
          latestPredicted: f?.latestPredictedPct ?? null,
          actual: weekActual(bars.filter((bar) => mondayOf(bar.day) <= p.weekOf), p.weekOf),
          reason: f?.reason ?? null,
          predictedAt: f?.createdAt ?? null,
          updatedAt: f?.updatedAt ?? null,
        },
      };
    }),
  );
  return json({ picks: out }, 200, { 'Cache-Control': 'public, max-age=300' });
});
