// The week's top bullish and bearish stock (StockOutlook, 0278): what the news
// job may save and what the Notable trades page shows. Pure.

import { normalizeSymbol } from './stocks';

export const OUTLOOK_SIDES = ['bullish', 'bearish'] as const;
export type OutlookSide = (typeof OUTLOOK_SIDES)[number];

export const MAX_RATIONALE = 600;
export const MAX_EVIDENCE = 6;

export type OutlookEvidence = { pinId: number; title: string };
export type OutlookPick = { side: OutlookSide; symbol: string; name: string | null; weekOf: string; rationale: string; evidence: OutlookEvidence[]; generatedAt: string };

export type OutlookInput = { side: string; symbol: string; name?: string | null; weekOf: string; rationale: string; evidence?: { pinId?: unknown; title?: unknown }[] };
export type CleanOutlook = Omit<OutlookPick, 'generatedAt'>;

// The pick as the table stores it, or the reason it cannot be saved.
export function cleanOutlook(raw: OutlookInput): CleanOutlook | { error: string } {
  const side = OUTLOOK_SIDES.find((s) => s === raw.side);
  if (!side) return { error: `side must be ${OUTLOOK_SIDES.join(' or ')}` };
  const symbol = normalizeSymbol(String(raw.symbol ?? ''));
  if (!symbol) return { error: `${side}: not a ticker symbol` };
  if (!/^\d{4}-\d{2}-\d{2}$/.test(String(raw.weekOf ?? ''))) return { error: `${side}: weekOf must be YYYY-MM-DD` };
  const rationale = String(raw.rationale ?? '').trim();
  if (rationale.length < 40) return { error: `${side}: give the reasoning (at least 40 characters)` };
  // Rejected, never cut: a sliced sentence reads as a mistake on the page.
  if (rationale.length > MAX_RATIONALE) return { error: `${side}: the reasoning is ${rationale.length} characters; shorten it to ${MAX_RATIONALE} or fewer` };
  const evidence: OutlookEvidence[] = [];
  for (const e of raw.evidence ?? []) {
    const pinId = Number(e.pinId);
    if (Number.isInteger(pinId) && pinId > 0 && !evidence.some((x) => x.pinId === pinId)) evidence.push({ pinId, title: String(e.title ?? '').trim().slice(0, 200) });
  }
  if (!evidence.length) return { error: `${side}: cite at least one pin as evidence` };
  return { side, symbol, name: raw.name ? String(raw.name).trim().slice(0, 255) || null : null, weekOf: raw.weekOf, rationale, evidence: evidence.slice(0, MAX_EVIDENCE) };
}

// A stock cannot be both the week's best and worst.
export function outlookProblem(picks: CleanOutlook[]): string | null {
  const sides = new Set(picks.map((p) => p.side));
  if (sides.size !== picks.length) return 'one pick per side';
  const symbols = new Set(picks.map((p) => p.symbol));
  return symbols.size !== picks.length ? 'the bullish and bearish stock must differ' : null;
}

// One stock's run on a side of a past or current week (StockOutlookHistory),
// with what the price then did.
export type OutlookRecord = {
  weekOf: string;
  side: OutlookSide;
  symbol: string;
  name: string | null;
  rationale: string;
  evidence: OutlookEvidence[];
  pickedAt: string;
};

const newYork = new Intl.DateTimeFormat('en-CA', { timeZone: 'America/New_York', year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', hourCycle: 'h23' });

// The stock's move for a pick, as a fraction: from the last close known when it
// was picked (never earlier than the close before the week's Monday) to the
// week's last close. A pick made mid-week is not credited with the days already
// gone. null while no session has closed since. `bars` may be in any order.
export function pickMove(bars: { day: string; close: number }[], weekOf: string, pickedAt: string): number | null {
  const parts = Object.fromEntries(newYork.formatToParts(new Date(pickedAt)).map((p) => [p.type, p.value]));
  const pickDay = `${parts.year}-${parts.month}-${parts.day}`;
  // Before the 16:00 close, the pick day's own close was not yet known.
  const known = (day: string) => day < weekOf || day < pickDay || (day === pickDay && Number(parts.hour) >= 16);
  const sunday = new Date(Date.parse(`${weekOf}T00:00:00Z`) + 6 * 86_400_000).toISOString().slice(0, 10);
  const sorted = bars.filter((b) => b.day <= sunday).sort((a, b) => a.day.localeCompare(b.day));
  const base = sorted.filter((b) => known(b.day)).at(-1);
  const last = sorted.at(-1);
  if (!base || !last || last.day <= base.day || last.day < weekOf || base.close <= 0) return null;
  return last.close / base.close - 1;
}

// Did the price go the way the side said? null while there is no move to judge.
export function pickHit(side: OutlookSide, move: number | null): boolean | null {
  if (move == null) return null;
  return side === 'bullish' ? move > 0 : move < 0;
}

// A week's forecast percentage counts only if it was saved before that week's
// Friday close (20:00 UTC, the earlier of the two clock-change offsets): one
// saved afterwards knew the answer.
export function forecastInTime(weekOf: string, createdAt: string): boolean {
  return Date.parse(createdAt) < Date.parse(`${weekOf}T20:00:00Z`) + 4 * 86_400_000;
}
