'use client';

import dynamic from 'next/dynamic';
import { useEffect, useRef, useState } from 'react';
import Link from '@/components/ui/Link';
import { Icon } from '@/components/ui/Icon';
import { useT } from '@/lib/client/i18n';
import type { Translator } from '@/lib/i18n/translate';
import { refreshLocalWeather, requestLocalWeather, useLocalWeather } from '@/lib/client/localWeather';
import { useUnreadCount } from '@/lib/client/notifications';
import { formatLocalWeather, usesImperial } from '@/lib/weather';

// Lightweight navbar/drawer trigger shells. The 82 KB NotificationBell module
// (notification list, trade feeds, horoscope, high-volume panels) is loaded on
// demand only when a viewer actually opens a popover or expands drawer trades.
const LazyWeatherPopover = dynamic(
  () => import('./NotificationBell').then((m) => m.WeatherPopover),
  { ssr: false },
);
const LazyNotificationPopover = dynamic(
  () => import('./NotificationBell').then((m) => m.NotificationPopover),
  { ssr: false },
);
const LazyDrawerTradesBody = dynamic(
  () => import('./NotificationBell').then((m) => m.DrawerTradesBody),
  { ssr: false },
);

function useFormattedLocalWeather() {
  const local = useLocalWeather();
  const t = useT();
  return { local, weather: local.status === 'ready' ? formatLocalWeather(local.weather, usesImperial(), t) : null };
}

function useDropdown() {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const close = (event: MouseEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener('mousedown', close);
    return () => document.removeEventListener('mousedown', close);
  }, []);
  return { open, setOpen, rootRef };
}

function WeatherPeek({ className = '' }: { className?: string }) {
  const { weather } = useFormattedLocalWeather();
  const t = useT();
  return (
    <span aria-hidden className={`flex shrink-0 flex-col items-start gap-0.5 leading-none ${className}`} title={weather?.summary ?? t('weather.local')}>
      <Icon name={weather?.icon ?? 'sun'} className={`size-3.5 ${weather ? 'text-warning' : 'text-muted'}`} />
      {weather?.now ? <span className="text-[10px] font-bold tabular-nums">{weather.now}</span> : null}
    </span>
  );
}

function UnreadBadge({ count, className }: { count: number; className: string }) {
  return count ? (
    <span className={`absolute min-w-4 rounded-full bg-red-500 px-1 text-center text-[10px] leading-4 font-bold text-white ring-2 ring-header ${className}`}>
      {count > 9 ? '9+' : count}
    </span>
  ) : null;
}

const unreadLabel = (t: Translator, count: number) =>
  count ? t('notifications.unreadLabel', { count }) : t('notifications.title');

function LocalWeatherRow({ className = '' }: { className?: string }) {
  const { local, weather } = useFormattedLocalWeather();
  const t = useT();
  if (local.status === 'ask') {
    return (
      <button type="button" onClick={requestLocalWeather} title={t('weather.showLocalHint')} className={`flex w-full items-center gap-3 px-4 py-2.5 text-start text-sm text-muted hover:bg-raised hover:text-ink ${className}`}>
        <span aria-hidden className="flex size-8 shrink-0 items-center justify-center rounded-full bg-warning/15 text-warning">
          <Icon name="sun" className="size-4" />
        </span>
        {t('weather.showLocal')}
      </button>
    );
  }
  if (local.status === 'loading') {
    return <div className={`px-4 py-2.5 text-sm text-subtle ${className}`}>{t('common.loading')}</div>;
  }
  if (local.status === 'off') {
    return (
      <div role="status" className={`px-4 py-2.5 text-sm text-subtle ${className}`}>
        {t('weather.local')}: {t('common.somethingWrong')}{' '}
        <button type="button" className="text-link" onClick={refreshLocalWeather}>{t('common.retry')}</button>
      </div>
    );
  }
  if (!weather) return null;
  return (
    <div className={`flex items-center gap-3 px-4 py-2.5 text-sm ${className}`} title={weather.summary}>
      <span aria-hidden className="flex size-8 shrink-0 items-center justify-center rounded-full bg-warning/15 text-warning">
        <Icon name={weather.icon} className="size-4" />
      </span>
      <div className="min-w-0 flex-1">
        <div className="flex items-baseline gap-2 text-ink">
          <span className="font-semibold">{weather.now}</span>
          <span className="truncate">{weather.label}</span>
          <span className="ms-auto shrink-0 text-xs text-muted" title={t('weather.highLow', { unit: weather.unit })}>
            {weather.high} <span className="text-subtle">{weather.low}</span>
          </span>
        </div>
        <div className="truncate text-xs text-subtle">{[weather.place, weather.precipitation].filter(Boolean).join(' · ')}</div>
      </div>
    </div>
  );
}

export function WeatherButton({ className = '' }: { className?: string }) {
  const { open, setOpen, rootRef } = useDropdown();
  const { weather } = useFormattedLocalWeather();
  const t = useT();

  function toggle() {
    setOpen(!open);
    if (!open) refreshLocalWeather();
  }

  return (
    <div ref={rootRef} className={className}>
      <button
        type="button"
        onClick={toggle}
        aria-expanded={open}
        aria-label={weather?.summary ?? t('weather.local')}
        title={weather?.summary ?? t('weather.local')}
        className="flex flex-col items-center gap-0.5 rounded-lg px-1.5 py-1 text-muted hover:bg-raised hover:text-ink"
      >
        <Icon name={weather?.icon ?? 'sun'} className={`size-5 ${weather ? 'text-warning' : 'text-muted'}`} />
        {weather?.now ? <span className="text-[10px] leading-none font-medium">{weather.now}</span> : null}
      </button>
      {open ? <LazyWeatherPopover onClose={() => setOpen(false)} /> : null}
    </div>
  );
}

export function NotificationBell({ className = '' }: { className?: string }) {
  const { open, setOpen, rootRef } = useDropdown();
  const count = useUnreadCount(true);
  const t = useT();
  const { weather } = useFormattedLocalWeather();

  function toggle() {
    setOpen(!open);
    if (!open) refreshLocalWeather();
  }

  return (
    <div ref={rootRef} className={className}>
      <button
        type="button"
        onClick={toggle}
        aria-expanded={open}
        aria-label={unreadLabel(t, count)}
        title={weather ? `${t('notifications.title')} · ${weather.summary}` : t('notifications.title')}
        className="group/nav flex h-9 items-center gap-0.5 rounded-lg px-2 text-muted hover:bg-raised hover:text-ink"
      >
        <WeatherPeek />
        <span className="relative flex">
          <Icon name="bell" className="size-5 origin-top group-hover/nav:animate-ring motion-reduce:animate-none" />
          <UnreadBadge count={count} className="-top-1 -end-1.5" />
        </span>
      </button>
      {open ? <LazyNotificationPopover onClose={() => setOpen(false)} /> : null}
    </div>
  );
}

export function DrawerNotifications({ className, current, onClick }: { className: string; current: boolean; onClick?: () => void }) {
  const count = useUnreadCount(true);
  const t = useT();
  return (
    <Link href="/notifications" aria-current={current ? 'page' : undefined} aria-label={unreadLabel(t, count)} onClick={onClick} className={className}>
      <span className="relative flex">
        <Icon name="bell" className="size-6" />
        <UnreadBadge count={count} className="-top-1.5 -end-2" />
      </span>
      {t('notifications.title')}
      <WeatherPeek className="ms-auto text-muted" />
    </Link>
  );
}

export function DrawerWeather({ onNavigate }: { onNavigate?: () => void }) {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    refreshLocalWeather();
  }, []);
  return (
    <>
      <div
        role="button"
        tabIndex={0}
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
        onKeyDown={(e) => {
          if (e.target === e.currentTarget && (e.key === 'Enter' || e.key === ' ')) {
            e.preventDefault();
            setOpen((o) => !o);
          }
        }}
        className={`sticky top-[52px] z-10 flex cursor-pointer items-center border-t border-line bg-header px-2 pt-2.5 pb-1 hover:bg-raised ${open ? 'border-b' : ''}`}
      >
        <LocalWeatherRow className="min-w-0 flex-1" />
        <Icon name="chevron" className={`me-4 size-4 shrink-0 text-subtle transition-transform ${open ? 'rotate-180' : ''}`} />
      </div>
      {open ? <LazyDrawerTradesBody onNavigate={onNavigate} /> : null}
    </>
  );
}
