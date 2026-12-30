'use client';

import { useEffect, useState } from 'react';
import { api } from '@/lib/client/api';

// Google search interest per ticker (hourly, 0-100, last 3 days): undefined while
// being read, null when Google gave nothing.
export type Interest = Record<string, number[] | null>;
// Tickers asked at a time; the server reads Google a few at a time, so rows fill in.
const INTEREST_BATCH = 8;
const interestCache = new Map<string, number[] | null>();

// The searches column's data for the rows on screen: what is already read, and the rest fetched in small batches.
export function useSearchInterest(symbols: string[]): Interest {
  const [read, setRead] = useState<Interest>({});
  const list = symbols.join(',');
  useEffect(() => {
    let stale = false;
    const todo = list ? list.split(',').filter((s) => !interestCache.has(s)) : [];
    void (async () => {
      for (let i = 0; i < todo.length && !stale; i += INTEREST_BATCH) {
        const batch = todo.slice(i, i + INTEREST_BATCH);
        let series: Interest = Object.fromEntries(batch.map((s) => [s, null]));
        try {
          series = (await api.get<{ series: Interest }>(`/api/trades/search-interest?symbols=${encodeURIComponent(batch.join(','))}`)).series;
        } catch {
          // Keep null values for this batch and continue with the remaining symbols.
        }
        for (const s of batch) interestCache.set(s, series[s] ?? null);
        if (!stale) setRead((r) => ({ ...r, ...Object.fromEntries(batch.map((s) => [s, series[s] ?? null])) }));
      }
    })();
    return () => {
      stale = true;
    };
  }, [list]);
  return Object.fromEntries((list ? list.split(',') : []).flatMap((s) => (interestCache.has(s) ? [[s, interestCache.get(s)!]] : s in read ? [[s, read[s]]] : [])));
}

// A small line of hourly search interest, drawn against the 0-100 scale so rows compare.
export function Sparkline({ symbol, values, label }: { symbol: string; values: number[]; label: string }) {
  const W = 56;
  const H = 16;
  const PAD = 1.5;
  const x = (i: number) => PAD + (i / Math.max(values.length - 1, 1)) * (W - 2 * PAD);
  const y = (v: number) => H - PAD - (Math.min(Math.max(v, 0), 100) / 100) * (H - 2 * PAD);
  return (
    <a href={`https://trends.google.com/trends/explore?q=${encodeURIComponent(`${symbol} stock`)}&geo=US&date=now%207-d`} target="_blank" rel="noopener noreferrer" title={label} className="inline-block rounded-sm align-middle hover:opacity-70">
    <svg role="img" aria-label={label} viewBox={`0 0 ${W} ${H}`} width={W} height={H} className="block text-accent">
      <title>{label}</title>
      <polyline points={values.map((v, i) => `${x(i).toFixed(1)},${y(v).toFixed(1)}`).join(' ')} fill="none" stroke="currentColor" strokeWidth="1.25" strokeLinejoin="round" strokeLinecap="round" />
      <circle cx={x(values.length - 1)} cy={y(values[values.length - 1])} r="1.75" fill="currentColor" />
    </svg>
    </a>
  );
}
