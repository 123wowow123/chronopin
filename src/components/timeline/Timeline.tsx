'use client';

import { takeTimelineFocus } from '@/lib/client/timelineFocus';
import { useRouter } from '@/lib/client/navigation';
import { startTransition, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { parseLinkHeader } from '@/lib/client/api';
import { createPageAhead } from '@/lib/client/pageAhead';
import { onLive, onLiveReconnect } from '@/lib/client/liveFeed';
import { useNow } from '@/lib/client/now';
import { safeHtmlInBrowser } from '@/lib/client/sanitize';
import { useManualScrollRestoration } from '@/lib/client/scrollRestoration';
import { useCulturalDays } from '@/lib/client/culturalDays';
import { loadSpecialtyDays } from '@/lib/client/specialtyDays';
import { takeTimelineSpot } from '@/lib/client/returnSpot';
import { trackEvent } from '@/lib/client/analytics';
import { readDayHash, useDayHash } from '@/lib/client/dayHash';
import { settleDayTrip } from '@/lib/client/dayReturn';
import { useTodayHold } from '@/lib/client/todayHold';
import { useQueryState } from '@/lib/client/urlState';
import { viewerPlace, type ViewerPlace } from '@/lib/client/viewerPlace';
import { distanceKm } from '@/lib/distance';
import { radiusFromParam, radiusLabel, radiusSteps, radiusToParam } from '@/lib/radius';
import { usesImperial } from '@/lib/weather';
import { onRevealPin, type Reveal } from '@/lib/client/revealPin';
import { browserTimeZone, useTimeZone } from '@/lib/client/timeZone';
import { compareDayKeys, daysBetween, dayKeyIn, dayStartIn, monthDayOf } from '@/lib/format';
import { DEFAULT_POSTED_WITHIN, SPAN_OPTIONS, offsetDate, spanLabel, spanPhrase, spanToParam } from '@/lib/postedSpan';
import { pinConfidence, pinEvidence } from '@/lib/referenceConfidence';
import { TimelineVideoProvider } from '@/lib/client/timelineVideo';
import { buildBags, pinDayKey, resolveTodayMarker, todayScrollId } from '@/lib/timeline';
import { canJoinTimelineDay, isRestaurantPin } from '@/lib/restaurantTimeline';
import type { TimelineVideoSetting } from '@/lib/timelineVideo';
import type { CardPin, DateTimeJson, NewPin, TimelinePage, TrendingPin } from '@/lib/types';
import { personalWeigher, type UserPreference } from '@/lib/userWiki';
import { DistanceSlider } from './DistanceSlider';
import { TagCloud, tagPillSummary } from './TagCloud';
import { FloatingControls } from './FloatingControls';
import { NewPins, withLivePin } from './NewPins';
import { TimeBlock, TodayMarker, rowWidth } from './TimeBlock';
import { TimeRangeSlider } from './TimeRangeSlider';
import { TrendingPins } from './TrendingPins';
import { AdPanel, AdRow } from '@/components/ads/AdBlock';
import { AdsensePanel } from '@/components/ads/AdsensePanel';
import { useT } from '@/lib/client/i18n';
import { useWholeRowPanels } from '@/lib/client/wholeRows';
import { withPageLang } from '@/lib/client/navigation';
import type { SpecialtyDay } from '@/lib/specialtyDays';
import type { CulturalDay } from '@/lib/culturalDays';

type Links = { previous?: string; next?: string };

// How long a burst of live pin changes is let settle before the days at
// either end of the loaded stretch are counted again.
const RECOUNT_DELAY_MS = 500;

// The pin a timeline opened on (the pin page's "To timeline"): the timeline
// starts there, centred, rather than on today.
type Focus = { id: number; utcStartDateTime: string; allDay?: boolean };

// An ad row follows every third calendar day that has pins, picked by the
// day itself rather than its place in the list, so a row stays put as earlier
// or later days load around it. Never after the last day.
const AD_EVERY_DAYS = 3;
const ringShadow = () => `0 0 0 3px ${getComputedStyle(document.documentElement).getPropertyValue('--color-link').trim()}`;

// An outline that stays on a pin card, until it is cancelled.
function markCard(card: Element) {
  return card.animate([{ boxShadow: ringShadow() }, { boxShadow: ringShadow() }], { fill: 'forwards' });
}

// A moment's outline around a pin card, so the eye lands on it after a jump.
function flashCard(card: Element, delay = 300) {
  if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  const ring = ringShadow();
  card.animate(
    [{ boxShadow: ring }, { boxShadow: ring, offset: 0.65 }, { boxShadow: '0 0 0 3px transparent' }],
    { duration: 3000, delay, easing: 'ease-out' },
  );
}

function adAfterDay(day: string): boolean {
  const match = /^(-?\d+)-(\d{2})-(\d{2})/.exec(day);
  if (!match) return false;
  const date = new Date(0);
  date.setUTCFullYear(Number(match[1]), Number(match[2]) - 1, Number(match[3]));
  const epochDay = Math.floor(date.getTime() / 86400000);
  return ((epochDay % AD_EVERY_DAYS) + AD_EVERY_DAYS) % AD_EVERY_DAYS === 0;
}
// Under the day's cards, as wide as they spread at each width (TimeBlock's PinColumns).
// Which ad blocks a timeline shows when it is not told.
const NO_ADS = { row: false, side: false };
const AD_ROW_PLACE = `mt-6 lg:ms-[170px] ${rowWidth}`;

const NO_TODAY_MARKER: ReturnType<typeof resolveTodayMarker> = { index: -1, atEnd: false, todayBagIndex: -1 };

// The ring the timeline is narrowed to: how far out, and the place it is
// measured from. Only the browser knows that place, so it travels with each
// request rather than sitting in the URL for a shared link to hand on.
type Ring = { km: number; place: ViewerPlace };

// Whether a pin's place falls inside the ring. A pin with no place on the map
// is not near anywhere, which is what the server's ST_DWithin says too.
function inRing(pin: { latitude?: number; longitude?: number }, ring: Ring): boolean {
  if (pin.latitude == null || pin.longitude == null) return false;
  return distanceKm(ring.place, { latitude: pin.latitude, longitude: pin.longitude }) <= ring.km;
}

// The ring as the API reads it: kilometres with the unit spelled out and no
// rounding, whatever unit the reader set it in. Only the URL a person sees is
// tidied - a radius that shifted between requests would move the edge of the
// ring under the pins sitting on it.
function ringParams(params: URLSearchParams, ring: Ring | null) {
  if (!ring) return params;
  params.set('near', `${ring.place.latitude},${ring.place.longitude}`);
  params.set('within', `${ring.km}km`);
  return params;
}

async function fetchPage(query: string): Promise<{ page: TimelinePage; links: Links }> {
  const res = await fetch(withPageLang(`/api/main${query}`), { credentials: 'same-origin' });
  if (!res.ok) {
    throw new Error(`timeline page failed: ${res.status}`);
  }
  const page = (await res.json()) as TimelinePage;
  page.pins = page.pins.map((pin) => ({ ...pin, safeDescription: safeHtmlInBrowser(pin.description) }));
  return { page, links: parseLinkHeader(res.headers.get('link')) };
}

type ViewAnchor = { el: HTMLElement; top: number };

// The first day (or TODAY marker) still showing below the sticky navbar, and
// how far down the window it is.
function dayOnScreen(): ViewAnchor | null {
  const line = document.querySelector('[data-navbar]')?.getBoundingClientRect().bottom ?? 0;
  for (const el of document.querySelectorAll<HTMLElement>('[data-day]')) {
    const box = el.getBoundingClientRect();
    if (box.bottom > line) return { el, top: box.top };
  }
  return null;
}

// How many pins one day really has, loaded or not.
async function fetchDayCount(day: string, timeZone: string, postedWithin: string | null, ring: Ring | null): Promise<number> {
  const params = new URLSearchParams({ day, tz: timeZone });
  if (postedWithin) params.set('created_within', postedWithin);
  ringParams(params, ring);
  const res = await fetch(`/api/main/day?${params}`, { credentials: 'same-origin' });
  if (!res.ok) {
    throw new Error(`timeline day count failed: ${res.status}`);
  }
  return ((await res.json()) as { count: number }).count;
}

// The home timeline: the first page arrives server-rendered; earlier and later
// pages load as the reader scrolls toward either end.
export function Timeline({
  focus,
  initialPins,
  initialDateTimes,
  initialLinks,
  serverTimeZone,
  initialPostedWithin,
  initialWithin,
  defaultPostedWithin,
  initialSpecialtyDays,
  initialCulturalDays,
  serverNow,
  minConfidence,
  video,
  sliderTyping = false,
  ads = NO_ADS,
  trending,
  newPins: initialNewPins,
  preference,
}: {
  focus: Focus | null;
  initialPins: CardPin[];
  initialDateTimes: DateTimeJson[];
  initialLinks: Links;
  serverTimeZone: string;
  initialPostedWithin: string | null;
  // The ring from the URL (?within=50km), as written. It is only resolved in
  // the browser: the radius may be a bare number in the reader's own unit,
  // and the place to measure from is the browser's alone.
  initialWithin: string | null;
  // The viewer's saved preference (or the site default): left out of the URL.
  defaultPostedWithin: string | null;
  initialSpecialtyDays: Record<string, SpecialtyDay[]>;
  // The cultural holidays of the first page's days, keyed by day; the rest load by year.
  initialCulturalDays: Record<string, CulturalDay[]>;
  // When the server rendered, so "today" matches during hydration.
  serverNow: string;
  // The score a pin needs to show (the admin setting), or null to show every pin.
  minConfidence: number | null;
  // Whether a card here loads its video player on a phone (the admin setting).
  video: TimelineVideoSetting;
  // Whether the filter sliders offer a typed box (the admin setting).
  sliderTyping?: boolean;
  // The admin setting: whether the day-to-day ad row and the side ad panel show.
  ads?: { row: boolean; side: boolean; sideAdsense?: string | null };
  // The most viewed pins with rising views, beside the cards on wide screens.
  trending: { pins: TrendingPin[]; days: number };
  // The pins added most recently, under trending on wide screens. Kept live
  // from the same SSE stream as the timeline itself, so a new pin appears
  // here without a reload or any polling of its own.
  newPins: NewPin[];
  // The signed-in viewer's preference wiki, which weighs a crowded day's
  // pick toward what they open and lean to; null for none.
  preference: UserPreference | null;
}) {
  const timeZone = useTimeZone(serverTimeZone);
  const t = useT();
  const [pins, setPins] = useState(initialPins);
  const [newPins, setNewPins] = useState(initialNewPins);
  const [dateTimes, setDateTimes] = useState(initialDateTimes);
  const [links, setLinks] = useState(initialLinks);
  const [postedWithin, setPostedWithin] = useState(initialPostedWithin);
  // Miles or kilometres, and roughly where the viewer is: both the browser's
  // to answer, so neither is known until it has hydrated and looked.
  const [imperial, setImperial] = useState(false);
  const [place, setPlace] = useState<ViewerPlace | null>(null);
  const [radiusKm, setRadiusKm] = useState<number | null>(null);
  // Memoised: the day counts and the live feed both watch it, and a fresh
  // object each render would set them going again on every keystroke.
  const ring = useMemo<Ring | null>(() => (radiusKm && place ? { km: radiusKm, place } : null), [radiusKm, place]);
  useQueryState({ posted: spanToParam(postedWithin, defaultPostedWithin), within: radiusToParam(radiusKm, imperial) });
  const [status, setStatus] = useState<'ready' | 'loading' | 'error'>('ready');
  // Whether the loaded stretch was fetched around a day from the URL's hash
  // rather than around now, so it need not reach today.
  const [jumped, setJumped] = useState(false);
  // Bumped when pins are added, edited or removed, so the days at either end
  // of the loaded stretch are counted again: any change may have moved a pin
  // into or out of one.
  const [countsVersion, setCountsVersion] = useState(0);
  const [specialtyDays, setSpecialtyDays] = useState(initialSpecialtyDays);
  // Ticks each minute, so "today" rolls over at midnight.
  const now = useNow(60_000, new Date(serverNow).getTime());

  const loadToken = useRef(0);
  // Pages fetched ahead of the reader (src/lib/client/pageAhead.ts).
  const [ahead] = useState(() => createPageAhead(fetchPage));
  const busy = useRef({ previous: false, next: false });
  const scrolledToToday = useRef(false);
  // The day from the URL's hash to open on (see src/lib/client/dayHash.ts),
  // read once as the first page is on screen and kept while its page loads.
  const hashRead = useRef(false);
  const dayTarget = useRef<string | null>(null);
  // The day on screen as something above it changes, to keep it where it was.
  const viewAnchor = useRef<ViewAnchor | null>(null);

  const todayKey = dayKeyIn(now, timeZone);
  // Whether the timeline is showing less than all of itself, which decides
  // what an empty day is worth (see bags).
  const filtered = !!postedWithin || !!ring;
  const bags = useMemo(() => {
    const all = buildBags(pins, dateTimes, timeZone);
    // Narrowed to a posting window or to a ring around the viewer, the pins
    // left are spread thin, and the days between them carry nothing but their
    // own holidays. Each of those is a full block of empty timeline beside its
    // markers: within 25 miles a few pages come to 667 of them against 118
    // cards, and the cards that survived the filter are lost among them. So a
    // filtered timeline draws only days that have a pin, and the holidays show
    // where they always did on such a day - as tags beside its cards.
    //
    // Whole, the timeline keeps them: its pins are a day or two apart, so a
    // marker's own day sits among cards as furniture rather than filler.
    return filtered ? all.filter((bag) => bag.pins.length) : all;
  }, [pins, dateTimes, timeZone, filtered]);
  const boost = useMemo(() => (preference ? personalWeigher(preference) : undefined), [preference]);
  // Opened on a pin far from today, the pages loaded may not reach it yet: no
  // TODAY marker at the edge of that stretch until they do. A timeline opened
  // on today always reaches it.
  const reachesToday =
    (!focus && !jumped) ||
    (bags.length > 0 &&
      (daysBetween(bags[0].day, todayKey) >= 0 || !links.previous) &&
      (daysBetween(todayKey, bags[bags.length - 1].day) >= 0 || !links.next));
  const marker = reachesToday ? resolveTodayMarker(bags, todayKey) : NO_TODAY_MARKER;
  const router = useRouter();

  const culturalDays = useCulturalDays(
    initialCulturalDays,
    useMemo(() => [...bags.map((bag) => bag.day), todayKey], [bags, todayKey]),
  );

  useEffect(() => {
    if (bags.some((bag) => !(monthDayOf(bag.day) in specialtyDays))) {
      loadSpecialtyDays().then((all) => setSpecialtyDays(all));
    }
  }, [bags, specialtyDays]);

  // A new window or a new ring reloads from the server: the timeline only
  // holds the pages it has scrolled through, so filtering locally would miss
  // pins and page through the unfiltered set. Given a day (from the URL's
  // hash), the page is fetched around that day's start instead of now, and
  // the timeline opens on it, unless the caller does its own scrolling
  // (stay). False when the load failed.
  const reload = useCallback(async (within: string | null, nextRing: Ring | null, day: string | null = null, stay = false) => {
    const params = new URLSearchParams();
    if (within) params.set('created_within', within);
    ringParams(params, nextRing);
    // The hash is written in the browser's zone, whatever the server rendered in.
    if (day) params.set('around', new Date(dayStartIn(day, browserTimeZone())).toISOString());
    const token = ++loadToken.current;
    ahead.clear();
    setStatus('loading');
    try {
      const { page, links: pageLinks } = await fetchPage(params.size ? `?${params}` : '');
      if (token !== loadToken.current) return true;
      if (!stay) {
        scrolledToToday.current = false;
        dayTarget.current = day;
      }
      setJumped(!!day);
      setPins(page.pins);
      setDateTimes(page.dateTimes);
      setLinks(pageLinks);
      setStatus('ready');
      return true;
    } catch {
      if (token !== loadToken.current) return true;
      setStatus('error');
      return false;
    }
  }, [ahead]);

  // The latest posting window, for the one effect below that runs long after
  // the render it was started in.
  const latestPosted = useRef(postedWithin);
  useLayoutEffect(() => {
    latestPosted.current = postedWithin;
  });

  // Roughly where the viewer is, asked once (viewerPlace prompts for nothing),
  // and whether they read miles. The ring is measured from that place, so a
  // ring the URL already carries can only be applied once it is known: the
  // server rendered the first page without it, since only the browser knows
  // where the viewer is.
  useEffect(() => {
    let cancelled = false;
    void viewerPlace().then((found) => {
      if (cancelled || !found) return;
      const units = usesImperial();
      setImperial(units);
      setPlace(found);
      // A bare radius in the URL ("within=50") is read in the unit the reader
      // uses, so the ring can only be resolved once that is known too.
      const asked = radiusFromParam(initialWithin, units);
      if (!asked) return;
      setRadiusKm(asked);
      // Kept on the day the hash names, if it names one.
      void reload(latestPosted.current, { km: asked, place: found }, readDayHash());
    });
    return () => {
      cancelled = true;
    };
  }, [initialWithin, reload]);

  const scrollToToday = useCallback(() => {
    const id = todayScrollId(bags, resolveTodayMarker(bags, dayKeyIn(Date.now(), timeZone)));
    const el = id && document.getElementById(id);
    if (el) {
      el.scrollIntoView({ block: 'start' });
    }
  }, [bags, timeZone]);

  // Opening and the Today button both hold today in place while the cards
  // above it finish growing.
  const holdToday = useTodayHold(scrollToToday);

  // Whether a day falls within the stretch loaded (or past an end with nothing
  // more beyond it), so the timeline can open on it without another page.
  const holdsDay = useCallback(
    (day: string) =>
      bags.length > 0 &&
      (compareDayKeys(day, bags[0].day) >= 0 || !links.previous) &&
      (compareDayKeys(day, bags[bags.length - 1].day) <= 0 || !links.next),
    [bags, links],
  );
  // A day from the hash, held in place the same way as today. The day's own
  // block, or the next one drawn (a filtered timeline draws only days with
  // pins, and a quiet day may have none), or the last.
  const heldDay = useRef<string | null>(null);
  const scrollToDay = useCallback(() => {
    const day = heldDay.current;
    if (!day || !bags.length) return;
    if (day === dayKeyIn(Date.now(), timeZone)) {
      scrollToToday();
      return;
    }
    const bag = bags.find((b) => compareDayKeys(b.day, day) >= 0) ?? bags[bags.length - 1];
    document.getElementById(`day-${bag.day}`)?.scrollIntoView({ block: 'start' });
  }, [bags, timeZone, scrollToToday]);
  const holdDay = useTodayHold(scrollToDay);

  // The focused pin's card, or its day when the card is not drawn (hidden in
  // a duplicate stack, or filtered out).
  const focusTarget = useCallback(
    () => (focus ? (document.getElementById(`pin-${focus.id}`) ?? document.getElementById(`day-${pinDayKey(focus, timeZone)}`)) : null),
    [focus, timeZone],
  );
  // Back from logging in: how far down the window the focused card was.
  const spotTop = useRef<number | null>(null);
  const scrollToFocus = useCallback(() => {
    const el = focusTarget();
    if (el && spotTop.current !== null && el.id === `pin-${focus?.id}`) {
      window.scrollTo({ top: window.scrollY + el.getBoundingClientRect().top - spotTop.current });
      return;
    }
    // In the middle of the window, unless it is too tall to fit there. Only as
    // near as the page scrolls: near either end of the timeline it stops short.
    el?.scrollIntoView({ block: el.offsetHeight > window.innerHeight * 0.8 ? 'start' : 'center' });
  }, [focus, focusTarget]);
  // Held the same way as today, while the cards above it grow.
  const holdFocus = useTodayHold(scrollToFocus);
  const flashed = useRef(false);

  // Open on the day in the URL's hash, else the focused pin, else today, once
  // the first page is on screen.
  // Not while hydration still draws the days in the server's zone: its today
  // can be tomorrow (UTC after a US evening), and the jump there would be
  // undone a moment later when the browser's zone redraws them.
  useLayoutEffect(() => {
    if (scrolledToToday.current || !bags.length || timeZone !== browserTimeZone()) return;
    if (!hashRead.current) {
      hashRead.current = true;
      dayTarget.current = readDayHash();
      if (dayTarget.current) trackEvent('timeline_day', { day: dayTarget.current, days_from_today: daysBetween(todayKey, dayTarget.current), source: 'link' });
    }
    const day = dayTarget.current;
    if (day) {
      // Not among the pages loaded: fetch the page around it, and this runs
      // again once it is in. A failed fetch opens on today as it always did.
      if (!holdsDay(day) && !jumped) {
        void reload(postedWithin, ring, day).then((ok) => {
          if (ok || scrolledToToday.current) return;
          dayTarget.current = null;
          scrolledToToday.current = true;
          setStatus('ready');
          holdToday();
        });
        return;
      }
      dayTarget.current = null;
      scrolledToToday.current = true;
      heldDay.current = day;
      holdDay();
      return;
    }
    scrolledToToday.current = true;
    const target = focusTarget();
    if (!target) {
      holdToday();
      return;
    }
    spotTop.current = focus ? takeTimelineSpot(focus.id) : null;
    holdFocus();
    // Put back where the reader left it, the card needs no pointing out.
    if (spotTop.current !== null) return;
    // A moment's outline, so the eye lands on the card it came back to.
    const card = target.querySelector('article');
    // Delayed and long enough to outlast the page still loading around it.
    if (card && !flashed.current) {
      flashed.current = true;
      flashCard(card);
    }
  }, [bags, focus, focusTarget, holdFocus, holdToday, holdDay, holdsDay, jumped, reload, postedWithin, ring, todayKey, timeZone]);

  // Today is not among the pages loaded (the timeline opened on a pin far from
  // it): open the timeline on today instead, keeping the posting window.
  const goToToday = useCallback(() => {
    if (reachesToday) {
      holdToday();
      return;
    }
    // Opened on a far day from the hash: the pages around now load in place,
    // and the timeline opens on today once they are in.
    if (!focus) {
      dayTarget.current = null;
      void reload(postedWithin, ring);
      return;
    }
    const query = new URLSearchParams();
    const posted = spanToParam(postedWithin, defaultPostedWithin);
    if (posted) query.set('posted', posted);
    const within = radiusToParam(radiusKm, imperial);
    if (within) query.set('within', within);
    router.push(query.size ? `/?${query}` : '/');
  }, [reachesToday, holdToday, focus, reload, ring, postedWithin, defaultPostedWithin, radiusKm, imperial, router]);
  // After the effect above, so the position it records on mount is today's.
  useManualScrollRestoration();
  // Showing again after a "To timeline" click: this page was kept from an
  // earlier visit to the same URL, and the position put back above is where
  // that visit ended. The pin asked for is scrolled to again instead.
  useLayoutEffect(() => {
    if (focus && takeTimelineFocus(focus.id)) holdFocus();
  }, [focus, holdFocus]);

  // The day at the top of the window rides in the URL's hash once the reader
  // scrolls, so a reload or a shared link opens there, and each day they
  // settle on is counted in Analytics. A hash typed into the address bar is
  // gone to like one opened from a link.
  useDayHash({
    ready: () => scrolledToToday.current,
    onDay: (day) => trackEvent('timeline_day', { day, days_from_today: daysBetween(todayKey, day), source: 'scroll' }),
    onJump: (day) => {
      trackEvent('timeline_day', { day, days_from_today: daysBetween(todayKey, day), source: 'link' });
      if (holdsDay(day)) {
        heldDay.current = day;
        holdDay();
      } else {
        void reload(postedWithin, ring, day);
      }
    },
  });

  // Showing again (or for the first time), the timeline ends any trip out to
  // a day's search: that page's pill back is for while it is behind it.
  useEffect(() => {
    settleDayTrip();
  }, []);

  const merge = useCallback((page: TimelinePage) => {
    setPins((current) => {
      const byId = new Map(current.map((p) => [p.id, p]));
      page.pins.forEach((p) => byId.set(p.id, p));
      return [...byId.values()];
    });
    setDateTimes((current) => {
      const byId = new Map(current.map((d) => [d.id, d]));
      page.dateTimes.forEach((d) => byId.set(d.id, d));
      return [...byId.values()];
    });
  }, []);

  // Live changes from other people (new pins, edits, watch counts), for pins
  // within the stretch of timeline already loaded and the new pins panel, over
  // the page's one live stream.
  const liveBefore = useRef(false);
  useEffect(() => {
    // A burst of changes (a scrape adding a dozen pins) asks for counts once.
    let recount: ReturnType<typeof setTimeout> | undefined;
    const onPin = (type: string, changed: CardPin) => {
      if (type === 'pin:save' || type === 'pin:update' || type === 'pin:remove') {
        clearTimeout(recount);
        recount = setTimeout(() => setCountsVersion((v) => v + 1), RECOUNT_DELAY_MS);
      }
      const withHtml = { ...changed, safeDescription: safeHtmlInBrowser(changed.description) };
      // A pin edited below the timeline's confidence bar leaves it, as it
      // would on reload; a new one below the bar never joins.
      const confidence = pinConfidence(pinEvidence(changed));
      const belowBar = minConfidence !== null && confidence !== undefined && confidence < minConfidence;
      setNewPins((list) => withLivePin(list, type, changed, belowBar));
      if (type === 'pin:remove' || belowBar) {
        setPins((list) => list.filter((p) => p.id !== changed.id));
        return;
      }
      // A pin moved outside the ring the timeline is narrowed to leaves the
      // cards, as it would on reload, and one saved outside it never joins.
      // The new pins panel is not narrowed by distance, so it keeps both.
      if (ring && !inRing(changed, ring)) {
        setPins((list) => list.filter((p) => p.id !== changed.id));
      } else {
        setPins((list) => {
          const index = list.findIndex((p) => p.id === changed.id);
          // A broadcast cannot establish that the whole date is empty (an
          // edge day may be only partly loaded). New/moved venue cards wait
          // for server selection; existing fallback cards can update in place.
          if (isRestaurantPin(changed) && changed.id !== focus?.id) {
            if (index === -1) return list;
            if (!isRestaurantPin(list[index]) || pinDayKey(list[index], timeZone) !== pinDayKey(changed, timeZone)) {
              return list.filter((pin) => pin.id !== changed.id);
            }
          }
          if (index !== -1) {
            // Broadcasts carry no viewer, so keep this viewer's own watch state.
            // Watches, opens and impressions stay the counts the day's pick was
            // drawn with: a watch (this viewer's or anyone's) moving the card
            // under the reader waits for the next load. The card's own watch
            // and view counts follow the live stream themselves.
            const prev = list[index];
            const next = [...list];
            next[index] = {
              ...withHtml,
              hasFavorite: prev.hasFavorite,
              favoriteCount: prev.favoriteCount,
              viewCount: prev.viewCount,
              impressionCount: prev.impressionCount,
              companyMarketCap: prev.companyMarketCap,
              marketImpact: prev.marketImpact,
              marketImpactReason: prev.marketImpactReason,
              marketImpactAssets: prev.marketImpactAssets,
            };
            return next;
          }
          const createdSince = postedWithin ? offsetDate(new Date(), postedWithin, -1) : null;
          return canJoinTimelineDay(list, changed, type, timeZone, createdSince) ? [...list, withHtml] : list;
        });
      }
    };
    const stops = ['pin:save', 'pin:update', 'pin:remove', 'pin:favorite', 'pin:unfavorite', 'pin:like', 'pin:unlike'].map((type) =>
      onLive<CardPin>(type, (changed) => onPin(type, changed)),
    );
    // What broadcasts may have been missed - while the stream was down, or
    // while this page sat hidden (React Activity keeps it mounted but stops
    // its effects) - the new pins panel fetches again rather than goes stale.
    const refreshNewPins = () => {
      fetch(withPageLang('/api/pins/highlights'), { credentials: 'same-origin' })
        .then((res) => (res.ok ? (res.json() as Promise<{ newPins: NewPin[] }>) : null))
        .then((next) => {
          if (next) setNewPins(next.newPins);
        })
        .catch(() => {});
    };
    if (liveBefore.current) refreshNewPins();
    liveBefore.current = true;
    const stopReconnect = onLiveReconnect(refreshNewPins);
    return () => {
      clearTimeout(recount);
      stops.forEach((stop) => stop());
      stopReconnect();
    };
  }, [minConfidence, ring, focus?.id, timeZone, postedWithin]);

  // The page past each end of what is loaded, fetched as soon as its link is
  // known, so reaching an end shows it at once rather than waiting on it.
  useEffect(() => {
    ahead.warm(links.next);
    ahead.warm(links.previous);
  }, [ahead, links]);

  const loadMore = useCallback(
    async (direction: 'previous' | 'next') => {
      const query = links[direction];
      if (!query || busy.current[direction]) return;
      busy.current[direction] = true;
      const token = loadToken.current;
      try {
        const { page, links: pageLinks } = await ahead.take(query);
        if (token !== loadToken.current) return;
        if (!page.pins.length && !page.dateTimes.length) {
          setLinks((l) => ({ ...l, [direction]: undefined }));
          return;
        }
        const add = () => {
          merge(page);
          setLinks((l) => ({ ...l, [direction]: pageLinks[direction] }));
        };
        if (direction === 'previous') {
          // Added above: drawn at once, so the view is held still from the
          // scroll position read here.
          viewAnchor.current ??= dayOnScreen();
          add();
        } else {
          // Added below the reader, out of sight: drawn as a transition, which
          // gives way to their scrolling rather than holding up a frame.
          startTransition(add);
        }
      } catch {
        // Try again on the next scroll.
      } finally {
        busy.current[direction] = false;
      }
    },
    [ahead, links, merge],
  );

  // Sentinels at either end load the next page before the reader gets there:
  // about three screens early, so it is in (from memory, above) well before
  // a fast scroll reaches the end.
  const topRef = useRef<HTMLDivElement>(null);
  const bottomRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (!entry.isIntersecting || !scrolledToToday.current) continue;
          void loadMore(entry.target === topRef.current ? 'previous' : 'next');
        }
      },
      { rootMargin: '2500px 0px' },
    );
    if (topRef.current) observer.observe(topRef.current);
    if (bottomRef.current) observer.observe(bottomRef.current);
    return () => observer.disconnect();
  }, [loadMore]);

  // A day as a search (date:), for its "View all": the same
  // "posted within" window, written as the search page reads it.
  const daySearchHref = useCallback(
    (day: string) => {
      const params = new URLSearchParams({ q: `date:${day}` });
      const posted = spanToParam(postedWithin, DEFAULT_POSTED_WITHIN);
      if (posted) params.set('posted', posted);
      return `/search?${params}`;
    },
    [postedWithin],
  );

  // A pin to scroll to in place (the Week pill): later pages are loaded until
  // they reach it, and it is added when the timeline's own pick leaves it out.
  // Its day keeps its card as it would a focused pin's. Given several pins of
  // one day, the card highest on screen is taken, so stepping runs downward.
  const [reveal, setReveal] = useState<(Reveal & { ask: number }) | null>(null);
  const revealed = useRef(0);
  const fetched = useRef(new Map<number, CardPin>());
  // A smooth scroll is dropped when the days around it are still settling, so
  // it is looked at again a few times and redone, until the reader takes over.
  const stopScroll = useRef<() => void>(() => {});
  // The outline on the card last gone to; it moves on with the next one.
  const mark = useRef<Animation | null>(null);
  // A pin far off is jumped to rather than scrolled to, and held there while
  // the cards and pages around it come in.
  const heldPin = useRef('');
  const holdPin = useTodayHold(
    useCallback(() => {
      const el = document.getElementById(heldPin.current);
      if (el) el.scrollIntoView({ block: el.offsetHeight > window.innerHeight * 0.8 ? 'start' : 'center', behavior: 'instant' });
    }, []),
  );
  // The ask whose pin was past the loaded pages, and whether they are in yet.
  const leap = useRef({ ask: 0, loading: false });
  const scrollToReveal = useCallback((elementId: string) => {
    stopScroll.current();
    const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    let last = NaN;
    const go = () => {
      const el = document.getElementById(elementId);
      if (!el) return;
      const tall = el.offsetHeight > window.innerHeight * 0.8;
      const box = el.getBoundingClientRect();
      // Already wholly in view: no nudge, which could run back up.
      if (box.top >= 56 && box.bottom <= window.innerHeight) return;
      const off = tall ? box.top : box.top + box.height / 2 - window.innerHeight / 2;
      // Left alone while it is still on its way.
      const moving = !Number.isNaN(last) && window.scrollY !== last;
      last = window.scrollY;
      if (Math.abs(off) > 80 && !moving) el.scrollIntoView({ block: tall ? 'start' : 'center', behavior: still ? 'auto' : 'smooth' });
    };
    // A pin card is outlined at once, so it is already lit as the scroll
    // brings it in (a day stands in for a card folded into a stack, and is
    // left plain). The outline stays until another pin is gone to.
    mark.current?.cancel();
    const card = elementId.startsWith('pin-') ? document.getElementById(elementId)?.querySelector('article') : null;
    mark.current = card ? markCard(card) : null;
    const target = document.getElementById(elementId);
    if (target && Math.abs(target.getBoundingClientRect().top) > window.innerHeight * 2) {
      heldPin.current = elementId;
      holdPin();
      return;
    }
    go();
    const timers = [400, 800, 1200, 1800, 2500].map((wait) => setTimeout(go, wait));
    const takeovers = ['wheel', 'touchstart', 'pointerdown', 'keydown'] as const;
    const stop = () => {
      timers.forEach(clearTimeout);
      takeovers.forEach((type) => window.removeEventListener(type, stop));
    };
    takeovers.forEach((type) => window.addEventListener(type, stop, { passive: true }));
    stopScroll.current = stop;
  }, [holdPin]);
  useEffect(() => () => stopScroll.current(), []);
  useEffect(() => onRevealPin((asked) => setReveal((last) => ({ ...asked, ask: (last?.ask ?? 0) + 1 }))), []);
  useEffect(() => {
    if (!reveal || revealed.current === reveal.ask) return;
    const { ids, ask, onShown } = reveal;
    let live = true;
    const run = async () => {
      const found = await Promise.all(
        ids.map(async (id) => {
          const held = pins.find((p) => p.id === id) ?? fetched.current.get(id);
          if (held) return held;
          const res = await fetch(withPageLang(`/api/pins/${id}`), { credentials: 'same-origin' });
          if (!res.ok) return null;
          const body = (await res.json()) as CardPin;
          const pin = { ...body, safeDescription: safeHtmlInBrowser(body.description) };
          fetched.current.set(id, pin);
          return pin;
        }),
      );
      const wanted = found.filter((p) => p !== null);
      if (!live || !wanted.length) return;
      const day = pinDayKey(wanted[0], timeZone);
      if (leap.current.ask === ask && leap.current.loading) return;
      // Past either end of what is loaded: the page around its day is fetched
      // in one go, and the days between load as the reader scrolls to them.
      const beyond =
        bags.length > 0 &&
        ((!!links.previous && compareDayKeys(day, bags[0].day) < 0) || (!!links.next && compareDayKeys(day, bags[bags.length - 1].day) > 0));
      if (beyond && leap.current.ask !== ask) {
        leap.current = { ask, loading: true };
        void reload(postedWithin, ring, day, true).then(() => {
          leap.current = { ask, loading: false };
          // Looked at again, whether or not the load changed anything.
          setReveal((last) => last && { ...last });
        });
        return;
      }
      const missing = wanted.filter((w) => !pins.some((p) => p.id === w.id));
      if (missing.length) {
        // On the last day loaded, its page may hold it: load on, and this runs
        // again with the page in.
        if (links.next && bags.length && compareDayKeys(day, bags[bags.length - 1].day) === 0) void loadMore('next');
        else setPins((list) => [...list, ...missing]);
        return;
      }
      const cards = wanted
        .flatMap(({ id }) => {
          const el = document.getElementById(`pin-${id}`);
          return el ? [{ id, el, box: el.getBoundingClientRect() }] : [];
        })
        .sort((a, b) => a.box.top - b.box.top || a.box.left - b.box.left);
      // The day, when the pin is folded into a duplicate's stack.
      const el = cards[0]?.el ?? document.getElementById(`day-${day}`);
      if (!el) return;
      revealed.current = ask;
      onShown(cards[0]?.id ?? wanted[0].id);
      scrollToReveal(el.id);
    };
    void run().catch(() => undefined);
    return () => {
      live = false;
    };
  }, [reveal, pins, links, bags, timeZone, loadMore, scrollToReveal, reload, postedWithin, ring]);

  // The days at either end of what is loaded, where more pages wait beyond:
  // a page can stop partway through them, so their bags may hold only a few
  // of their pins. Each is counted on the server, so its "View all" appears
  // and counts the pins still to come. Counts are kept per zone and window.
  const edgeDays = useMemo(() => {
    const days = new Set<string>();
    if (bags.length && links.previous) days.add(bags[0].day);
    if (bags.length && links.next) days.add(bags[bags.length - 1].day);
    return days;
  }, [bags, links]);
  const ringKey = ring ? `${ring.place.latitude},${ring.place.longitude},${ring.km}` : '';
  const countKey = (day: string) => `${day}|${timeZone}|${postedWithin ?? ''}|${ringKey}`;
  const [dayCounts, setDayCounts] = useState<Record<string, number>>({});
  const countsAsked = useRef(new Set<string>());
  useEffect(() => {
    if (countsVersion) countsAsked.current.clear();
  }, [countsVersion]);
  useEffect(() => {
    // Hydration renders in the server's zone and switches to the browser's
    // right after: counting in the first would only be thrown away.
    if (timeZone !== browserTimeZone()) return;
    for (const day of edgeDays) {
      const key = `${day}|${timeZone}|${postedWithin ?? ''}|${ringKey}`;
      if (countsAsked.current.has(key)) continue;
      countsAsked.current.add(key);
      fetchDayCount(day, timeZone, postedWithin, ring).then(
        (count) => {
          viewAnchor.current ??= dayOnScreen();
          setDayCounts((counts) => ({ ...counts, [key]: count }));
        },
        // Asked again when the day is next at an edge.
        () => countsAsked.current.delete(key),
      );
    }
  }, [edgeDays, timeZone, postedWithin, ring, ringKey, countsVersion]);

  // Keep the view still when a page is added above it, or a day count turns
  // up a "View all" there: the day on screen goes back to where it was. By
  // that day rather than the page's height, since a page above can also add
  // pins to the day being read (today's earlier hours), which grows it below
  // the reader and must not scroll them.
  useLayoutEffect(() => {
    const anchor = viewAnchor.current;
    if (anchor) {
      viewAnchor.current = null;
      if (anchor.el.isConnected) window.scrollBy({ top: anchor.el.getBoundingClientRect().top - anchor.top });
    }
  }, [pins, dateTimes, dayCounts]);

  function changePostedWithin(within: string | null) {
    if ((postedWithin || null) === (within || null)) return;
    setPostedWithin(within);
    void reload(within, ring);
  }

  function changeRadius(km: number | null) {
    if (radiusKm === km) return;
    setRadiusKm(km);
    // No place to measure from (a refused lookup, a zone that names no city):
    // the slider is not shown at all, so this cannot narrow to nothing.
    void reload(postedWithin, km && place ? { km, place } : null);
  }

  // Refitted when either side panel's rows change.
  // How many ads the side panel got (null until they come), so the column is
  // fitted again once they do - or once the panel's placeholder is dropped.
  const [sideAds, setSideAds] = useState<number | null>(null);
  const highlightRows = useMemo(() => [trending.pins, newPins, sideAds], [trending.pins, newPins, sideAds]);
  const highlightsRef = useWholeRowPanels<HTMLDivElement>(highlightRows);

  const empty = !bags.length;
  const phrase = spanPhrase(postedWithin, t.locale);
  const radiusText = radiusLabel(radiusKm, imperial, t.locale);
  // Behind one pill, both sliders share its face, so it is captioned for the
  // pair ("Filter") and says what each is set to; each keeps its own heading
  // inside, being a row that folds its slider away like the tag panel above.
  const summary = ring ? `${spanLabel(postedWithin, t.locale)} · ${radiusText}` : spanLabel(postedWithin, t.locale);

  return (
    <TimelineVideoProvider setting={video}>
      <div className="px-[max(0.375rem,env(safe-area-inset-left))] pb-24 lg:px-4 xl:pe-[288px]">
        <FloatingControls
          merge
          typing={sliderTyping}
          summaryCaption={t('controls.filter')}
          summary={summary}
          summaryIsPostedWithin={false}
          onToday={goToToday}
          tags={{ summary: tagPillSummary(undefined, t.locale), control: <TagCloud postedWithin={postedWithin} /> }}
          aside={
            // Needs room for trending's heading and one row (basis-28), or both
            // panels go. Inside, the two split the room, each showing whole rows.
            <div ref={highlightsRef} className="pointer-events-none flex min-h-0 grow basis-28 flex-col flex-wrap gap-2 overflow-clip [&>*]:pointer-events-auto [&>*]:w-full">
              <TrendingPins pins={trending.pins} days={trending.days} />
              <NewPins pins={newPins} />
              {ads.side ? ads.sideAdsense ? <AdsensePanel unit={ads.sideAdsense} onAds={setSideAds} /> : <AdPanel onAds={setSideAds} /> : null}
            </div>
          }
        >
          <TimeRangeSlider
            steps={SPAN_OPTIONS}
            past={postedWithin}
            pastOnly
            collapsible
            onChange={({ past }) => changePostedWithin(past)}
          />
          {/* Only once the browser has found somewhere to measure from: with
              no place there is no ring to set, and a crawler or a viewer on a
              zone that names no city sees the timeline as it always was. */}
          {place ? (
            <DistanceSlider
              steps={radiusSteps(imperial)}
              radius={radiusKm}
              imperial={imperial}
              placeName={place.name}
              collapsible
              onChange={changeRadius}
            />
          ) : null}
        </FloatingControls>

        <div ref={topRef} aria-hidden className="h-px" />

        <div className="relative lg:min-h-[calc(100dvh-52px-6rem)] lg:before:absolute lg:before:top-0 lg:before:-bottom-24 lg:before:start-[140px] lg:before:w-px lg:before:bg-rail lg:before:content-['']">
          {bags.map((bag, index) => (
            <div key={bag.day}>
              {marker.index === index ? <TodayMarker day={todayKey} specialtyDays={specialtyDays[monthDayOf(todayKey)] || []} culturalDays={culturalDays[todayKey]} /> : null}
              <TimeBlock
                bag={bag}
                todayKey={todayKey}
                specialtyDays={specialtyDays[monthDayOf(bag.day)] || []}
                culturalDays={culturalDays[bag.day]}
                serverTimeZone={serverTimeZone}
                // The first bag is what paints before hydration scrolls to
                // today, so both hold a likely LCP image.
                firstPinPriority={index === 0 || index === (marker.index === -1 ? marker.todayBagIndex : marker.index)}
                sample
                focusId={reveal?.ids.find((id) => bag.pins.some((p) => p.id === id)) ?? focus?.id}
                boost={boost}
                daySearchHref={daySearchHref}
                dayTotal={edgeDays.has(bag.day) ? dayCounts[countKey(bag.day)] : undefined}
                adRow={ads.row && index < bags.length - 1 && adAfterDay(bag.day) ? <AdRow slot="timeline-row" className={AD_ROW_PLACE} /> : null}
              />
            </div>
          ))}
          {marker.atEnd ? <TodayMarker day={todayKey} specialtyDays={specialtyDays[monthDayOf(todayKey)] || []} culturalDays={culturalDays[todayKey]} /> : null}
        </div>

        <div ref={bottomRef} aria-hidden className="h-px" />

        {status === 'loading' ? <p className="mt-16 text-center text-subtle" role="status">{t('common.loading')}</p> : null}
        {status === 'error' ? <p className="mt-16 text-center text-lg text-subtle">{t('timeline.error')}</p> : null}
        {status === 'ready' && empty ? (
          <p className="mt-16 text-center text-lg text-subtle">
            {ring
              ? t('timeline.noPinsNear', { radius: radiusText })
              : postedWithin
                ? t('timeline.noPinsPosted', { span: phrase })
                : t('timeline.error')}
          </p>
        ) : null}
      </div>
    </TimelineVideoProvider>
  );
}
