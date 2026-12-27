import type { Translator } from '@/lib/i18n/translate';

import { PriceChartAnchor } from './PriceChartAnchor';
import type { ReactNode } from 'react';
import type { ForecastLine } from '@/lib/industryForecast';
import { feeds, feedKeys, productUrl, trendUrl, componentTrends, dates, months, sources, type Trend } from '@/lib/componentPrices';

const vendors = { CPU: 'cpu.live', RAM: 'rams.live', SSD: 'ssd.live' };
export function ComponentPrices({ title, description, t, children, history = [] }: {
  title: string; description?: string; t: Translator; children?: ReactNode; history?: ForecastLine[];
}) {
  const trends = componentTrends(title, description);
  if (!trends.length) return null;
  return (
    <section id="component-prices" className="mt-4 grid scroll-mt-24 gap-4 rounded-xl border border-line p-3">
      <PriceChartAnchor />
      {trends.map(trend => <Chart history={history.find(line => line.label === trend.name)} key={trend.name} trend={trend} t={t} />)}
      {children}
    </section>
  );
}

function Chart({ trend: { kind, name, values: seed }, t, history }: { trend: Trend; t: Translator; history?: ForecastLine }) {
  const gpu = kind === 'GPU';
  const key = feedKeys.find(k => feeds[k].names.includes(name));
  const points = history?.points.slice(-4) ?? [];
  const live = !!key && points.length > 0;
  // Keep monthly observations until four dated store readings are available.
  const prior = (gpu ? months : dates).map((x, i) => ({ x, value: seed[i] }))
    .filter(p => !live || p.x < points[0].x.slice(0, p.x.length));
  const visible = [...prior, ...points].slice(-4);
  const timeline = visible.map(p => p.x);
  const values = visible.map(p => p.value);
  const monthly = timeline.some(x => x.length === 7);
  const years = [...new Set(timeline.map(x => x.slice(0, 4)))].join('–');
  const peak = Math.max(...values);
  const label = gpu ? t('pin.componentPrices') : kind === 'CPU' ? t('pin.cpuLow') : t('pin.marketMedian');
  const month = new Intl.DateTimeFormat(t.locale, { month: 'short', timeZone: 'UTC' });
  const day = new Intl.DateTimeFormat(t.locale, { month: 'short', day: 'numeric', timeZone: 'UTC' });
  const dollars = new Intl.NumberFormat(t.locale, { maximumFractionDigits: 2 });
  const change = new Intl.NumberFormat(t.locale, { style: 'percent', signDisplay: 'exceptZero', maximumFractionDigits: 1 });
  return (
    <div className="grid gap-2 tabular-nums">
      <h2 className="text-xs font-semibold text-muted">{label} · USD · {years}</h2>
      <h3 className="flex justify-between text-sm font-semibold">
        <bdi>{gpu ? name : kind + ' · ' + name}</bdi>
        {values.length > 1 && <bdi>{change.format(values[values.length - 1] / values[0] - 1)}</bdi>}
      </h3>
      <ol dir="ltr" className="grid gap-1 text-center text-xs" style={{ gridTemplateColumns: `repeat(${values.length}, minmax(0, 1fr))` }}>
        {values.map((value, i) => (
          <li key={timeline[i]}>
            <div className="flex h-24 flex-col items-center justify-end gap-1">
              <span>${dollars.format(value)}</span>
              <span aria-hidden className="w-3/5 rounded-t bg-accent" style={{ height: 72 * value / peak }} />
            </div>
            <time className="block border-t border-line pt-1 text-muted" dateTime={timeline[i]}>
              {(timeline[i].length === 7 ? month : day).format(new Date(timeline[i] + (timeline[i].length === 7 ? '-01' : '') + 'T00:00Z'))}
            </time>
          </li>
        ))}
      </ol>
      <div className="flex flex-wrap gap-3 text-xs text-link">
        {monthly && sources.map((url, i) => <a key={url} className="underline" href={url}>TechSpot Q{i + 3}</a>)}
        {live && <a className="underline" href={gpu || kind === 'CPU' ? productUrl(key, name) : trendUrl(key)}>{feeds[key].host}</a>}
        {!live && !gpu && <a className="underline" href={'https://' + vendors[kind] + '/price-trends'}>{vendors[kind]}</a>}
      </div>
    </div>
  );
}
