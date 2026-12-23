import { forecastInTime, pickHit, pickMove, type OutlookRecord, type OutlookSide } from '@/lib/stockOutlook';
import { mondayOf } from '@/lib/stockWeekForecast';
import { outlookHistory } from '../model/stockOutlook';
import { weekForecasts } from '../model/stockWeekForecast';
import { fetchDailyBars } from '../stocks';

export type ScoredPick = OutlookRecord & { forecast: number | null; move: number | null; hit: boolean | null };
export type OutlookWeek = { weekOf: string; open: boolean; picks: ScoredPick[] };

// The past picks scored against the price, by week, and each side's hit count
// over the finished weeks. A week is open until its Friday close (New York is at
// least four hours behind UTC, so 21:00 UTC Friday is past it all year).
export async function outlookTrackRecord() {
  const records = await outlookHistory();
  const symbols = [...new Set(records.map((r) => r.symbol))];
  const bars = new Map(await Promise.all(symbols.map(async (s) => [s, await fetchDailyBars(s).catch(() => [])] as const)));
  const summary: Record<OutlookSide, { hits: number; judged: number }> = { bullish: { hits: 0, judged: 0 }, bearish: { hits: 0, judged: 0 } };
  const weeks: OutlookWeek[] = [];
  const thisWeek = mondayOf(new Date().toISOString().slice(0, 10));
  for (const weekOf of [...new Set(records.map((r) => r.weekOf))]) {
    const inWeek = records.filter((r) => r.weekOf === weekOf);
    const forecasts = new Map((await weekForecasts(weekOf, inWeek.map((r) => r.symbol))).map((f) => [f.symbol, f]));
    const open = weekOf >= thisWeek && Date.now() < Date.parse(`${weekOf}T21:00:00Z`) + 4 * 86_400_000;
    const picks = inWeek.map((r) => {
      const f = forecasts.get(r.symbol);
      const move = pickMove(bars.get(r.symbol) ?? [], weekOf, r.pickedAt);
      const hit = pickHit(r.side, move);
      if (!open && hit != null) {
        summary[r.side].judged += 1;
        if (hit) summary[r.side].hits += 1;
      }
      return { ...r, forecast: f && forecastInTime(weekOf, f.createdAt) ? f.predictedPct : null, move, hit };
    });
    weeks.push({ weekOf, open, picks });
  }
  return { weeks, summary };
}
