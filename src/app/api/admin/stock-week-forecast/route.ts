import type { NextRequest } from 'next/server';
import { cleanWeekForecast, type CleanWeekForecast, type WeekForecastInput } from '@/lib/stockWeekForecast';
import { requireRole } from '@/server/auth';
import { HttpError, json, readJson, route } from '@/server/http';
import { saveWeekForecasts } from '@/server/model/stockWeekForecast';

// Saves per-ticker forecasts of a week's move: { forecasts: [{ symbol, weekOf
// (the Monday), predictedPct, reason }] }. The news job's stockOutlook task, to
// production. Admin only; a ticker's forecast for a week is replaced.
export const POST = route(async (request: NextRequest) => {
  await requireRole('admin', request);
  const body = await readJson<{ forecasts?: WeekForecastInput[] }>(request);
  if (!Array.isArray(body.forecasts) || !body.forecasts.length || body.forecasts.length > 60) throw new HttpError(400, '', { message: 'forecasts takes 1 to 60 items.' });
  const clean = body.forecasts.map(cleanWeekForecast);
  const bad = clean.find((c): c is { error: string } => 'error' in c);
  if (bad) throw new HttpError(400, '', { message: bad.error });
  await saveWeekForecasts(clean as CleanWeekForecast[]);
  return json({ saved: clean.length }, 201);
});
