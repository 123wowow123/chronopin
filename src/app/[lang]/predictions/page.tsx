import type { Metadata } from 'next';
import { connection } from 'next/server';
import { PinThumb } from '@/components/pin/PinThumb';
import Link from '@/components/ui/Link';
import { siteName } from '@/lib/appConfig';
import { compactUsd, dateFormat } from '@/lib/format';
import { alternates, getLocale, getT } from '@/lib/i18n/server';
import { term } from '@/lib/searchTerms';
import { pinPath } from '@/lib/seo';
import { MARKET_TAGS, PREDICTION_MARKET_TAG } from '@/lib/tags';
import type { AccuracySummary } from '@/lib/predictionAccuracy';
import { HISTORICAL_DAYS, predictionReport, type PredictionEntry } from '@/server/services/predictionRecords';

export async function generateMetadata(): Promise<Metadata> {
  const t = await getT();
  const links = await alternates('/predictions');
  const title = t('predictions.title');
  const description = t('predictions.description', { site: siteName });
  return { title, description, alternates: links, openGraph: { type: 'website', siteName, url: links.canonical, title: `${title} · ${siteName}`, description } };
}

const OPEN_SHOWN = 60;
const SETTLED_SHOWN = 60;

const tagSearch = (name: string) => `/search?q=${encodeURIComponent(term('tag', name))}`;
const chip = 'rounded-full border px-3 py-1 transition-colors';
const idle = 'border-line text-muted hover:border-tint/40 hover:text-ink';

export default async function PredictionsPage({ searchParams }: { searchParams: Promise<{ exchange?: string | string[] }> }) {
  await connection();
  // "Prediction Market" is all of them: the page unfiltered.
  const { exchange: asked } = await searchParams;
  const exchange = MARKET_TAGS.find((name) => name !== PREDICTION_MARKET_TAG && name === asked) ?? null;
  const [t, locale, report] = await Promise.all([getT(), getLocale(), predictionReport(exchange)]);
  const percent = new Intl.NumberFormat(locale, { style: 'percent', maximumFractionDigits: 0 });
  const decimal = new Intl.NumberFormat(locale, { minimumFractionDigits: 3, maximumFractionDigits: 3 });
  const usd = compactUsd(locale);
  const day = (iso: string) => dateFormat(locale, { dateStyle: 'medium', timeZone: 'UTC' }).format(new Date(iso));
  const settled = (basis: 'live' | 'historical') => report.entries.filter((e) => e.basis === basis && e.status !== 'open');
  const open = report.entries.filter((e) => e.status === 'open').sort((a, b) => (b.volume ?? 0) - (a.volume ?? 0));

  const tiles = (summary: AccuracySummary, openCount?: number): [string, string][] => [
    [String(summary.markets), t('predictions.statSettled')],
    [summary.favoriteHitRate == null ? '–' : percent.format(summary.favoriteHitRate), t('predictions.statFavorite')],
    [summary.brier == null ? '–' : decimal.format(summary.brier), t('predictions.statBrier')],
    ...(openCount == null ? [] : [[String(openCount), t('predictions.statOpen')] as [string, string]]),
  ];

  function scoreboard(title: string, stats: [string, string][], lead?: string) {
    return (
      <section className="mb-10">
        <h2 className="mb-1 text-xl font-semibold">{title}</h2>
        {lead ? <p className="mb-4 text-sm text-muted">{lead}</p> : <div className="mb-4" />}
        <dl className={`grid grid-cols-2 gap-4 ${stats.length > 3 ? 'sm:grid-cols-4' : 'sm:grid-cols-3'}`}>
          {stats.map(([value, label]) => (
            <div key={label} className="surface rounded-2xl p-5 text-center">
              <dd className="font-display text-4xl font-semibold tabular-nums">{value}</dd>
              <dt className="mt-1 text-xs text-muted">{label}</dt>
            </div>
          ))}
        </dl>
      </section>
    );
  }

  function calibration(summary: AccuracySummary) {
    if (!summary.buckets.length) return null;
    return (
      <section className="mb-12">
        <h3 className="mb-1 text-lg font-semibold">{t('predictions.calibrationTitle')}</h3>
        <p className="mb-4 text-sm text-muted">{t('predictions.calibrationLead')}</p>
        <table className="w-full text-sm">
          <thead>
            <tr className="text-left text-xs text-subtle">
              <th className="py-1 font-medium">{t('predictions.colSaid')}</th>
              <th className="py-1 font-medium">{t('predictions.colHappened')}</th>
              <th className="py-1 text-right font-medium">{t('predictions.colCount')}</th>
            </tr>
          </thead>
          <tbody>
            {summary.buckets.map((b) => (
              <tr key={b.from} className="border-t border-line">
                <td className="py-2 tabular-nums">{percent.format(b.from)}–{percent.format(b.to)}</td>
                <td className="py-2">
                  <div className="flex items-center gap-3">
                    <div className="relative h-2 w-40 rounded-full bg-raised ring-1 ring-inset ring-line" role="img" aria-label={percent.format(b.hitRate)}>
                      <div className="h-full rounded-full bg-accent" style={{ width: `${Math.round(b.hitRate * 100)}%` }} />
                      <div className="absolute top-[-3px] h-[14px] w-0.5 bg-ink" style={{ left: `${Math.round(b.meanProbability * 100)}%` }} />
                    </div>
                    <span className="tabular-nums">{percent.format(b.hitRate)}</span>
                  </div>
                </td>
                <td className="py-2 text-right tabular-nums">{b.count}</td>
              </tr>
            ))}
          </tbody>
        </table>
        <p className="mt-2 text-xs text-subtle">{t('predictions.calibrationKey')}</p>
      </section>
    );
  }

  function pinDate(e: PredictionEntry) {
    if (e.pinDateConfidence === 'cancelled') return t('predictions.pinCancelled');
    if (e.pinOriginalStart && e.pinOriginalStart !== e.pinStart.slice(0, 10)) return t('predictions.pinMoved', { date: day(`${e.pinOriginalStart}T00:00:00Z`) });
    return e.pinDateConfidence === 'confirmed' ? t('predictions.pinConfirmed') : t('predictions.pinPredicted');
  }

  // One of a card's markets: what it asked, the favorite's chance and how it settled.
  function market(e: PredictionEntry) {
    const resolved = e.status === 'resolved';
    const result = e.status === 'void' ? t('predictions.void') : resolved ? t(e.favoriteWon ? 'predictions.hit' : 'predictions.miss') : null;
    const badge = !resolved ? 'bg-raised-2 text-muted' : e.favoriteWon ? 'bg-success/12 text-success' : 'bg-danger/12 text-danger';
    const fill = !resolved ? 'bg-accent' : e.favoriteWon ? 'bg-success' : 'bg-danger';
    return (
      <li key={e.id} className="py-3 first:pt-0 last:pb-0">
        <div className="flex items-start justify-between gap-3">
          <a href={e.marketUrl} target="_blank" rel="noopener noreferrer" className="min-w-0 text-sm font-medium hover:underline">{e.question}</a>
          {result ? <span className={`shrink-0 rounded-full px-2.5 py-0.5 text-xs font-semibold ${badge}`}>{result}</span> : null}
        </div>
        {e.favorite ? (
          <div className="mt-2 h-1.5 overflow-hidden rounded-full bg-raised-2" aria-hidden>
            <div className={`h-full rounded-full ${fill}`} style={{ width: `${Math.round(e.favorite.probability * 100)}%` }} />
          </div>
        ) : null}
        <p className="mt-1.5 text-sm">
          {e.favorite ? t('predictions.favorite', { label: e.favorite.label, chance: percent.format(e.favorite.probability) }) : null}
          {e.winner ? <> · <span className="font-semibold">{t('predictions.winner', { winner: e.winner })}</span></> : null}
        </p>
        <p className="mt-1.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-subtle">
          <Link href={tagSearch(e.source)} prefetch={false} className={`${chip} ${idle} !px-2 !py-0.5`}>{e.source}</Link>
          <span>
            {e.basis === 'historical' ? t('predictions.historicalOdds', { days: HISTORICAL_DAYS, date: day(e.snapshotAt) }) : t('predictions.recordedOn', { date: day(e.snapshotAt) })}
            {e.resolvedAt ? ` · ${t('predictions.settledOn', { date: day(e.resolvedAt) })}` : ''}
            {e.volume ? ` · ${t('predictions.volume', { amount: usd.format(e.volume) })}` : ''}
          </span>
        </p>
      </li>
    );
  }

  // A pin cites several markets, so each pin gets one card listing them all.
  function cards(entries: PredictionEntry[], limit = Infinity) {
    const pins = [...Map.groupBy(entries, (e) => e.pinId).values()].slice(0, limit);
    return (
      <ul className="grid gap-4">
        {pins.map((markets) => {
          const [pin] = markets;
          const href = pinPath({ id: pin.pinId, title: pin.pinTitle });
          return (
            <li key={pin.pinId} className="surface rounded-2xl p-4 sm:p-5">
              <div className="mb-3 flex items-start gap-3 border-b border-line pb-3 sm:gap-4">
                <Link href={href} prefetch={false} tabIndex={-1} aria-hidden className="shrink-0">
                  <PinThumb {...pin.picture} title={pin.pinTitle} className="h-14 w-20 !rounded-lg sm:h-[81px] sm:w-[120px]" />
                </Link>
                <div className="min-w-0">
                  <h3 className="leading-snug font-semibold sm:text-lg">
                    <Link href={href} className="hover:underline">{pin.pinTitle}</Link>
                  </h3>
                  <p className="mt-1 text-xs text-subtle first-letter:uppercase">{pinDate(pin)}</p>
                </div>
              </div>
              <ul className="divide-y divide-line">{markets.map(market)}</ul>
            </li>
          );
        })}
      </ul>
    );
  }

  return (
    <main className="mx-auto max-w-4xl px-1.5 pt-6 pb-20 sm:px-6">
      <section className="mb-10 pt-6 text-center">
        <p className="mb-3 text-xs font-semibold tracking-wider text-accent uppercase">{t('predictions.eyebrow')}</p>
        <h1 className="font-display text-4xl font-semibold tracking-tight sm:text-5xl">{t('predictions.heading')}</h1>
        <p className="mx-auto mt-4 max-w-2xl text-lg text-muted">{t('predictions.lead')}</p>
      </section>

      <nav aria-label={t('tagCloud.title')} className="mb-10 flex flex-wrap justify-center gap-2 text-sm">
        {MARKET_TAGS.map((name) => {
          const value = name === PREDICTION_MARKET_TAG ? null : name;
          return (
            <Link
              key={name}
              href={value ? `/predictions?exchange=${encodeURIComponent(value)}` : '/predictions'}
              prefetch={false}
              aria-current={value === exchange ? 'page' : undefined}
              className={`${chip} ${value === exchange ? 'border-accent/60 bg-accent/15 text-link' : idle}`}
            >
              {name}
            </Link>
          );
        })}
      </nav>

      {scoreboard(t('predictions.liveTitle'), tiles(report.live, report.open))}
      <p className="-mt-6 mb-10 text-center text-xs text-subtle">{t('predictions.brierNote')}</p>
      {calibration(report.live)}
      <section className="mb-12">
        {settled('live').length ? (
          <>
            <h2 className="mb-4 text-xl font-semibold">{t('predictions.settledTitle')} · {settled('live').length}</h2>
            {cards(settled('live'))}
          </>
        ) : (
          <p className="surface rounded-2xl p-5 text-muted">{t('predictions.noneSettled')}</p>
        )}
      </section>

      {open.length ? (
        <section className="mb-12">
          <h2 className="mb-4 text-xl font-semibold">{t('predictions.openTitle')} · {open.length}</h2>
          {cards(open, OPEN_SHOWN)}
        </section>
      ) : null}

      {report.historical.markets ? (
        <>
          {scoreboard(t('predictions.historicalTitle'), tiles(report.historical), t('predictions.historicalLead', { days: HISTORICAL_DAYS }))}
          {calibration(report.historical)}
          <section className="mb-12">
            {cards(settled('historical'), SETTLED_SHOWN)}
          </section>
        </>
      ) : null}

      <section className="mb-12">
        <h2 className="mb-2 text-xl font-semibold">{t('predictions.methodTitle')}</h2>
        <p className="text-sm text-muted">{t('predictions.methodText')}</p>
      </section>

      <section className="surface rounded-2xl p-6 text-center">
        <h2 className="mb-1 text-lg font-semibold">{t('predictions.premiumTitle')}</h2>
        <p className="mx-auto mb-4 max-w-xl text-sm text-muted">{t('predictions.premiumText')}</p>
        <Link href="/premium" className="inline-block rounded-full bg-accent px-5 py-2 text-sm font-semibold text-white">{t('predictions.premiumCta')}</Link>
      </section>
    </main>
  );
}
