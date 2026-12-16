'use client';

import { useEffect, useState } from 'react';
import Anchor from '@/components/ui/Anchor';
import { api } from '@/lib/client/api';
import { useLocale, useT } from '@/lib/client/i18n';
import { stockFormats } from '@/lib/i18n/numbers';
import type { CompetitorTicker } from '@/server/model/companyRelation';

type Quote = { price: number; changePercent: number | null };

// One competitor as a pill: symbol, price and the day's move, opening Yahoo.
// The live feed is keyed by pin, so the quote is read once from the stock API.
function Pill({ competitor }: { competitor: CompetitorTicker }) {
  const [quote, setQuote] = useState<Quote | null>(null);
  const { usd } = stockFormats(useLocale());
  const { symbol, name, note } = competitor;

  useEffect(() => {
    let live = true;
    api
      .get<Quote>(`/api/stocks/${encodeURIComponent(symbol)}`)
      .then((q) => live && setQuote(q))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [symbol]);

  const change = quote?.changePercent;
  return (
    <Anchor
      href={`https://finance.yahoo.com/quote/${encodeURIComponent(symbol.replace('.', '-'))}/`}
      target="_blank"
      rel="noopener nofollow"
      title={[name, note].filter(Boolean).join(' - ')}
      className="inline-flex items-center gap-1.5 rounded-full bg-panel px-3 py-1 text-sm ring-1 ring-line ring-inset hover:bg-raised hover:no-underline"
    >
      <span className="font-semibold tracking-wide text-ink">{symbol}</span>
      {quote ? <span className="tabular-nums text-ink/90">{usd.format(quote.price)}</span> : null}
      {change != null ? (
        <span className={`text-xs tabular-nums ${change > 0 ? 'text-success' : change < 0 ? 'text-danger' : 'text-subtle'}`}>
          {change > 0 ? '+' : ''}
          {change.toFixed(2)}%
        </span>
      ) : null}
    </Anchor>
  );
}

// A company page's listed competitors. Nothing when none are known.
export function CompetitorTickers({ competitors, className }: { competitors: CompetitorTicker[]; className?: string }) {
  const t = useT();
  if (!competitors.length) return null;
  return (
    <div className={`flex flex-wrap items-center gap-1.5 ${className ?? ''}`}>
      <h2 className="me-1 text-[11px] font-semibold tracking-wider text-subtle uppercase">{t('stocks.competitors')}</h2>
      {competitors.map((c) => (
        <Pill key={c.symbol} competitor={c} />
      ))}
    </div>
  );
}
