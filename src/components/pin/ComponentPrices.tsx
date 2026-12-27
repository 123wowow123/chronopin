import type { Translator } from '@/lib/i18n/translate';

import { PriceChartAnchor } from './PriceChartAnchor';
import type { ReactNode } from 'react';
import { componentTrends, dates, months, sources, type Trend } from '@/lib/componentPrices';

const vendors = { CPU: 'cpu.live', RAM: 'rams.live', SSD: 'ssd.live' };
export function ComponentPrices({ title, description, t, children }: {
  title: string; description?: string; t: Translator; children?: ReactNode;
}) {
  const trends = componentTrends(title, description);
  if (!trends.length) return null;
  return (
    <section id="component-prices" className="mt-4 grid scroll-mt-24 gap-4 rounded-xl border border-line p-3">
      <PriceChartAnchor />
      {trends.map(trend => <Chart key={trend.name} trend={trend} t={t} />)}
      {children}
    </section>
  );
}

function Chart({ trend: { kind, name, values }, t }: { trend: Trend; t: Translator }) {
  const gpu = kind === 'GPU';
  const timeline = gpu ? months : dates;
  const peak = Math.max(...values);
  const label = gpu ? t('pin.componentPrices') : kind === 'CPU' ? t('pin.cpuLow') : t('pin.marketMedian');
  const month = new Intl.DateTimeFormat(t.locale, { month: 'short', day: gpu ? undefined : 'numeric', timeZone: 'UTC' });
  const dollars = new Intl.NumberFormat(t.locale, { maximumFractionDigits: 2 });
  const change = new Intl.NumberFormat(t.locale, { style: 'percent', signDisplay: 'exceptZero', maximumFractionDigits: 1 });
  return (
    <div className="grid gap-2 tabular-nums">
      <h2 className="text-xs font-semibold text-muted">{label} · USD · 2026</h2>
      <h3 className="flex justify-between text-sm font-semibold">
        <bdi>{gpu ? name : kind + ' · ' + name}</bdi>
        <bdi>{change.format(values[3] / values[0] - 1)}</bdi>
      </h3>
      <ol dir="ltr" className="grid grid-cols-4 gap-1 text-center text-xs">
        {values.map((value, i) => (
          <li key={timeline[i]}>
            <div className="flex h-24 flex-col items-center justify-end gap-1">
              <span>${dollars.format(value)}</span>
              <span aria-hidden className="w-3/5 rounded-t bg-accent" style={{ height: 72 * value / peak }} />
            </div>
            <time className="block border-t border-line pt-1 text-muted" dateTime={timeline[i]}>
              {month.format(new Date(timeline[i] + (gpu ? '-01' : '') + 'T00:00Z'))}
            </time>
          </li>
        ))}
      </ol>
      <div className="flex gap-3 text-xs text-link">
        {gpu ? sources.map((url, i) => <a key={url} className="underline" href={url}>TechSpot Q{i + 3}</a>)
          : <a className="underline" href={'https://' + vendors[kind] + '/price-trends'}>{vendors[kind]}</a>}
      </div>
    </div>
  );
}
