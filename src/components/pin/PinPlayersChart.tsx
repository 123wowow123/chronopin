'use client';

import Anchor from '@/components/ui/Anchor';
import { useEffect, useState } from 'react';
import { useLocale, useT } from '@/lib/client/i18n';
import { INTL_LOCALES } from '@/lib/i18n/config';
import type { PinPlayersJson, SteamPlayerDayJson } from '@/lib/players';
import { loadPinPlayers } from '@/lib/players';

// A game pin's Steam players: the count now, and a column for each sampled
// day's peak. One figure per app (full game, demo), each a single series, so no
// legend - the heading names it - and the columns wear the accent token. The
// average and the number of readings are in the hover line and the table.

const VIEW = { w: 640, h: 180 };
const PAD = { top: 12, right: 8, bottom: 22, left: 48 };
const PLOT = { w: VIEW.w - PAD.left - PAD.right, h: VIEW.h - PAD.top - PAD.bottom };
// The axis spans at least two weeks, so the first days are not slabs.
const FEWEST_DAYS = 14;
const WIDEST_BAR = 24;
const DAY_MS = 86_400_000;

const time = (day: string) => Date.parse(`${day}T00:00:00Z`);

// The next 1, 2 or 5 times a power of ten: a top gridline that reads cleanly.
function ceiling(value: number): number {
  const power = 10 ** Math.floor(Math.log10(Math.max(1, value)));
  return [1, 2, 5, 10].map((n) => n * power).find((n) => n >= value)!;
}

// A column with a rounded data end, square on the baseline.
function column(x: number, y: number, width: number, base: number): string {
  const r = Math.min(4, width / 2, base - y);
  return `M${x} ${base}V${y + r}Q${x} ${y} ${x + r} ${y}H${x + width - r}Q${x + width} ${y} ${x + width} ${y + r}V${base}Z`;
}

export function PinPlayersChart({ pinId, has }: { pinId: number; has: boolean }) {
  const [apps, setApps] = useState<PinPlayersJson[] | null>(null);

  useEffect(() => {
    if (!has) return;
    let cancelled = false;
    loadPinPlayers(pinId).then((data) => {
      if (!cancelled && data?.length) setApps(data);
    });
    return () => {
      cancelled = true;
    };
  }, [pinId, has]);

  if (!apps) return null;
  return (
    <div className="my-4 flex flex-col gap-4">
      {apps.map((app) => (
        <OneApp key={app.appId} app={app} />
      ))}
    </div>
  );
}

function OneApp({ app }: { app: PinPlayersJson }) {
  const t = useT();
  const locale = useLocale();
  const [hover, setHover] = useState<SteamPlayerDayJson | null>(null);
  const intl = INTL_LOCALES[locale as keyof typeof INTL_LOCALES] ?? 'en-US';
  const num = new Intl.NumberFormat(intl);
  const date = new Intl.DateTimeFormat(intl, { year: 'numeric', month: 'short', day: 'numeric', timeZone: 'UTC' });
  const when = (day: string) => date.format(new Date(time(day)));

  const heading = t(app.kind === 'demo' ? 'players.headingDemo' : 'players.heading');
  const { days } = app;
  const latest = days.at(-1);

  const first = latest ? time(days[0].day) : 0;
  const slots = latest ? Math.max(FEWEST_DAYS, Math.round((time(latest.day) - first) / DAY_MS) + 1) : FEWEST_DAYS;
  const slot = PLOT.w / slots;
  // A 2px gap between columns, giving it up only when a year of them is tight.
  const width = Math.max(1, Math.min(WIDEST_BAR, slot > 4 ? slot - 2 : slot * 0.8));
  const x = (day: string) => PAD.left + ((time(day) - first) / DAY_MS) * slot + (slot - width) / 2;
  const top = ceiling(Math.max(1, ...days.map((d) => d.peak)));
  const base = PAD.top + PLOT.h;
  const y = (value: number) => base - (value / top) * PLOT.h;
  const reading = (d: SteamPlayerDayJson) =>
    t('players.day', { date: when(d.day), peak: num.format(d.peak), average: num.format(d.average), samples: num.format(d.samples) });

  return (
    <figure className="rounded-lg border border-line bg-panel px-3 py-3">
      <figcaption className="mb-2 flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
        <span className="text-xs font-bold tracking-wider text-subtle uppercase">{heading}</span>
        {app.current !== null ? <span className="text-sm text-ink tabular-nums">{t('players.now', { count: num.format(app.current) })}</span> : null}
      </figcaption>

      {latest ? (
        <>
          <svg
            viewBox={`0 0 ${VIEW.w} ${VIEW.h}`}
            className="h-auto w-full touch-none"
            role="img"
            aria-label={t('players.alt', { label: heading, from: when(days[0].day), to: when(latest.day), high: num.format(Math.max(...days.map((d) => d.peak))) })}
            onPointerLeave={() => setHover(null)}
          >
            {[0.5, 1].map((share) => (
              <g key={share}>
                <line x1={PAD.left} x2={PAD.left + PLOT.w} y1={y(top * share)} y2={y(top * share)} className="stroke-line" strokeWidth="1" />
                {Number.isInteger(top * share) ? (
                  <text x={PAD.left - 8} y={y(top * share) + 4} textAnchor="end" className="fill-current text-[11px] text-faint tabular-nums">
                    {num.format(top * share)}
                  </text>
                ) : null}
              </g>
            ))}
            <line x1={PAD.left} x2={PAD.left + PLOT.w} y1={base} y2={base} className="stroke-subtle" strokeWidth="1" />
            {days.map((d) => (
              <g key={d.day} onPointerEnter={() => setHover(d)} onPointerDown={() => setHover(d)}>
                {d.peak > 0 ? (
                  <path d={column(x(d.day), y(d.peak), width, base)} className={hover && hover.day !== d.day ? 'fill-accent/50' : 'fill-accent'} />
                ) : null}
                {/* The whole day's strip is the hit target, not just the column. */}
                <rect x={x(d.day) - (slot - width) / 2} y={PAD.top} width={slot} height={PLOT.h} fill="transparent" />
              </g>
            ))}
            <text x={PAD.left} y={VIEW.h - 6} className="fill-current text-[11px] text-faint">
              {when(days[0].day)}
            </text>
            {days.length > 1 ? (
              <text x={PAD.left + PLOT.w} y={VIEW.h - 6} textAnchor="end" className="fill-current text-[11px] text-faint">
                {when(new Date(first + (slots - 1) * DAY_MS).toISOString().slice(0, 10))}
              </text>
            ) : null}
          </svg>

          <p className="mt-1 min-h-5 text-xs text-muted tabular-nums">{reading(hover ?? latest)}</p>

          <details className="mt-2 text-xs">
            <summary className="cursor-pointer text-subtle hover:text-ink">{t('players.table')}</summary>
            <div className="mt-2 max-h-56 overflow-auto">
              <table className="w-full text-start tabular-nums">
                <thead className="text-subtle">
                  <tr>
                    <th className="py-1 text-start font-medium">{t('players.date')}</th>
                    <th className="py-1 text-end font-medium">{t('players.peak')}</th>
                    <th className="py-1 text-end font-medium">{t('players.average')}</th>
                    <th className="py-1 text-end font-medium">{t('players.samples')}</th>
                  </tr>
                </thead>
                <tbody className="text-muted">
                  {[...days].reverse().map((d) => (
                    <tr key={d.day} className="border-t border-line">
                      <td className="py-1">{when(d.day)}</td>
                      <td className="py-1 text-end text-ink">{num.format(d.peak)}</td>
                      <td className="py-1 text-end">{num.format(d.average)}</td>
                      <td className="py-1 text-end">{num.format(d.samples)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </details>
        </>
      ) : null}

      <p className="mt-2 text-xs text-subtle">
        <Anchor href={app.sourceUrl} target="_blank" rel="noopener noreferrer" className="text-link hover:underline">
          {t('players.source', { id: String(app.appId) })}
        </Anchor>
        <span className="ms-2">{t('players.note')}</span>
      </p>
    </figure>
  );
}
