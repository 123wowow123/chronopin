// Google search interest for a stock over the last days, for the trades page's
// "Searches" column. Google has no public API: this is the same pair of calls
// trends.google.com makes (explore, for a token, then widgetdata/multiline), keyless,
// with the cookie its home page sets. It throttles hard (429), so each answer is kept
// for hours, a failure is remembered briefly, and the reads run a few at a time.

import { getSearchInterest, saveSearchInterest } from './model/stockSearchInterest';
import log from './util/log';

const UA = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36';
const BASE = 'https://trends.google.com/trends';
const TIMEOUT_MS = 10_000;
const KEEP_MS = 3 * 3_600_000;
// When Google fails or throttles, the line stored by the last good read (page view or news job) is served if younger than this.
const STORED_HOURS = 36;
const FAILED_MS = 5 * 60_000;
const COOKIE_MS = 3_600_000;

export const TREND_DAYS = 3;

type Kept = { at: number; series: number[] | null };
const kept = ((globalThis as any).__chronopinGoogleTrends ??= new Map<string, Kept>()) as Map<string, Kept>;
let cookie: { at: number; value: string } | null = null;
// One read at a time, never in parallel: 4 then 2 at once made Google answer 429 to most of a
// table, and a burst locks this IP out for a long while.
let chain: Promise<unknown> = Promise.resolve();
const inFlight = new Map<string, Promise<number[] | null>>();

function slot<T>(fn: () => Promise<T>): Promise<T> {
  const run = chain.then(fn);
  chain = run.catch(() => undefined);
  return run;
}

const strip = (body: string) => JSON.parse(body.replace(/^\)\]\}',?\n/, ''));

async function readCookie(): Promise<string> {
  if (cookie && Date.now() - cookie.at < COOKIE_MS) return cookie.value;
  const res = await fetch(`${BASE}/`, { headers: { 'user-agent': UA }, signal: AbortSignal.timeout(TIMEOUT_MS), cache: 'no-store' });
  const value = res.headers.getSetCookie().map((c) => c.split(';')[0]).join('; ');
  cookie = { at: Date.now(), value };
  return value;
}

async function read(keyword: string): Promise<number[]> {
  const headers = { 'user-agent': UA, cookie: await readCookie() };
  const init = { headers, signal: AbortSignal.timeout(TIMEOUT_MS), cache: 'no-store' as const };
  const req = { comparisonItem: [{ keyword, geo: 'US', time: 'now 7-d' }], category: 0, property: '' };
  const explore = await fetch(`${BASE}/api/explore?hl=en-US&tz=0&req=${encodeURIComponent(JSON.stringify(req))}`, init);
  if (!explore.ok) throw new Error(`google trends explore ${explore.status}`);
  const widget = strip(await explore.text()).widgets?.find((w: { id: string }) => w.id === 'TIMESERIES');
  if (!widget) throw new Error('google trends: no timeseries widget');
  const lines = await fetch(`${BASE}/api/widgetdata/multiline?hl=en-US&tz=0&req=${encodeURIComponent(JSON.stringify(widget.request))}&token=${widget.token}`, init);
  if (!lines.ok) throw new Error(`google trends multiline ${lines.status}`);
  const points: { time: string; value: number[] }[] = strip(await lines.text()).default?.timelineData ?? [];
  // The last TREND_DAYS days of the hourly points, the current partial hour included.
  const from = Date.now() / 1000 - TREND_DAYS * 86_400;
  const recent = points.filter((p) => Number(p.time) >= from).map((p) => p.value[0] ?? 0);
  // Rescaled so the days' own peak is 100: Google scaled them against the whole week.
  const peak = Math.max(...recent, 0);
  return peak ? recent.map((v) => Math.round((v / peak) * 100)) : recent;
}

// 0-100 interest per hour for the last TREND_DAYS days, scaled to the peak of those days, or null when it gave nothing.
export function stockSearchInterest(symbol: string): Promise<number[] | null> {
  const key = `${symbol}:${TREND_DAYS}`;
  const hit = kept.get(key);
  if (hit && Date.now() - hit.at < (hit.series ? KEEP_MS : FAILED_MS)) return Promise.resolve(hit.series);
  const pending = inFlight.get(key);
  if (pending) return pending;
  const run = slot(async () => {
    try {
      const series = await read(`${symbol} stock`);
      kept.set(key, { at: Date.now(), series: series.length ? series : null });
      if (series.length) await saveSearchInterest([{ symbol, series }], TREND_DAYS).catch((err) => log.warn(`search interest save ${symbol}:`, err instanceof Error ? err.message : err));
      return series.length ? series : null;
    } catch (err) {
      log.warn(`google trends ${symbol}:`, err instanceof Error ? err.message : err);
      cookie = null;
      // The backup: the last line stored for it, if recent enough.
      const stored = (await getSearchInterest([symbol], TREND_DAYS, STORED_HOURS).catch(() => new Map<string, number[]>())).get(symbol) ?? null;
      // Tried against Google again after FAILED_MS, not KEEP_MS.
      kept.set(key, { at: Date.now() - (KEEP_MS - FAILED_MS), series: stored });
      return stored;
    }
  }).finally(() => inFlight.delete(key));
  inFlight.set(key, run);
  return run;
}
