import type { NextRequest } from 'next/server';
import { normalizeSymbol } from '@/lib/stocks';
import { requireRole } from '@/server/auth';
import { HttpError, json, readJson, route } from '@/server/http';
import { TREND_DAYS } from '@/server/googleTrends';
import { saveSearchInterest } from '@/server/model/stockSearchInterest';

// Stores the Google search-interest lines the news job read (stockOutlook task):
// { series: { NVDA: [0-100, ...], ... } }, hourly over the last TREND_DAYS days.
// Admin only; each symbol's line is replaced.
export const POST = route(async (request: NextRequest) => {
  await requireRole('admin', request);
  const body = await readJson<{ series?: Record<string, unknown> }>(request);
  const rows = Object.entries(body.series ?? {}).flatMap(([raw, series]) => {
    const symbol = normalizeSymbol(raw);
    const ok = Array.isArray(series) && series.length >= 2 && series.length <= TREND_DAYS * 24 + 2 && series.every((v) => typeof v === 'number' && v >= 0 && v <= 100);
    return symbol && ok ? [{ symbol, series: series as number[] }] : [];
  });
  if (!rows.length) throw new HttpError(400, '', { message: 'series needs at least one ticker with hourly 0-100 values.' });
  await saveSearchInterest(rows, TREND_DAYS);
  return json({ saved: rows.length }, 201);
});
