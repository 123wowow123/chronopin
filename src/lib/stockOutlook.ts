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
