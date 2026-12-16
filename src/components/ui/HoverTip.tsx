'use client';

import { useCallback, useEffect, useRef, useState, type PointerEvent, type ReactNode } from 'react';
import { createPortal } from 'react-dom';

// How long a mouse rests on something before its tooltip shows.
const TIP_MS = 300;

// The rounded tooltip over a count in a card's footer (reactions, views),
// drawn on the body so that a card or tile cannot clip it. Spread the two
// handlers on what it describes and render `tip(words)` beside it. A mouse
// only, and hidden from screen readers: what it describes says the same in its
// aria-label.
export function useHoverTip() {
  const [at, setAt] = useState<{ bottom: number; right: number } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const hide = useCallback(() => {
    clearTimeout(timer.current);
    setAt(null);
  }, []);
  useEffect(() => () => clearTimeout(timer.current), []);
  useEffect(() => {
    if (!at) return;
    window.addEventListener('scroll', hide, true);
    return () => window.removeEventListener('scroll', hide, true);
  }, [at, hide]);

  const onPointerEnter = (event: PointerEvent<HTMLElement>) => {
    if (event.pointerType !== 'mouse') return;
    const over = event.currentTarget;
    timer.current = setTimeout(() => {
      const rect = over.getBoundingClientRect();
      setAt({ bottom: window.innerHeight - rect.top + 6, right: Math.max(8, window.innerWidth - rect.right) });
    }, TIP_MS);
  };

  const tip = (words: ReactNode) =>
    at
      ? createPortal(
          <span
            aria-hidden
            dir="auto"
            data-hover-tip
            style={at}
            className="pointer-events-none fixed z-50 rounded-full border border-line bg-popover px-3 py-1.5 text-sm whitespace-pre text-ink tabular-nums shadow-lg shadow-shade/40"
          >
            {words}
          </span>,
          document.body,
        )
      : null;

  return { onPointerEnter, onPointerLeave: hide, hide, tip };
}
