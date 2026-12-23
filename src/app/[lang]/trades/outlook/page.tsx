import type { Metadata } from 'next';
import { connection } from 'next/server';
import { TitleWithBack } from '@/components/nav/BackToMenu';
import Link from '@/components/ui/Link';
import { dateFormat } from '@/lib/format';
import { getLocale, getT } from '@/lib/i18n/server';
import { term } from '@/lib/searchTerms';
import { pinPath } from '@/lib/seo';
import type { OutlookSide } from '@/lib/stockOutlook';
import { outlookTrackRecord, type ScoredPick } from '@/server/services/outlookRecord';

export async function generateMetadata(): Promise<Metadata> {
  return { title: (await getT())('notifications.outlookHistoryTitle') };
}

const SIDES = {
  bullish: { title: 'notifications.outlookBullish', tone: 'text-success-soft' },
  bearish: { title: 'notifications.outlookBearish', tone: 'text-danger-soft' },
} as const;

// How the Notable trades outlook's past weekly picks fared.
export default async function OutlookHistoryPage() {
  await connection();
  const [t, locale, record] = await Promise.all([getT(), getLocale(), outlookTrackRecord()]);
  const day = (iso: string) => dateFormat(locale, { month: 'short', day: 'numeric', year: 'numeric', timeZone: 'UTC' }).format(new Date(iso));
  const pickedDay = (iso: string) => dateFormat(locale, { month: 'short', day: 'numeric', timeZone: 'America/New_York' }).format(new Date(iso));
  const move = new Intl.NumberFormat(locale, { style: 'percent', maximumFractionDigits: 1, signDisplay: 'exceptZero' });
  const share = new Intl.NumberFormat(locale, { style: 'percent', maximumFractionDigits: 0 });

  const tile = (side: OutlookSide) => {
    const { hits, judged } = record.summary[side];
    return (
      <div key={side} className="surface rounded-2xl p-4 text-center">
        <dd className="font-display text-3xl font-semibold tabular-nums">{judged ? share.format(hits / judged) : '–'}</dd>
        <dt className="mt-1 text-xs text-muted">
          <span className={`font-semibold uppercase ${SIDES[side].tone}`}>{t(SIDES[side].title)}</span>
          <span className="block">{t('notifications.outlookHistoryScore', { hits: String(hits), total: String(judged) })}</span>
        </dt>
      </div>
    );
  };

  const row = (p: ScoredPick, open: boolean) => (
    <li key={`${p.side}-${p.symbol}`} className="px-4 py-3">
      <div className="flex flex-wrap items-baseline gap-x-2 gap-y-1">
        <span className={`text-[11px] font-semibold tracking-wide uppercase ${SIDES[p.side].tone}`}>{t(SIDES[p.side].title)}</span>
        <Link href={`/search?q=${encodeURIComponent(term('ticker', p.symbol))}`} className="text-base font-semibold text-ink hover:underline">{p.symbol}</Link>
        {p.name ? <span className="min-w-0 truncate text-xs text-subtle">{p.name}</span> : null}
        <span className="text-[11px] text-subtle">{t('notifications.outlookPredictedOn', { date: pickedDay(p.pickedAt) })}</span>
        <span className="ms-auto text-xs whitespace-nowrap tabular-nums">
          {p.forecast != null ? <span className="text-muted">{t('notifications.outlookHistoryForecast', { pct: move.format(p.forecast / 100) })} · </span> : null}
          <span className="text-muted">{t('notifications.outlookHistoryActual', { pct: p.move == null ? '—' : move.format(p.move) })}</span>
          {p.hit == null || open ? null : <span className={`ms-2 font-semibold ${p.hit ? 'text-success-soft' : 'text-danger-soft'}`}>{t(p.hit ? 'notifications.outlookHistoryHit' : 'notifications.outlookHistoryMiss')}</span>}
        </span>
      </div>
      <p className="mt-1 text-sm leading-relaxed text-muted">{p.rationale}</p>
      <p className="mt-1 text-xs text-subtle">
        {p.evidence.map((e, i) => (
          <span key={e.pinId}>
            {i ? ' · ' : ''}
            <Link href={pinPath({ id: e.pinId, title: e.title })} className="text-link hover:underline">{e.title || `#${e.pinId}`}</Link>
          </span>
        ))}
      </p>
    </li>
  );

  return (
    <div className="mx-auto max-w-3xl px-1.5 py-6 sm:px-4 sm:py-10">
      <TitleWithBack wideBack className="mb-2">{t('notifications.outlookHistoryTitle')}</TitleWithBack>
      <p className="mb-6 text-sm text-muted">{t('notifications.outlookHistoryIntro')}</p>
      {record.weeks.length ? (
        <>
          <dl className="mb-8 grid grid-cols-2 gap-4">{(['bullish', 'bearish'] as const).map(tile)}</dl>
          {record.weeks.map((week) => (
            <section key={week.weekOf} className="surface mb-6 overflow-hidden">
              <h2 className="border-b border-line px-4 py-2 text-sm font-semibold">
                {t('notifications.outlookHistoryWeek', { date: day(week.weekOf) })}
                {week.open ? <span className="ms-2 text-xs font-normal text-subtle">{t('notifications.outlookHistoryOpen')}</span> : null}
              </h2>
              <ul className="divide-y divide-line">{week.picks.map((p) => row(p, week.open))}</ul>
            </section>
          ))}
        </>
      ) : (
        <p className="text-sm text-subtle">{t('notifications.outlookHistoryEmpty')}</p>
      )}
    </div>
  );
}
