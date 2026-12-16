import type { NextRequest } from 'next/server';
import { aboveWeeklyAverage, HIGH_VOLUME_SYMBOLS, highVolumeDays, highVolumeSince, recentTrend, type Trend } from '@/lib/highVolume';
import { normalizeSymbol } from '@/lib/stocks';
import { HttpError, json, route } from '@/server/http';
import { mondayOf, weekActual } from '@/lib/stockWeekForecast';
import { weekForecasts } from '@/server/model/stockWeekForecast';
import { fetchDailyBars } from '@/server/stocks';
import { stockSearchInterest } from '@/server/googleTrends';

// Nasdaq reads in flight at once, per request.
const PARALLEL = 8;

// Which of the symbols closed higher or lower on at least twice their 50-day
// average volume in the last `days` calendar days, today included (1 to 84,
// default 14); a day's `change` tells which way, and a stock's `trend` which
// way its latest sessions have gone in a row, and for how many (`trend.days`), and `aboveWeekly`, how far its latest close is above (negative: below) its 200-week average (null without 200 weeks of prices). `week` is this week's forecast move in percent (null until the news job saves one), its reason, and the move made so far as a fraction. `unchecked` lists those Nasdaq gave no prices for.
// GET /api/trades/high-volume?symbols=NVDA,T[&days=14]
export const GET = route(async (request: NextRequest) => {
  const params = request.nextUrl.searchParams;
  const symbols = [...new Set((params.get('symbols') ?? '').split(',').map(normalizeSymbol).filter((s) => s !== null))];
  if (!symbols.length || symbols.length > HIGH_VOLUME_SYMBOLS) {
    throw new HttpError(400, `symbols takes 1 to ${HIGH_VOLUME_SYMBOLS} tickers`);
  }
  const days = Math.min(Math.max(parseInt(params.get('days') ?? '', 10) || 14, 1), 84);
  const since = highVolumeSince(days);
  const stocks: { symbol: string; days: ReturnType<typeof highVolumeDays>; trend: Trend; aboveWeekly: number | null; week: { predicted: number | null; latestPredicted: number | null; actual: number | null; reason: string | null; predictedAt: string | null; updatedAt: string | null } }[] = [];
  const weekOf = mondayOf(new Date().toISOString().slice(0, 10));
  const forecasts = new Map((await weekForecasts(weekOf, symbols).catch(() => [])).map((f) => [f.symbol, f]));
  const unchecked: string[] = [];
  for (let i = 0; i < symbols.length; i += PARALLEL) {
    await Promise.all(
      symbols.slice(i, i + PARALLEL).map(async (symbol) => {
        const bars = await fetchDailyBars(symbol).catch(() => []);
        if (!bars.length) return void unchecked.push(symbol);
        const hits = highVolumeDays(bars, since);
        // A row will show: start Google's read now so the Searches column finds it kept.
        if (hits.length) void stockSearchInterest(symbol);
        const f = forecasts.get(symbol);
        if (hits.length) stocks.push({ symbol, days: hits, trend: recentTrend(bars), aboveWeekly: aboveWeeklyAverage(bars), week: { predicted: f?.predictedPct ?? null, latestPredicted: f?.latestPredictedPct ?? null, actual: weekActual(bars, weekOf), reason: f?.reason ?? null, predictedAt: f?.createdAt ?? null, updatedAt: f?.updatedAt ?? null } });
      }),
    );
  }
  return json({ stocks, unchecked });
});
