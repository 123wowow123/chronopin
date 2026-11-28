'use client';

import { useSyncExternalStore } from 'react';

// The ticker under the pointer, shared by every ticker link on the trades page
// so the same symbol lights up in all of them.
let hovered: string | null = null;
const listeners = new Set<() => void>();

export function hoverTicker(symbol: string | null) {
  if (hovered === symbol) return;
  hovered = symbol;
  listeners.forEach((l) => l());
}

export function useHoveredTicker(): string | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => void listeners.delete(l);
    },
    () => hovered,
    () => null,
  );
}

// Props for a ticker link: sets the shared hover on pointer or keyboard focus.
export const tickerHoverProps = (symbol: string) => ({
  onMouseEnter: () => hoverTicker(symbol),
  onMouseLeave: () => hoverTicker(null),
  // Keyboard focus only: a mouse click leaves focus behind, which would keep a stale ticker lit.
  onFocus: (e: { currentTarget: Element }) => {
    if (e.currentTarget.matches(':focus-visible')) hoverTicker(symbol);
  },
  onBlur: () => hoverTicker(null),
});

// A lit ticker: tinted, ringed and scaled up a little. Pair `TICKER_BASE` with it so the pop eases in and out.
export const TICKER_LIT = 'bg-accent/25 ring-2 ring-accent/25 scale-105';
export const TICKER_BASE = 'transition-transform duration-100 motion-reduce:transition-none';
