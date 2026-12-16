// The stockOutlook task (docs/okf/scraping/daily-jobs.md#stockoutlook): the
// evidence the run weighs to pick the week's top bullish and bearish stock for
// the Notable trades page, and the save that goes here and to production.

import { aboveWeeklyAverage, highVolumeDays, highVolumeSince, recentTrend } from '@/lib/highVolume';
import { cleanOutlook, outlookProblem, type CleanOutlook, type OutlookInput } from '@/lib/stockOutlook';
import * as db from '../db';
import { getStockOutlook, saveStockOutlook } from '../model/stockOutlook';
import { fetchDailyBars } from '../stocks';
import { stockSearchInterest, TREND_DAYS } from '../googleTrends';
import { cleanWeekForecast, type CleanWeekForecast, type WeekForecastInput } from '@/lib/stockWeekForecast';
import { saveWeekForecasts } from '../model/stockWeekForecast';
import { stockOutlookEvidenceRequest, stockOutlookRequest, stockSearchInterestRequest, stockWeekForecastRequest } from './pinApi';

const TOP = 30;
const PIN_TITLES = 6;

type Row = { symbol: string; name: string | null; pins: number; sentiment: number | null; titles: { id: number; title: string; start: string; sentiment: number | null }[] };

// Per stock, the pins about it from a week back to a week ahead: the count, the
// mean sentiment (-1 to 1, where scored) and the newest titles; then its
// price momentum from Nasdaq. Most-covered first.
export async function localOutlookEvidence() {
  const rows = await db.query<Row>(
    `SELECT t."symbol", max(t."name") AS "name", count(DISTINCT p."id")::int AS "pins", avg(s."sentiment")::float AS "sentiment",
       (array_agg(jsonb_build_object('id', p."id", 'title', p."title", 'start', to_char(p."utcStartDateTime", 'YYYY-MM-DD'), 'sentiment', s."sentiment")
         ORDER BY p."utcStartDateTime" DESC))[1:${PIN_TITLES}] AS "titles"
     FROM "PinTicker" t
     JOIN "Pin" p ON p."id" = t."pinId" AND p."utcDeletedDateTime" IS NULL
       AND p."utcStartDateTime" BETWEEN now() - interval '7 days' AND now() + interval '7 days'
     LEFT JOIN "PinSentiment" s ON s."pinId" = p."id"
     WHERE t."utcRemovedDateTime" IS NULL AND t."assetClass" = 'stocks'
     GROUP BY t."symbol" ORDER BY count(DISTINCT p."id") DESC, t."symbol" LIMIT ${TOP}`,
  );
  const since = highVolumeSince(14);
  const stocks = [];
  for (const row of rows) {
    // Nasdaq's table runs newest first: oldest first here, so .at(-1) is the latest session.
    const bars = (await fetchDailyBars(row.symbol).catch(() => [])).sort((a, b) => a.day.localeCompare(b.day));
    const last = bars.at(-1);
    const week = bars.at(-6);
    stocks.push({
      ...row,
      lastClose: last?.close ?? null,
      lastDay: last?.day ?? null,
      fiveSessionChange: last && week ? last.close / week.close - 1 : null,
      streak: bars.length ? recentTrend(bars) : null,
      aboveWeekly: bars.length ? aboveWeeklyAverage(bars) : null,
      highVolumeDays: bars.length ? highVolumeDays(bars, since).map((d) => ({ day: d.day, change: d.change, multiple: d.multiple })) : [],
    });
  }
  return { current: await getStockOutlook(), stocks };
}

// The evidence the run weighs. When the run writes to production it is read
// there: the local database lags production's pins (a stale local copy once
// showed Lululemon's results on Dec 10 after production had them on Dec 8).
// `source` says which was read; `warning` appears when production could not be.
export async function stockOutlookEvidence() {
  const production = await stockOutlookEvidenceRequest().catch((err) => ({ error: (err as Error).message }));
  if (production && !('error' in production)) return { source: 'production' as const, ...(await withSearchInterest(production)) };
  const local = await withSearchInterest(await localOutlookEvidence());
  return production
    ? { source: 'local' as const, warning: `Production evidence unavailable (${production.error}); this is the local database, which may be stale. Check dates of cited pins with get_pin before relying on them.`, ...local }
    : { source: 'local' as const, ...local };
}

// Google search interest in each stock over the last TREND_DAYS days (the "Searches"
// line on /trades), summarised for the run: `now` is the latest hour and `peak` the
// busiest, both 0-100 against the busiest hour of those days; `lastDay` is the last
// 24 hours' mean over the days before it as a ratio (above 1: more searched than
// before). null when Google gave nothing; read one ticker at a time, kept for hours.
export type SearchInterest = { now: number; peak: number; lastDay: number | null } | null;

export function summariseInterest(series: number[] | null): SearchInterest {
  if (!series?.length) return null;
  const mean = (v: number[]) => v.reduce((a, b) => a + b, 0) / v.length;
  const last = series.slice(-24);
  const before = series.slice(0, -24);
  const base = before.length ? mean(before) : 0;
  return { now: series.at(-1)!, peak: Math.max(...series), lastDay: base ? Math.round((mean(last) / base) * 100) / 100 : null };
}

async function withSearchInterest<T extends { stocks: unknown[] }>(evidence: T) {
  const stocks = [];
  const read: Record<string, number[]> = {};
  // Serial, and each read is stored here as it is made (googleTrends.ts).
  for (const stock of evidence.stocks as { symbol: string }[]) {
    const series = await stockSearchInterest(stock.symbol).catch(() => null);
    if (series) read[stock.symbol] = series;
    stocks.push({ ...stock, searchInterest: summariseInterest(series) });
  }
  // Production serves its own stored lines: send it these so a page view never calls Google.
  const production = Object.keys(read).length ? await stockSearchInterestRequest(read).catch((err) => ({ error: (err as Error).message })) : null;
  return { ...evidence, searchInterestDays: TREND_DAYS, ...(production && 'error' in production ? { searchInterestWarning: `Production did not take the lines (${production.error}).` } : {}), stocks };
}

// Every cited pin must exist; its title is the pin's own, so a pick never
// shows a title the run mistyped. Returns the picks with titles filled in.
export async function verifyEvidencePins<T extends { side: string; evidence: { pinId: number; title: string }[] }>(picks: T[]): Promise<T[]> {
  const ids = [...new Set(picks.flatMap((p) => p.evidence.map((e) => e.pinId)))];
  const rows = await db.query<{ id: number; title: string }>(`SELECT "id", "title" FROM "Pin" WHERE "id" = ANY($1) AND "utcDeletedDateTime" IS NULL`, [ids]);
  const titles = new Map(rows.map((r) => [r.id, r.title]));
  return picks.map((p) => {
    const missing = p.evidence.find((e) => !titles.has(e.pinId));
    if (missing) throw new Error(`${p.side}: pin ${missing.pinId} does not exist`);
    return { ...p, evidence: p.evidence.map((e) => ({ pinId: e.pinId, title: titles.get(e.pinId)!.slice(0, 200) })) };
  });
}

// Saves the picks here, then on production when the run writes there.
export async function saveOutlook(raw: OutlookInput[]) {
  const clean = raw.map(cleanOutlook);
  const bad = clean.find((c): c is { error: string } => 'error' in c);
  if (bad) throw new Error(bad.error);
  const problem = outlookProblem(clean as CleanOutlook[]);
  if (problem) throw new Error(problem);
  // Production checks the pins against its own copy; the local copy may lack a pin production has, so a miss here only warns.
  let picks = clean as CleanOutlook[];
  let warning: string | undefined;
  try {
    picks = await verifyEvidencePins(picks);
  } catch (err) {
    warning = `Local check: ${(err as Error).message} (the local database may be behind production)`;
  }
  const production = await stockOutlookRequest(raw).catch((err) => ({ error: (err as Error).message }));
  await saveStockOutlook(picks);
  return { saved: picks.length, production, warning };
}

// Saves per-ticker forecasts of the week's move here, then on production when the run writes there.
export async function saveWeekForecastItems(raw: WeekForecastInput[]) {
  const clean = raw.map(cleanWeekForecast);
  const bad = clean.find((c): c is { error: string } => 'error' in c);
  if (bad) throw new Error(bad.error);
  const production = await stockWeekForecastRequest(raw).catch((err) => ({ error: (err as Error).message }));
  await saveWeekForecasts(clean as CleanWeekForecast[]);
  return { saved: clean.length, production };
}
