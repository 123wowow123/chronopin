'use client';

import { useEffect, useState, type RefObject } from 'react';

// Keep the anchor in the layout for hash navigation, prepend compensation,
// scroll restoration and impression tracking. Only release its expensive
// contents. The initial server and hydration renders are identical.
const callbacks = new WeakMap<Element, (height: number | null) => void>();
let observer: IntersectionObserver | undefined;

function windowObserver() {
  return observer ??= new IntersectionObserver((entries) => {
    for (const entry of entries) {
      const el = entry.target;
      // Hidden responsive columns also generate zero-sized entries. A zero
      // placeholder remounts when the column is displayed near the viewport.
      const keep = entry.isIntersecting || el.matches(':focus-within') ||
        el.querySelector('dialog[open], [aria-expanded="true"]') ||
        Array.from(el.querySelectorAll('video, audio')).some((media) => !(media as HTMLMediaElement).paused);
      callbacks.get(el)?.(keep ? null : entry.boundingClientRect.height);
    }
  }, { rootMargin: '1600px 0px' });
}

export function useCardWindow(ref: RefObject<HTMLDivElement | null>, enabled: boolean) {
  const [height, setHeight] = useState<number | null>(null);
  useEffect(() => {
    const el = ref.current;
    if (!enabled || !el || typeof IntersectionObserver === 'undefined') return;
    const io = windowObserver();
    callbacks.set(el, setHeight);
    io.observe(el);
    return () => {
      callbacks.delete(el);
      io.unobserve(el);
    };
  }, [enabled, ref]);
  return enabled ? height : null;
}
