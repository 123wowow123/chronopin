import { mondayOf, weekActual } from '@/lib/stockWeekForecast';
import { json, route } from '@/server/http';
import { getStockOutlook } from '@/server/model/stockOutlook';
import { weekForecasts } from '@/server/model/stockWeekForecast';
import { fetchDailyBars } from '@/server/stocks';

// The week's top bullish and bearish stock, as the news job last projected them,
// each with `week`: this week's forecast move in percent (null until saved), its
// reason, when that forecast was saved (`predictedAt`), and the move made so far
// as a fraction.
// GET /api/trades/outlook
export const GET = route(async () => {
  const picks = await getStockOutlook();
  const weekOf = mondayOf(new Date().toISOString().slice(0, 10));
  const forecasts = new Map((await weekForecasts(weekOf, picks.map((p) => p.symbol)).catch(() => [])).map((f) => [f.symbol, f]));
  const out = await Promise.all(
    picks.map(async (p) => {
      const bars = await fetchDailyBars(p.symbol).catch(() => []);
      const f = forecasts.get(p.symbol);
      return { ...p, week: { predicted: f?.predictedPct ?? null, actual: weekActual(bars, weekOf), reason: f?.reason ?? null, predictedAt: f?.generatedAt ?? null } };
    }),
  );
  return json({ picks: out }, 200, { 'Cache-Control': 'public, max-age=300' });
});
