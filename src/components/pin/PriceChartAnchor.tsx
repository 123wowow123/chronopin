'use client';

import { useEffect } from 'react';
import { usePathname } from 'next/navigation';

// A streamed pin can mount the sidebar after the browser's fragment scroll.
export function PriceChartAnchor() {
  const path = usePathname();
  useEffect(() => {
    if (window.location.hash !== '#component-prices') return;
    const frame = requestAnimationFrame(() => {
      document.getElementById('component-prices')?.scrollIntoView({ block: 'center' });
    });
    return () => cancelAnimationFrame(frame);
  }, [path]);
  return null;
}
