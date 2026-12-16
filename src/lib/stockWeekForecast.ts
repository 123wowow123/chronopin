// A ticker's forecast move for one week (StockWeekForecast, 0279) and the move
// actually made so far. Pure.

import { normalizeSymbol } from './stocks';
import type { DailyBar } from './highVolume';

export const MAX_WEEK_REASON = 400;

export type WeekForecastInput = { symbol: string; weekOf: string; predictedPct: number; reason: string };
export type CleanWeekForecast = { symbol: string; weekOf: string; predictedPct: number; reason: string };

// The Monday (UTC, "YYYY-MM-DD") of the week a day falls in.
export function mondayOf(day: string): string {
  const d = new Date(`${day}T00:00:00Z`);
  return new Date(+d - ((d.getUTCDay() + 6) % 7) * 86_400_000).toISOString().slice(0, 10);
}

export function cleanWeekForecast(raw: WeekForecastInput): CleanWeekForecast | { error: string } {
  const symbol = normalizeSymbol(String(raw.symbol ?? ''));
  if (!symbol) return { error: 'not a ticker symbol' };
  const weekOf = String(raw.weekOf ?? '');
  if (!/^\d{4}-\d{2}-\d{2}$/.test(weekOf) || mondayOf(weekOf) !== weekOf) return { error: `${symbol}: weekOf must be the Monday, YYYY-MM-DD` };
  const pct = Number(raw.predictedPct);
  if (!Number.isFinite(pct) || pct < -100 || pct > 500) return { error: `${symbol}: predictedPct is a percentage from -100 to 500` };
  const reason = String(raw.reason ?? '').trim();
  if (reason.length < 30) return { error: `${symbol}: give the reasoning (at least 30 characters)` };
  if (reason.length > MAX_WEEK_REASON) return { error: `${symbol}: the reasoning is ${reason.length} characters; shorten it to ${MAX_WEEK_REASON} or fewer` };
  return { symbol, weekOf, predictedPct: Math.round(pct * 100) / 100, reason };
}

// The move so far in the week starting `weekOf`, as a fraction: the latest close
// against the last close before that Monday; null when there is no close in the
// week yet or none before it. `bars` may be in any order.
export function weekActual(bars: DailyBar[], weekOf: string): number | null {
  const sorted = [...bars].sort((a, b) => a.day.localeCompare(b.day));
  const before = sorted.filter((b) => b.day < weekOf).at(-1);
  const last = sorted.at(-1);
  if (!before || !last || last.day < weekOf || before.close <= 0) return null;
  return last.close / before.close - 1;
}

// Builds the hover tooltip for a locked weekly forecast percentage: includes
// the latest updated prediction line (when a later run updated it) followed by
// the reasoning.
export function weekForecastTooltip(updatedLine: string | null, reason: string | null | undefined): string | undefined {
  const parts = [updatedLine, reason].filter((s): s is string => Boolean(s));
  return parts.length ? parts.join('\n') : undefined;
}
