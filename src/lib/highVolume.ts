// "High volume day": a stock closes higher (an up day) or lower (a down day)
// than the day before on at least HIGH_VOLUME_MULTIPLE times its average volume
// of the ADV_DAYS trading days before it. Pure: the server reads the bars (src/server/stocks.ts).

export const HIGH_VOLUME_MULTIPLE = 2;
export const ADV_DAYS = 50;
// The most symbols one GET /api/trades/high-volume checks.
export const HIGH_VOLUME_SYMBOLS = 40;

export type DailyBar = { day: string; close: number; volume: number };

export type HighVolumeDay = {
  day: string;
  // The day's close against the previous close, as a fraction.
  change: number;
  // The day's volume over the average of the ADV_DAYS before it.
  multiple: number;
  // The latest close against the day's close, as a fraction.
  sinceChange: number;
  // The sessions after the day, to the latest close, that closed higher and
  // lower than the one before; an unchanged close counts as neither.
  up: number;
  down: number;
};

// The run of latest sessions that all closed the same way.
export type Trend = { dir: 'up' | 'down'; days: number } | null;

// How many sessions in a row, counting back from the latest, closed higher
// (or lower) than the close before: null when the latest close is unchanged
// or there are fewer than two bars. An unchanged close ends the run.
// `bars` may be in any order.
export function recentTrend(bars: DailyBar[]): Trend {
  const closes = [...bars].sort((a, b) => a.day.localeCompare(b.day)).map((b) => b.close);
  let days = 0;
  let dir: 'up' | 'down' | null = null;
  for (let i = closes.length - 1; i > 0; i--) {
    const move = closes[i] - closes[i - 1];
    const d = move > 0 ? 'up' : move < 0 ? 'down' : null;
    if (!d || (dir && d !== dir)) break;
    dir = d;
    days++;
  }
  return dir ? { dir, days } : null;
}

// The first calendar day ("YYYY-MM-DD", UTC) of a span of the last `days`
// days, today included.
export const highVolumeSince = (days: number, now: number = Date.now()) => new Date(now - (days - 1) * 86_400_000).toISOString().slice(0, 10);

// The qualifying days on or after `since` ("YYYY-MM-DD"), up and down days
// together (`change` tells which), newest first. `bars` may be in any order. A
// day with fewer than ADV_DAYS before it (a new listing) cannot qualify, nor
// can an unchanged close.
export function highVolumeDays(bars: DailyBar[], since: string): HighVolumeDay[] {
  const sorted = [...bars].sort((a, b) => a.day.localeCompare(b.day));
  const out: HighVolumeDay[] = [];
  let sum = 0;
  for (let i = 0; i < sorted.length; i++) {
    if (i >= ADV_DAYS) {
      const { day, close, volume } = sorted[i];
      const prev = sorted[i - 1].close;
      const average = sum / ADV_DAYS;
      if (day >= since && close !== prev && prev > 0 && average > 0 && volume >= HIGH_VOLUME_MULTIPLE * average) {
        let up = 0;
        let down = 0;
        for (let j = i + 1; j < sorted.length; j++) {
          if (sorted[j].close > sorted[j - 1].close) up++;
          else if (sorted[j].close < sorted[j - 1].close) down++;
        }
        out.push({ day, change: close / prev - 1, multiple: volume / average, sinceChange: sorted[sorted.length - 1].close / close - 1, up, down });
      }
      sum -= sorted[i - ADV_DAYS].volume;
    }
    sum += sorted[i].volume;
  }
  return out.reverse();
}

export const WEEKLY_AVERAGE_WEEKS = 200;

// How far the latest close is above (negative: below) the simple average of the
// last WEEKLY_AVERAGE_WEEKS weekly closes (each week's last close, weeks start
// Monday UTC), as a fraction; null with fewer weeks than that. `bars` may be in any order.
export function aboveWeeklyAverage(bars: DailyBar[]): number | null {
  const sorted = [...bars].sort((a, b) => a.day.localeCompare(b.day));
  const weeks = new Map<string, number>();
  for (const { day, close } of sorted) {
    const d = new Date(`${day}T00:00:00Z`);
    const monday = new Date(+d - ((d.getUTCDay() + 6) % 7) * 86_400_000).toISOString().slice(0, 10);
    weeks.set(monday, close);
  }
  const closes = [...weeks.entries()].sort(([a], [b]) => a.localeCompare(b)).map(([, c]) => c).slice(-WEEKLY_AVERAGE_WEEKS);
  if (closes.length < WEEKLY_AVERAGE_WEEKS || !sorted.length) return null;
  const average = closes.reduce((a, c) => a + c, 0) / closes.length;
  return average > 0 ? sorted[sorted.length - 1].close / average - 1 : null;
}
