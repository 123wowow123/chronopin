'use client';

import { useEffect, useState } from 'react';
import Link from '@/components/ui/Link';
import { api } from '@/lib/client/api';
import { useIntlLocale, useT } from '@/lib/client/i18n';
import { pinPath } from '@/lib/seo';
import { term } from '@/lib/searchTerms';
import type { OutlookPick } from '@/lib/stockOutlook';
import { weekForecastTooltip } from '@/lib/stockWeekForecast';
import { Sparkline, useSearchInterest } from './SearchInterest';
import { TICKER_BASE, TICKER_LIT, tickerHoverProps, useHoveredTicker } from '@/lib/client/tickerHover';

type WeekPick = OutlookPick & {
  week?: {
    predicted: number | null;
    latestPredicted?: number | null;
    actual: number | null;
    reason: string | null;
    predictedAt?: string | null;
    updatedAt?: string | null;
  };
};

const SIDES = {
  bullish: { title: 'notifications.outlookBullish', tone: 'text-success-soft' },
  bearish: { title: 'notifications.outlookBearish', tone: 'text-danger-soft' },
} as const;

// The week's top bullish and bearish stock, projected by the news job (06:00
// and 18:00) from the pins and updates it scraped, with its reasoning and the
// pins the reasoning rests on. Nothing shows until the job has saved a pick.
export function StockOutlookPanel({ className = '' }: { className?: string }) {
  const t = useT();
  const locale = useIntlLocale();
  const hovered = useHoveredTicker();
  const [picks, setPicks] = useState<WeekPick[] | null>(null);
  const interest = useSearchInterest((picks ?? []).map((p) => p.symbol));
  useEffect(() => {
    let stale = false;
    let loading = false;
    const refresh = async () => {
      if (loading || document.hidden) return;
      loading = true;
      try {
        const result = await api.get<{ picks: WeekPick[] }>('/api/trades/outlook');
        if (!stale) setPicks(result.picks);
      } catch {
        if (!stale) setPicks((previous) => previous ?? []);
      } finally {
        loading = false;
      }
    };
    void refresh();
    const timer = window.setInterval(refresh, 300_000);
    document.addEventListener('visibilitychange', refresh);
    return () => {
      stale = true;
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', refresh);
    };
  }, []);
  // Same layout as the loaded card, grey bars for the text, so nothing shifts on arrival.
  if (picks === null) {
    // Line boxes sized like the loaded text (text-base 24px, text-sm leading-relaxed ~23px, text-xs 16px).
    const bar = (w: string, cls = '') => <div className={`h-3 rounded bg-raised ${cls}`} style={{ width: w }} />;
    const line = (h: string, w: string) => <div className={`flex items-center ${h}`}>{bar(w)}</div>;
    return (
      <section role="status" className={`surface min-w-0 animate-pulse overflow-hidden ${className}`}>
        <span className="sr-only">{t('common.loading')}</span>
        <div className="grid grid-cols-1 md:grid-cols-2">
          <div className="flex items-baseline justify-between gap-2 px-4 pt-3 pb-1">
            <h2 className="text-xs font-semibold tracking-wide text-ink uppercase">{t('notifications.outlookTitle')}</h2>
            {bar('4.5rem', 'h-2.5')}
          </div>
          <div aria-hidden className="hidden items-baseline justify-end px-4 pt-3 pb-1 md:flex">
            {bar('4.5rem', 'h-2.5')}
          </div>
        </div>
        <div aria-hidden className="grid grid-cols-1 divide-y divide-line md:grid-cols-2 md:divide-x md:divide-y-0 rtl:md:divide-x-reverse">
          {(['bullish', 'bearish'] as const).map((side) => (
            <div key={side} className="min-w-0 px-4 py-2.5">
              <div className="flex h-6 items-center gap-2">
                <span className={`text-[11px] font-semibold tracking-wide uppercase ${SIDES[side].tone}`}>{t(SIDES[side].title)}</span>
                {bar('3rem', 'h-4')}
                {bar('6rem')}
                {bar('5rem', 'ms-auto')}
              </div>
              {/* The rationale usually runs three lines at this width. */}
              <div className="mt-1">
                {line('h-[1.42rem]', '100%')}
                {line('h-[1.42rem]', '94%')}
                {line('h-[1.42rem]', '62%')}
              </div>
              <div className="mt-1">{line('h-4', '70%')}</div>
            </div>
          ))}
        </div>
        <div className="border-t border-line px-4 py-2">{line('h-4', '55%')}</div>
      </section>
    );
  }
  if (!picks.length) return null;
  const dateTimeFmt = new Intl.DateTimeFormat(locale, { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' });
  const dateFmt = new Intl.DateTimeFormat(locale, { month: 'short', day: 'numeric' });
  const updated = dateTimeFmt.format(new Date(Math.max(...picks.map((p) => Date.parse(p.generatedAt)))));
  // Keep fractional changes visible, including revisions smaller than one point.
  const pct = new Intl.NumberFormat(locale, { style: 'percent', maximumFractionDigits: 2, signDisplay: 'exceptZero' });
  const ordered = (['bullish', 'bearish'] as const).map((side) => picks.find((p) => p.side === side)).filter((p): p is WeekPick => Boolean(p));
  const predictedBadge = (pick?: WeekPick) => {
    const predictedAt = pick?.week?.predicted != null && pick.week.predictedAt ? pick.week.predictedAt : null;
    if (!predictedAt) return null;
    return (
      <time dateTime={predictedAt} title={dateTimeFmt.format(new Date(predictedAt))} className="shrink-0 text-[11px] leading-tight text-subtle whitespace-nowrap">
        {t('notifications.outlookPredictedOn', { date: dateFmt.format(new Date(predictedAt)) })}
      </time>
    );
  };
  const updatedPrediction = (week?: WeekPick['week']) =>
    week?.latestPredicted != null && week.updatedAt
      ? t('notifications.outlookUpdatedPrediction', { date: dateTimeFmt.format(new Date(week.updatedAt)), pct: pct.format(week.latestPredicted / 100) })
      : null;

  return (
    <section className={`surface min-w-0 overflow-hidden ${className}`}>
      <div className="grid grid-cols-1 md:grid-cols-2">
        <div className="flex items-baseline justify-between gap-2 px-4 pt-3 pb-1">
          <h2 className="text-xs font-semibold tracking-wide text-ink uppercase">{t('notifications.outlookTitle')}</h2>
          {predictedBadge(ordered[0])}
        </div>
        {ordered[1] ? <div className="hidden items-baseline justify-end px-4 pt-3 pb-1 md:flex">{predictedBadge(ordered[1])}</div> : null}
      </div>
      <div className="grid grid-cols-1 divide-y divide-line md:grid-cols-2 md:divide-x md:divide-y-0 rtl:md:divide-x-reverse">
        {ordered.map((pick, idx) => (
          <div key={pick.side} className="min-w-0 px-4 py-2.5">
            {idx > 0 && pick.week?.predicted != null && pick.week.predictedAt ? <div className="mb-0.5 flex justify-end md:hidden">{predictedBadge(pick)}</div> : null}
            <div className="flex items-baseline gap-2">
              <span className={`text-[11px] font-semibold tracking-wide uppercase ${SIDES[pick.side].tone}`}>{t(SIDES[pick.side].title)}</span>
              <Link
                href={`/search?q=${encodeURIComponent(term('ticker', pick.symbol))}`}
                {...tickerHoverProps(pick.symbol)}
                className={`rounded-sm text-base font-semibold text-ink ${TICKER_BASE} hover:underline ${hovered === pick.symbol ? TICKER_LIT : ''}`}
              >
                {pick.symbol}
              </Link>
              {pick.name ? <span className="min-w-0 truncate text-xs text-subtle">{pick.name}</span> : null}
              {/* Google search interest in the ticker over the last 3 days. */}
              {interest[pick.symbol] ? (
                <span className="ms-auto shrink-0">
                  <Sparkline symbol={pick.symbol} values={interest[pick.symbol]!} label={t('notifications.highVolumeSearchValue', { symbol: pick.symbol, value: interest[pick.symbol]![interest[pick.symbol]!.length - 1] })} />
                </span>
              ) : null}
              {/* The week's locked forecast move over the move so far; show the revision separately below. */}
              <span className={`${interest[pick.symbol] ? '' : 'ms-auto '}shrink-0 text-xs tabular-nums whitespace-nowrap`}>
                <span className="text-subtle">{t('notifications.highVolumeWeek')} </span>
                <span className={pick.week?.predicted == null ? 'text-subtle' : 'text-muted'} title={weekForecastTooltip(updatedPrediction(pick.week), pick.week?.reason)}>{pick.week?.predicted == null ? '—' : pct.format(pick.week.predicted / 100)}</span>
                <span className="text-subtle"> / </span>
                <span className={pick.week?.actual == null ? 'text-subtle' : pick.week.actual > 0 ? 'text-success-soft' : pick.week.actual < 0 ? 'text-danger-soft' : 'text-subtle'}>{pick.week?.actual == null ? '—' : pct.format(pick.week.actual)}</span>
              </span>
            </div>
            {pick.week?.latestPredicted != null && pick.week.updatedAt ? (
              <p className="mt-1 text-xs font-medium text-ink tabular-nums">
                <time dateTime={pick.week.updatedAt}>{updatedPrediction(pick.week)}</time>
              </p>
            ) : null}
            <p className="mt-1 text-sm leading-relaxed text-muted">{pick.rationale}</p>
            <p className="mt-1 text-xs text-subtle">
              {pick.evidence.map((e, i) => (
                <span key={e.pinId}>
                  {i ? ' · ' : ''}
                  <Link href={pinPath({ id: e.pinId, title: e.title })} className="text-link hover:underline">{e.title || `#${e.pinId}`}</Link>
                </span>
              ))}
            </p>
          </div>
        ))}
      </div>
      <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 border-t border-line px-4 py-2 text-[11px] text-subtle">
        <p>{t('notifications.outlookNote', { time: updated })}</p>
        <Link href="/trades/outlook" className="ms-auto text-xs text-link hover:underline">{t('notifications.outlookHistoryLink')}</Link>
      </div>
    </section>
  );
}
