'use client';

import { useEffect, useState, useSyncExternalStore } from 'react';
import { Icon } from '@/components/ui/Icon';
import { api } from '@/lib/client/api';
import { useT } from '@/lib/client/i18n';
import { useRouter } from '@/lib/client/navigation';
import { revealPin } from '@/lib/client/revealPin';
import { useSession } from '@/lib/client/session';
import { requestTimelineFocus } from '@/lib/client/timelineFocus';
import { browserTimeZone } from '@/lib/client/timeZone';
import { onWatchedChange } from '@/lib/client/watched';
import { compareDayKeys } from '@/lib/format';
import { pinDayKey } from '@/lib/timeline';

type WeekPin = { id: number; utcStartDateTime: string; allDay: boolean };
type WeekCounts = { watched: number; pins: WeekPin[] };

// The pins the clicks have gone to. A store, so the pills of pages kept hidden
// agree, and a click carries on from it after one has opened another page.
let seen: readonly number[] = [];
const listeners = new Set<() => void>();
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
};
const remember = (next: readonly number[]) => {
  seen = next;
  listeners.forEach((listener) => listener());
};

// Under the navbar: a card whose bottom is above this has been scrolled past.
const TOP = 56;

// The week's watched pins still ahead of the reader: not gone to by a click,
// and not scrolled past. A pin with no card drawn is ahead unless its day is
// before the day at the top of the window. Off the timeline (the map, a
// search) there are no days, and every pin not gone to is ahead.
function pinsAhead(pins: WeekPin[], zone: string): WeekPin[] {
  const days = [...document.querySelectorAll<HTMLElement>('section[data-day]')].filter((el) => el.getClientRects().length);
  const topDay = days.filter((el) => el.getBoundingClientRect().top <= TOP).at(-1)?.dataset.day ?? null;
  return pins.filter((pin) => {
    if (seen.includes(pin.id)) return false;
    const card = [...document.querySelectorAll<HTMLElement>(`[id="pin-${pin.id}"]`)].find((el) => el.getClientRects().length);
    if (card) return card.getBoundingClientRect().bottom > TOP;
    return !topDay || compareDayKeys(pinDayKey(pin, zone), topDay) >= 0;
  });
}

// The small pill beside "Today": the watched pins starting from today through
// the next 7 days. Each click scrolls down to the next of them below the
// reader ("2/3"); after the last it starts over at the first from today.
export function WeekAhead() {
  const t = useT();
  const router = useRouter();
  const { isLoggedIn } = useSession();
  const [counts, setCounts] = useState<WeekCounts | null>(null);
  const shown = useSyncExternalStore(subscribe, () => seen, () => seen);
  const [ahead, setAhead] = useState<WeekPin[]>([]);

  useEffect(() => {
    if (!isLoggedIn) return;
    let live = true;
    const load = () =>
      api
        .get<WeekCounts>(`/api/pins/week-ahead?tz=${encodeURIComponent(browserTimeZone())}`)
        .then((found) => live && setCounts(found))
        .catch(() => undefined);
    void load();
    const stopWatched = onWatchedChange(() => void load());
    return () => {
      live = false;
      stopWatched();
    };
  }, [isLoggedIn]);

  // Counted again as the reader scrolls. Scrolling back up above a pin a
  // click went to puts it back ahead; a click's own scroll only runs down.
  useEffect(() => {
    if (!counts?.pins.length) return;
    let frame = 0;
    let lastY = window.scrollY;
    const count = () => {
      frame = 0;
      if (window.scrollY < lastY) {
        const back = seen.filter((id) => {
          const card = document.getElementById(`pin-${id}`);
          return !card || card.getBoundingClientRect().top < window.innerHeight;
        });
        if (back.length !== seen.length) remember(back);
      }
      lastY = window.scrollY;
      setAhead(pinsAhead(counts.pins, browserTimeZone()));
    };
    const later = () => {
      frame ||= requestAnimationFrame(count);
    };
    count();
    // Days load in after the first count, and a click may add a card.
    const timer = setInterval(later, 1500);
    window.addEventListener('scroll', later, { passive: true });
    window.addEventListener('resize', later);
    return () => {
      cancelAnimationFrame(frame);
      clearInterval(timer);
      window.removeEventListener('scroll', later);
      window.removeEventListener('resize', later);
    };
  }, [counts, shown]);

  if (!isLoggedIn || !counts || !counts.pins.length) return null;
  // How many are behind the reader: "2/3", or just how many before the first.
  const passed = counts.pins.length - ahead.length;
  const count = passed ? `${passed}/${counts.pins.length}` : String(counts.pins.length);
  const label = `${t('nav.weekAhead')} · ${t('nav.weekWatched')}: ${count}`;
  // The soonest day with a pin still ahead, as the timeline files them; the
  // timeline goes to its highest card not gone to yet. On the timeline it scrolls there
  // itself; elsewhere (the map, a search) the timeline is opened on the pin.
  const goToNext = () => {
    const zone = browserTimeZone();
    let next = pinsAhead(counts.pins, zone);
    // None left below: back to the first from today.
    if (!next.length) {
      remember([]);
      next = counts.pins;
    }
    const days = next.map((pin) => ({ id: pin.id, day: pinDayKey(pin, zone) }));
    const day = days.map((pin) => pin.day).sort(compareDayKeys)[0];
    const ids = days.filter((pin) => pin.day === day).map((pin) => pin.id);
    if (!ids.length) return;
    const went = (id: number) => remember([...seen, id]);
    if (revealPin({ ids, onShown: went })) return;
    went(ids[0]);
    requestTimelineFocus(ids[0]);
    router.push(`/?pin=${ids[0]}`);
  };

  return (
    <button
      type="button"
      onClick={goToNext}
      title={label}
      aria-label={label}
      className="floating flex h-11 shrink-0 items-center gap-2 rounded-full px-3 text-sm font-medium text-ink tabular-nums hover:bg-raised lg:h-auto lg:px-3.5 lg:py-2"
    >
      <span className="text-subtle max-sm:hidden">{t('nav.weekAhead')}</span>
      <span className="flex items-center gap-1">
        <Icon name="eye" className="size-4 text-link" />
        {count}
      </span>
    </button>
  );
}
