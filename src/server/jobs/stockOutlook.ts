// The stockOutlook task (docs/okf/scraping/daily-jobs.md#stockoutlook): the
// evidence the run weighs to pick the week's top bullish and bearish stock for
// the Notable trades page, and the save that goes here and to production.

import { aboveWeeklyAverage, highVolumeDays, highVolumeSince, recentTrend } from '@/lib/highVolume';
import { cleanOutlook, outlookProblem, type CleanOutlook, type OutlookInput } from '@/lib/stockOutlook';
import * as db from '../db';
import { getStockOutlook, saveStockOutlook } from '../model/stockOutlook';
import { fetchDailyBars } from '../stocks';
import { stockOutlookRequest } from './pinApi';

const TOP = 30;
const PIN_TITLES = 6;

type Row = { symbol: string; name: string | null; pins: number; sentiment: number | null; titles: { id: number; title: string; start: string; sentiment: number | null }[] };

// Per stock, the pins about it from a week back to a week ahead: the count, the
// mean sentiment (-1 to 1, where scored) and the newest titles; then its
// price momentum from Nasdaq. Most-covered first.
export async function stockOutlookEvidence() {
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
    const bars = await fetchDailyBars(row.symbol).catch(() => []);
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

// Saves the picks here, then on production when the run writes there.
export async function saveOutlook(raw: OutlookInput[]) {
  const clean = raw.map(cleanOutlook);
  const bad = clean.find((c): c is { error: string } => 'error' in c);
  if (bad) throw new Error(bad.error);
  const picks = clean as CleanOutlook[];
  const problem = outlookProblem(picks);
  if (problem) throw new Error(problem);
  await saveStockOutlook(picks);
  const production = await stockOutlookRequest(raw).catch((err) => ({ error: (err as Error).message }));
  return { saved: picks.length, production };
}
