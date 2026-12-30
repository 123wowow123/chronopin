'use client';

import { AdMapStrip } from '@/components/ads/AdBlock';
import Anchor from '@/components/ui/Anchor';
import 'leaflet/dist/leaflet.css';
import L from 'leaflet';
import { localizeHere, useRouter, useSearchParams, withPageLang } from '@/lib/client/navigation';
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { MAP_ATTRIBUTION_PREFIX, TILE_ATTRIBUTION, TILE_URL } from '@/components/pin/PinMap';
import { FloatingControls, useInDrawerPanel } from '@/components/timeline/FloatingControls';
import { TagCloud, tagPillSummary } from '@/components/timeline/TagCloud';
import { TimeRangeSlider } from '@/components/timeline/TimeRangeSlider';
import { ListingView } from '@/components/listings/ListingView';
import { listingTitle, mediaUrl, priceLine } from '@/components/listings/parts';
import { dayKeyIn, formatDayKey, money } from '@/lib/format';
import { mapStats, type MapStat } from '@/lib/mapStats';
import { Icon } from '@/components/ui/Icon';
import { blobUrl } from '@/lib/appConfig';
import { api } from '@/lib/client/api';
import { canonicalCategory, isCategory } from '@/lib/categories';
import { clearSpot, peekMapSpot, setMapViewSource } from '@/lib/client/returnSpot';
import { useQueryState } from '@/lib/client/urlState';
import { viewerPlace } from '@/lib/client/viewerPlace';
import { closeDrawer } from '@/lib/client/controlsDrawer';
import { distanceKm, formatDistance, greatCirclePoints } from '@/lib/distance';
import { usesImperial } from '@/lib/weather';
import { DEFAULT_POSTED_WITHIN, EVENT_SPAN_OPTIONS, SPAN_OPTIONS, eventSpanSummary, offsetDate, spanFromParam, spanLabel, spanPhrase, spanToParam } from '@/lib/postedSpan';
import { parseSearchQuery } from '@/server/util/searchQuery';
import { pinPath } from '@/lib/seo';
import type { MapPinJson, PinJson } from '@/lib/types';
import { joinSearchQuery, splitSearchQuery } from '@/server/util/searchQuery';
import { pinMarkerLabels, refineQuery } from '@/lib/searchTerms';
import { useT } from '@/lib/client/i18n';
import { DEFAULT_LOCALE, INTL_LOCALES, isRtl, splitLocale } from '@/lib/i18n/config';
import { categoryLabel } from '@/lib/i18n/labels';
import type { Translator } from '@/lib/i18n/translate';
import type { ListingJson } from '@/lib/listings';

// The categories a query picks: its tag: terms (and old category: ones) that
// name one. They are what the markers are shown and hidden by.
function queryCategories(query?: string) {
  return [...new Set(parseSearchQuery(query).tags.filter(isCategory).map(canonicalCategory))];
}

// Center of the contiguous US, so an empty or loading map has a sensible view.
const DEFAULT_CENTER: [number, number] = [39.8283, -98.5795];
const DEFAULT_ZOOM = 4;
// Opening on the viewer's own place: their region, with the pins around it.
const HOME_ZOOM = 6;

function locationMarker(map: L.Map, point: L.LatLngTuple, label: string) {
  const at: L.LatLngTuple = [point[0], point[1] + 360 * nearestOffset(point[1], map.getCenter().lng)];
  return L.marker(at, {
    pane: 'currentLocation',
    title: label,
    alt: label,
    icon: L.divIcon({
      className: 'scale-100',
      html: '<span class="block size-4 rounded-full border-[3px] border-white bg-blue-500 shadow-[0_0_0_6px_rgba(59,130,246,0.2)]"></span>',
      iconSize: [16, 16],
      iconAnchor: [8, 8],
    }),
  }).bindTooltip(label, { direction: 'top' }).addTo(map);
}

// A track that crosses the antimeridian jumps from +179 to -179; each point is
// moved a whole turn so it lies within 180 degrees of the one before, and the
// line runs on past the edge instead of back across the map.
function unwrapLongitudes(points: [number, number][]): [number, number][] {
  let shift = 0;
  return points.map(([lat, lng], i) => {
    if (i > 0) {
      const prev = points[i - 1][1] + shift;
      while (lng + shift - prev > 180) shift -= 360;
      while (lng + shift - prev < -180) shift += 360;
    }
    return [lat, lng + shift];
  });
}

type ResultView = { bounds: L.LatLngBounds | null; fitting: boolean };

function fitResultView(map: L.Map, view: ResultView) {
  if (!view.bounds || !map.getContainer().clientWidth || !map.getContainer().clientHeight) return;
  const zoomSnap = map.options.zoomSnap;
  view.fitting = true;
  try {
    // Leaflet caches its size; navigation and pane resizing can change it.
    map.invalidateSize({ pan: false });
    map.options.zoomSnap = 0.1;
    map.fitBounds(view.bounds, {
      paddingTopLeft: [36, 48],
      paddingBottomRight: [window.matchMedia(WIDE).matches ? 340 : 36, 64],
      maxZoom: 16,
      animate: false,
    });
  } finally {
    map.options.zoomSnap = zoomSnap;
    view.fitting = false;
  }
}
// A year either side of now: every pin ever posted on one map does not scale.
const DEFAULT_SPAN = '1y';

// The line from the viewer to the focused pin (from=me). Rose, as on a pin's
// own map: a line the app drew rather than a relation between two pins.
const FROM_COLOR = '#e11d48';

const PIN_PATH = '<path fill="currentColor" stroke="rgba(0,0,0,.35)" d="M12 0C5.373 0 0 5.373 0 12c0 9 12 24 12 24s12-15 12-24C24 5.373 18.627 0 12 0z"/>';
const PIN_SVG = `<svg viewBox="0 0 24 36" xmlns="http://www.w3.org/2000/svg" width="24" height="36">${PIN_PATH}<circle cx="12" cy="12" r="5" fill="#fff"/></svg>`;

// A pin with a label (pin:5711=1 in the search) shows it in the marker's
// white disc, larger and darker than the plain disc's dot.
function labelledPinSvg(label: string) {
  const size = label.length > 2 ? 8 : label.length > 1 ? 10 : 12;
  const text = label.replace(/[&<>]/g, '');
  return `<svg viewBox="0 0 24 36" xmlns="http://www.w3.org/2000/svg" width="24" height="36">${PIN_PATH}<circle cx="12" cy="12" r="9" fill="#fff"/><text x="12" y="12" text-anchor="middle" dominant-baseline="central" font-family="system-ui,sans-serif" font-weight="700" font-size="${size}" fill="#111">${text}</text></svg>`;
}

// scale-100: Leaflet makes a marker role=button, and the press shrink every
// button gets (globals.css) would scale it about the pane's corner, sliding
// it out from under the pointer between mousedown and mouseup, so no click.
function pinIcon(isPast: boolean, label?: string) {
  return L.divIcon({
    className: `scale-100 ${isPast ? 'text-past' : 'text-future'}`,
    html: label ? labelledPinSvg(label) : PIN_SVG,
    iconSize: [24, 36],
    iconAnchor: [12, 36],
  });
}

function localStart(pin: MapPinJson) {
  const d = new Date(pin.utcStartDateTime);
  return pin.allDay ? new Date(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate()) : d;
}

// No picks shows every pin; several show pins in any of them.
const inCategories = (categories: string[], picks: string[]) => !picks.length || categories.some((c) => picks.includes(c));

const STAT_DOT_CLASS: Record<string, string> = {
  pins: 'bg-sky-400',
  cost: 'bg-emerald-400',
  mw: 'bg-amber-400',
  mwGen: 'bg-emerald-400',
  mwUse: 'bg-amber-400',
  mwStore: 'bg-cyan-400',
  water: 'bg-sky-400',
  chips: 'bg-violet-400',
  acres: 'bg-teal-400',
  sqft: 'bg-indigo-400',
  generators: 'bg-orange-400',
  market: 'bg-fuchsia-400',
  episodes: 'bg-sky-400',
  rating: 'bg-amber-400',
  tickets: 'bg-emerald-400',
};

const DC_DETAIL_KEYS = new Set(['water', 'chips', 'acres', 'sqft', 'generators']);

// The count and totals of the markers a category pick leaves showing (the
// focused pin always shows). Clicking the HUD toggles between the compact
// 1-row strip and the larger 2-column telemetry grid.
function StatsStrip({ label, stats, t }: { label: string; stats: MapStat[]; t: ReturnType<typeof useT> }) {
  const inDrawer = useInDrawerPanel();
  const ref = useRef<HTMLDListElement>(null);
  const [expanded, setExpanded] = useState(false);
  // Squeezed strips swap the median label for its symbol rather than clip it.
  const [compact, setCompact] = useState(false);
  // eslint-disable-next-line react-hooks/set-state-in-effect -- reads browser-only state after mount (keeps SSR and hydration identical)
  useLayoutEffect(() => { setCompact(false); }, [stats, expanded]);
  useLayoutEffect(() => {
    const el = ref.current;
    if (el && !expanded && !compact && el.scrollWidth > el.clientWidth) setCompact(true);
  }, [stats, expanded, compact]);
  useEffect(() => {
    const el = ref.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    let width = el.clientWidth;
    const ro = new ResizeObserver(() => { if (el.clientWidth !== width) { width = el.clientWidth; setCompact(false); } });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const cleanLabel = (raw: string) => raw.replace(/\s*[:：]\s*$/, '');
  const canToggle = stats.length > 1;
  const primaryStats = stats.filter((s) => !DC_DETAIL_KEYS.has(s.key)).slice(0, 4);
  const rowStats = primaryStats.length > 1 ? primaryStats : stats.slice(0, 3);
  const toggle = canToggle ? () => setExpanded((prev) => !prev) : undefined;
  const onKeyDown = canToggle
    ? (e: React.KeyboardEvent) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          setExpanded((prev) => !prev);
        }
      }
    : undefined;

  if (expanded) {
    return (
      <dl
        ref={ref}
        aria-label={label}
        role={canToggle ? 'button' : undefined}
        tabIndex={canToggle ? 0 : undefined}
        aria-expanded={canToggle ? true : undefined}
        onClick={toggle}
        onKeyDown={onKeyDown}
        className={`${inDrawer ? 'px-3 ' : 'floating rounded-2xl border border-line/80 bg-panel/95 p-2 shadow-lg backdrop-blur-md '}mt-2 grid w-full grid-cols-2 gap-1.5 text-xs ${canToggle ? 'cursor-pointer select-none' : ''}`}
      >
        {stats.map((stat, idx) => {
          const isOddLast = stats.length % 2 === 1 && idx === stats.length - 1;
          const dot = STAT_DOT_CLASS[stat.key] ?? 'bg-subtle';
          return (
            <div
              key={stat.key}
              className={`flex flex-col justify-between rounded-xl bg-raised/70 px-2.5 py-1.5 ring-1 ring-line/60 ring-inset transition-colors hover:bg-raised ${isOddLast ? 'col-span-2' : ''}`}
            >
              <dt className="flex items-center gap-1.5 text-[10px] font-semibold tracking-wide text-subtle uppercase">
                <span className={`size-1.5 shrink-0 rounded-full ${dot}`} aria-hidden />
                <span className="truncate">{cleanLabel(t(`map.${stat.labelKey}`))}</span>
              </dt>
              <dd className={`mt-0.5 text-sm leading-tight font-bold tracking-tight tabular-nums ${stat.tone}`} title={stat.key !== 'pins' && stat.have > 0 ? `${stat.have} pins` : undefined}>
                {stat.value}
              </dd>
            </div>
          );
        })}
      </dl>
    );
  }

  return (
    <dl
      ref={ref}
      aria-label={label}
      role={canToggle ? 'button' : undefined}
      tabIndex={canToggle ? 0 : undefined}
      aria-expanded={canToggle ? false : undefined}
      onClick={toggle}
      onKeyDown={onKeyDown}
      className={`${inDrawer ? 'px-3 ' : `floating rounded-lg ${compact ? 'px-2 py-1.5' : 'px-3 py-1.5'} `}mt-2 flex w-full flex-nowrap items-baseline justify-between ${compact ? 'gap-x-1 text-[11px]' : 'gap-x-1.5 text-xs'} overflow-hidden whitespace-nowrap ${canToggle ? 'cursor-pointer select-none hover:bg-raised/80' : ''}`}
    >
      {rowStats.map((stat) => (
        <div key={stat.key} className="flex gap-0.5">
          <dt className="text-muted" title={compact && stat.labelKey === 'statMedianCost' ? t(`map.${stat.labelKey}`) : undefined}>
            {compact && stat.labelKey === 'statMedianCost' ? 'x̃:' : t(`map.${stat.labelKey}`)}
          </dt>
          <dd className={`font-semibold tabular-nums ${stat.tone}`}>{stat.value}</dd>
        </div>
      ))}
    </dl>
  );
}

function publishMapStats(entries: MapEntry[], picks: string[], setCount: (n: number) => void, setStats: (stats: MapStat[]) => void, numberLocale: string) {
  const shown = entries.filter((e) => e.focus || inCategories(e.categories, picks)).map((e) => e.pin);
  setCount(shown.length);
  setStats(mapStats(shown, numberLocale));
}

const escapeHtml = (text: string) => text.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

const POPUP_WIDTH = 200;
// Where the map has room for the controls beside the pins (xl).
const WIDE = '(width >= 80rem)';

// A pin's popup: its picture (an image's thumb or a video's still) edge to
// edge over its title and address. Its content is built on open, so the map
// does not fetch every pin's picture up front. A standalone popup ignores the
// icon's popupAnchor: offset is Leaflet's default [0, 7] plus the 32px up to
// the pin's head.
function pinPopup(pin: MapPinJson, t: Translator, options: L.PopupOptions = {}) {
  return L.popup({
    autoPan: false,
    closeButton: false,
    offset: [0, -25],
    className: 'pin-popup',
    minWidth: POPUP_WIDTH,
    maxWidth: POPUP_WIDTH,
    ...options,
  })
    .setLatLng([pin.latitude!, pin.longitude!])
    .setContent(() => popupContent(pin, t));
}

// Opens a pin's popup to stay, replacing the last one that did: a marker
// clicked or the focused pin. autoClose off: hovering
// other pins opens their popups beside it. The map's closePopupOnClick still
// closes it on a click elsewhere (a marker's click does not reach the map).
function stickPopup(
  map: L.Map,
  stickyRef: { current: { popup: L.Popup; pinId: number } | null },
  pin: MapPinJson,
  at: L.LatLng,
  t: Translator,
) {
  if (stickyRef.current?.pinId === pin.id && map.hasLayer(stickyRef.current.popup)) return;
  const sticky = pinPopup(pin, t, { autoClose: false }).setLatLng(at);
  sticky.on('remove', () => {
    if (stickyRef.current?.popup !== sticky) return;
    stickyRef.current = null;
  });
  stickyRef.current?.popup.close();
  stickyRef.current = { popup: sticky, pinId: pin.id };
  sticky.openOn(map);
}

// A pin's popup picture, best source first: the video's still when there is
// one, as the pin's media frame shows it first, then an image's original for
// a build whose thumbs are gone.
function pictureSources(pin: MapPinJson) {
  const medium = pin.media?.find((m) => String(m.type) === '3') ?? pin.media?.[0];
  const original = medium && String(medium.type) === '1' ? blobUrl(medium.originalUrl) : undefined;
  return [blobUrl(medium?.thumbName), original].filter((src): src is string => !!src);
}

// A thumb that fails to load (a local production build points at deleted
// blobs) falls through its sources, then calls gone() with none left.
function pictureImg(sources: string[], className: string, gone: () => void) {
  const img = document.createElement('img');
  img.alt = '';
  img.referrerPolicy = 'no-referrer';
  img.className = className;
  img.onerror = () => {
    sources.shift();
    if (sources.length) img.src = sources[0];
    else gone();
  };
  img.src = sources[0];
  return img;
}

// "09/14/2026 - 03/01/2028": when the pin starts and, if it has an end, when
// it ends. An all-day pin's stored end is exclusive (the day after its last
// day), and its days are UTC days.
function popupDates(pin: MapPinJson): string {
  if (!pin.utcStartDateTime) return '';
  const { locale } = splitLocale(window.location.pathname);
  const zone = pin.allDay ? 'UTC' : Intl.DateTimeFormat().resolvedOptions().timeZone;
  const day = (instant: number) => formatDayKey(dayKeyIn(instant, zone), locale ?? DEFAULT_LOCALE);
  const start = new Date(pin.utcStartDateTime).getTime();
  const rawEnd = pin.utcEndDateTime ? new Date(pin.utcEndDateTime).getTime() : null;
  const end = rawEnd == null ? null : pin.allDay ? rawEnd - 86_400_000 : rawEnd;
  const first = day(start);
  const last = end != null && end > start ? day(end) : null;
  return last && last !== first ? `${first} - ${last}` : first;
}

function popupContent(pin: MapPinJson, t: Translator) {
  const content = document.createElement('div');
  const href = localizeHere(pin.restaurantHref ?? pinPath(pin));
  const dates = popupDates(pin);
  // The price sits on the right of the date's row (alone, it still hugs the right).
  const price = pin.price
    ? `<span class="ml-auto font-medium tabular-nums ${pin.price < 0 ? 'text-danger' : 'text-success'}">${escapeHtml(money(pin.price, pin.priceCurrency))}</span>`
    : pin.restaurantPriceRange && /^[$]{1,4}$/.test(pin.restaurantPriceRange)
      ? `<span class="ml-auto font-medium tracking-wide text-success">${escapeHtml(pin.restaurantPriceRange)}</span>`
      : '';
  content.innerHTML =
    `<div class="px-2.5 pt-1.5 pb-2"><a href="${escapeHtml(href)}" class="line-clamp-2 font-semibold">${escapeHtml(pin.title)}</a>` +
    `${pin.specialLabel ? `<div class="mt-1 text-subtle">${escapeHtml(pin.specialLabel)}</div>` : ''}` +
    `${dates || price ? `<div class="mt-1 flex items-baseline justify-between gap-2">${dates ? `<span class="text-subtle">${pin.buildStatus ? `${escapeHtml(t(pin.buildStatus === 'Withdrawn' ? 'map.withdrawn' : 'map.groundbreak'))} ` : ''}${escapeHtml(dates)}</span>` : ''}${price}</div>` : ''}</div>`;
  const sources = pictureSources(pin);
  if (!sources.length) return content;

  const link = document.createElement('a');
  link.href = href;
  link.className = 'block';
  link.append(pictureImg(sources, 'block aspect-video w-full object-cover', () => link.remove()));
  content.prepend(link);
  return content;
}

// A marketplace listing's marker: its price on a pill, over the spot rather
// than a pin's teardrop, so the two layers never read as one. Leaflet places
// a zero-sized icon at the spot and the pill hangs above it.
function listingIcon(listing: ListingJson, t: Translator) {
  const price = priceLine(t, listing) || listingTitle(t, listing);
  return L.divIcon({
    className: 'scale-100',
    html: `<div class="absolute bottom-1 left-0 max-w-40 -translate-x-1/2 cursor-pointer truncate rounded-full bg-panel px-2 py-0.5 text-xs font-semibold text-ink shadow-md ring-1 ring-line hover:bg-accent hover:text-white ${
      listing.status === 'pending' ? 'opacity-60' : ''
    }">${escapeHtml(price)}</div>`,
    iconSize: [0, 0],
    iconAnchor: [0, 0],
  });
}

// A listing's popup: its cover edge to edge over its price, title and place,
// as a button that opens the listing itself.
function listingPopupContent(listing: ListingJson, t: Translator, open: () => void) {
  const content = document.createElement('button');
  content.type = 'button';
  content.className = 'block w-full cursor-pointer text-left';
  content.onclick = open;
  const text = document.createElement('div');
  text.className = 'px-2.5 pt-1.5 pb-2';
  const place = listing.location?.name;
  text.innerHTML =
    `<div class="font-semibold">${escapeHtml(priceLine(t, listing))}</div>` +
    `<div class="line-clamp-2 text-link">${escapeHtml(listingTitle(t, listing))}</div>` +
    `${place ? `<div class="truncate text-subtle">${escapeHtml(place)}</div>` : ''}`;
  content.append(text);
  const photo = listing.photos[0];
  if (photo) content.prepend(pictureImg([mediaUrl(photo)], 'block aspect-video w-full object-cover', () => {}));
  return content;
}

// A plotted pin. Leaflet repeats the world sideways but not its markers, so a
// pin gets a marker (a copy) on each copy of the world in view: offset k sits
// at its longitude + 360k. Copies are made as the view reaches them and taken
// off as they leave it.
// A listing's marker is kept the same way, with only its place for a pin.
type Spot = Pick<MapPinJson, 'latitude' | 'longitude'>;
type MapEntry<P extends Spot = MapPinJson> = { pin: P; categories: string[]; focus: boolean; copies: Map<number, L.Marker>; make: (offset: number) => L.Marker };

// The world copy of a longitude nearest another: where a pin is closest to the view.
const nearestOffset = (lng: number, toLng: number) => Math.round((toLng - lng) / 360);

// Which copies of each shown pin the view (padded, so a pin at the edge does
// not pop in late) holds; a pin with none in view keeps no marker at all.
function syncCopies(map: L.Map, layer: L.LayerGroup, entries: MapEntry<Spot>[], picks: string[]) {
  const bounds = map.getBounds().pad(0.25);
  const [south, north] = [bounds.getSouth(), bounds.getNorth()];
  const [west, east] = [bounds.getWest(), bounds.getEast()];
  for (const entry of entries) {
    const { latitude: lat, longitude: lng } = entry.pin;
    const wanted = new Set<number>();
    if ((entry.focus || inCategories(entry.categories, picks)) && lat! >= south && lat! <= north) {
      for (let k = Math.ceil((west - lng!) / 360); k <= Math.floor((east - lng!) / 360); k++) wanted.add(k);
    }
    for (const [k, marker] of entry.copies) {
      if (wanted.has(k)) continue;
      layer.removeLayer(marker);
      entry.copies.delete(k);
    }
    for (const k of wanted) {
      if (!entry.copies.has(k)) entry.copies.set(k, entry.make(k).addTo(layer));
    }
  }
}

// Whether this document was loaded on the map, rather than reaching it by a
// client-side navigation from another page of the app.
function loadedAsMap() {
  const entry = performance.getEntriesByType('navigation')[0];
  return !entry || splitLocale(new URL(entry.name).pathname).path.startsWith('/map');
}

// Every pin with a location between the past and future windows around now,
// optionally narrowed to those posted recently (as the timeline's filter).
// The navbar search works here as on the timeline: /map?q=...&f=watch shows
// the search's pins, and category picks are tag: terms naming a category.
// /map?pin=<id> (a pin page's "To map") centers on that pin, shows it
// whatever the filters, and keeps its popup open until the map is clicked.
// sliderTyping: whether the filter sliders offer a typed box (the admin setting).
export default function PinsMap({ sliderTyping = false, ads = false }: { sliderTyping?: boolean; ads?: boolean }) {
  const router = useRouter();
  const t = useT();
  const numberLocale = INTL_LOCALES[t.locale] ?? 'en-US';
  const rtl = isRtl(t.locale);
  const params = useSearchParams();
  const query = params.get('q') || '';
  const restaurantLayer = params.get('show') === 'restaurants';
  const specials = params.get('specials');
  const requestedBounds = params.get('bounds');
  const returnParam = params.get('returnTo') ?? '';
  // Only the restaurants' specials view and a pin page (a thread's map) are
  // places the map's back button may return to.
  const returnTo = /^\/restaurants(?:\/[a-z0-9-]+)?#available-now$|^\/pin\/\d+(?:\/[^/?#\s]+)?$/.test(returnParam) ? returnParam : undefined;
  // Layer switches keep the viewport; links to a guide can still fit results.
  const preserveView = params.get('fit') === 'view';
  const fitResults = !preserveView && (restaurantLayer || params.get('fit') === 'results'
    || splitSearchQuery(query).some((part) => part.kind === 'term' && part.field === 'pin' && !part.negated));
  const focusId = Number(params.get('pin')) || undefined;
  // ?at=<pinId>: the numbered pin the map opens on (a thread's "To map" link),
  // as the stepper's current stop.
  const atId = Number(params.get('at')) || undefined;
  // From a pin's distance, clicked: draw what it measured. The viewer's place
  // is the browser's to work out, so the URL only asks for it.
  const fromMe = params.get('from') === 'me';
  const watched = params.get('f')?.toLowerCase() === 'watch';
  const categories = queryCategories(query);
  const categoryKey = categories.map((c) => c.toLowerCase()).join('|');
  // The query less its category terms decides which pins to fetch; categories
  // only show and hide markers, so picking one needs no refetch.
  const isCategoryTerm = (part: ReturnType<typeof splitSearchQuery>[number]) => part.kind === 'term' && (part.field === 'category' || part.field === 'tag') && isCategory(part.value);
  const fetchQuery = joinSearchQuery(splitSearchQuery(query).filter((part) => !isCategoryTerm(part)));
  const canvasRef = useRef<HTMLDivElement>(null);
  const mapRef = useRef<L.Map | null>(null);
  const locationPointRef = useRef<L.LatLngTuple | null>(null);
  const locationMarkerRef = useRef<L.Marker | null>(null);
  const [locating, setLocating] = useState(false);
  const [locationError, setLocationError] = useState<string | null>(null);
  const layerRef = useRef<L.LayerGroup | null>(null);
  // Every marker in the time window with its pin's category; the category
  // filter only shows and hides these, so a pick needs no refetch.
  const markersRef = useRef<MapEntry[]>([]);
  const categoriesRef = useRef<string[]>([]);
  // The popup open until a click elsewhere (a clicked or the focused pin's),
  // and which pin was last centered on: a refetch (a slider moved) re-adds the
  // marker but neither recenters nor reopens a popup the viewer already closed.
  const stickyRef = useRef<{ popup: L.Popup; pinId: number } | null>(null);
  const focusedRef = useRef<number | undefined>(undefined);
  const fittedQueryRef = useRef<string | undefined>(undefined);
  const resultViewRef = useRef<ResultView>({ bounds: null, fitting: false });
  // Back from logging in on the view the reader left: a focused pin still
  // gets its popup, but no longer moves the map.
  const keepViewRef = useRef(false);
  // The focused pin, once plotted, for the back button's link.
  const [focusPin, setFocusPin] = useState<MapPinJson | null>(null);
  const [past, setPast] = useState(() => spanFromParam(params.get('past'), DEFAULT_SPAN));
  const [future, setFuture] = useState(() => spanFromParam(params.get('future'), DEFAULT_SPAN));
  const [postedWithin, setPostedWithin] = useState(() => spanFromParam(params.get('posted'), DEFAULT_POSTED_WITHIN));
  useQueryState({
    past: spanToParam(past, DEFAULT_SPAN),
    future: spanToParam(future, DEFAULT_SPAN),
    posted: spanToParam(postedWithin, DEFAULT_POSTED_WITHIN),
  });
  const fromLayerRef = useRef<L.LayerGroup | null>(null);
  const [status, setStatus] = useState<'loading' | 'ready' | 'error'>('loading');
  const [count, setCount] = useState(0);
  // The labelled pins (pin:5711=1,...) in label order, for the stepper that
  // walks the map from one to the next; step is the one the map last went to.
  const [step, setStep] = useState<number | null>(null);
  const [labelledStops, setLabelledStops] = useState<{ pin: MapPinJson; label: string }[]>([]);
  // The fetch effect supplies its fresh stops. Capturing labelledStops here
  // would refetch the map every time that effect updated the list.
  const walkTo = useCallback((index: number, stops: typeof labelledStops) => {
    const map = mapRef.current;
    const stop = stops[index];
    if (!map || !stop || stop.pin.latitude == null || stop.pin.longitude == null) return;
    setStep(index);
    const at = L.latLng(stop.pin.latitude, stop.pin.longitude + 360 * nearestOffset(stop.pin.longitude, map.getCenter().lng));
    map.flyTo(at, Math.max(map.getZoom(), 8));
    stickPopup(map, stickyRef, stop.pin, at, t);
  }, [t]);
  // What the plotted, category-visible pins add up to: dollars of cost (only
  // USD ones - there is no FX anywhere, so currencies never mix) and the
  // megawatts their titles state.
  const [stats, setStats] = useState<MapStat[]>([]);
  // What the map plots: the pins, or the marketplace listings that say
  // where they are (?show=market). Only one layer at a time. The tags and
  // posted-within filters carry over from one to the other (a listing by its
  // pin's tags and when it was posted); the time span is a pin's alone, as a
  // listing has no date it happens on.
  // Read from the URL on every render, not kept as state: the map stays
  // mounted while hidden (React Activity), so a pin's "Marketplace map" link
  // lands on the map already open, and only the URL says which layer it wants.
  const market = params.get('show') === 'market';
  // ?listings=<pinId>: the older spelling of a pin's "Marketplace map" link,
  // which now puts pin:<id> in the query (below, and so in the search box).
  const listingPin = Number(params.get('listings')) || undefined;
  // ?listing=<id> (a listing with no pin, linked from its chat or the
  // seller's Listings page): centred on it with its view open. From the URL
  // as the layer is, for a link that lands on the map already mounted.
  const openListing = Number(params.get('listing')) || undefined;
  // The query's tag and pin terms: all of it that says anything about a
  // listing. A pin: term (a pin's "Marketplace map") keeps to that pin's
  // listings, with the map fitted to them.
  const marketParts = splitSearchQuery(query).filter((part) => part.kind === 'term' && (part.field === 'tag' || part.field === 'category' || part.field === 'pin'));
  const marketQuery = joinSearchQuery(marketParts);
  const marketByPin = marketParts.some((part) => part.kind === 'term' && part.field === 'pin' && !part.negated);
  const marketLayerRef = useRef<L.LayerGroup | null>(null);
  const marketEntriesRef = useRef<MapEntry<Spot>[]>([]);
  // What the last fetch of listings found, for which layer (marketKey): any
  // other layer asked for since is still loading.
  const marketKey = market ? `market|${marketQuery}|${postedWithin ?? ''}` : null;
  const [marketResult, setMarketResult] = useState<{ key: string; count: number; error: boolean } | null>(null);
  const marketStatus = marketResult?.key !== marketKey ? 'loading' : marketResult.error ? 'error' : 'ready';
  const marketCount = marketResult?.count ?? 0;
  const [viewingListing, setViewingListing] = useState<ListingJson | null>(null);

  useEffect(() => {
    const spot = peekMapSpot();
    const map = L.map(canvasRef.current!, { ...(spot ? { center: [spot.lat, spot.lng], zoom: spot.zoom } : { center: DEFAULT_CENTER, zoom: DEFAULT_ZOOM }), zoomControl: false });
    map.attributionControl.setPrefix(MAP_ATTRIBUTION_PREFIX);
    // The zoom buttons sit in the reading edge's top corner, clear of the
    // controls in the other.
    L.control.zoom({ position: rtl ? 'topright' : 'topleft' }).addTo(map);
    keepViewRef.current = !!spot;
    // Cleared once this map keeps it (see peekMapSpot).
    const cleared = spot ? setTimeout(clearSpot) : undefined;
    // Saved as the reader leaves to log in (AuthLink).
    const stopViewSource = setMapViewSource(() => ({ lat: map.getCenter().lat, lng: map.getCenter().lng, zoom: map.getZoom() }));
    L.tileLayer(TILE_URL, { maxZoom: 19, attribution: TILE_ATTRIBUTION }).addTo(map);
    mapRef.current = map;
    map.createPane('currentLocation').style.zIndex = '625';
    if (locationPointRef.current) locationMarkerRef.current = locationMarker(map, locationPointRef.current, t('map.yourPlace'));
    const layer = L.layerGroup().addTo(map);
    layerRef.current = layer;
    // Under the markers, so a line never hides a pin.
    map.createPane('web').style.zIndex = '350';
    fromLayerRef.current = L.layerGroup().addTo(map);
    // On the map only while the Marketplace is shown (the effect below).
    const marketLayer = L.layerGroup();
    marketLayerRef.current = marketLayer;
    marketEntriesRef.current = [];
    // Moving sideways reaches other copies of the world: their pins come in, and
    // the ones scrolled off go.
    map.on('moveend', () => {
      syncCopies(map, layer, markersRef.current, categoriesRef.current);
      syncCopies(map, marketLayer, marketEntriesRef.current, []);
      const point = locationPointRef.current;
      if (point) locationMarkerRef.current?.setLatLng([point[0], point[1] + 360 * nearestOffset(point[1], map.getCenter().lng)]);
    });
    // Cache Components keeps a left page mounted and reruns its effects when
    // it is shown again (back to the pin, "To map" again): the new map
    // has not centered on anything or opened a popup yet.
    focusedRef.current = undefined;
    fittedQueryRef.current = undefined;
    const resultView = resultViewRef.current;
    resultView.bounds = null;
    // Keep the automatic fit through layout changes until the reader moves
    // the map themselves. A ResizeObserver also handles split-pane resizing.
    map.on('dragstart zoomstart', () => {
      if (!resultView.fitting) resultView.bounds = null;
    });
    const sizeObserver = new ResizeObserver(() => {
      if (mapRef.current !== map) return;
      if (resultView.bounds) fitResultView(map, resultView);
      else map.invalidateSize({ pan: false });
    });
    sizeObserver.observe(canvasRef.current!);
    stickyRef.current = null;
    // A map with nothing better to show opens where the viewer is: their
    // granted position, or the default location on their account. Not the
    // time zone's city, which is a guess too coarse to move a map for; and
    // only while the map is still on the default view - no saved spot, no
    // pin being shown, not yet moved by the reader.
    let unmounted = false;
    void viewerPlace().then((place) => {
      if (unmounted || !place || mapRef.current !== map) return;
      // Only a device reading marks the viewer's current location. Saved
      // account places and time-zone cities are not current positions.
      if (place.source === 'device' && !locationPointRef.current) {
        locationPointRef.current = [place.latitude, place.longitude];
        locationMarkerRef.current = locationMarker(map, locationPointRef.current, t('map.yourPlace'));
      }
      if (keepViewRef.current || resultViewRef.current.bounds || place.source === 'timeZone' || focusedRef.current !== undefined) return;
      const center = map.getCenter();
      if (map.getZoom() !== DEFAULT_ZOOM || center.lat !== DEFAULT_CENTER[0] || center.lng !== DEFAULT_CENTER[1]) return;
      map.setView([place.latitude, place.longitude], HOME_ZOOM);
    });
    return () => {
      unmounted = true;
      clearTimeout(cleared);
      stopViewSource();
      sizeObserver.disconnect();
      map.remove();
      mapRef.current = null;
      locationMarkerRef.current = null;
      layerRef.current = null;
      fromLayerRef.current = null;
      marketLayerRef.current = null;
    };
  }, [rtl, t]);

  // Guide links carry their restaurants' bounds, so even a restored map opens
  // on that area immediately, before the marker request finishes.
  useEffect(() => {
    const map = mapRef.current;
    if (!map || !fitResults || !requestedBounds) return;
    const values = requestedBounds.split(',').map(Number);
    if (values.length !== 4 || !values.every(Number.isFinite)) return;
    const [south, west, north, east] = values;
    if (south < -90 || north > 90 || west < -180 || east > 180 || south > north || west > east) return;
    resultViewRef.current.bounds = L.latLngBounds([south, west], [north, east]);
    fitResultView(map, resultViewRef.current);
  }, [requestedBounds, fitResults, rtl, t]);

  // The Marketplace shown: the pins' layers come off the map and the
  // listings' go on, fetched afresh each time it is picked.
  useEffect(() => {
    const map = mapRef.current;
    const marketLayer = marketLayerRef.current;
    if (!map || !marketLayer) return;
    map.closePopup();
    for (const pinLayer of [layerRef.current]) {
      if (!pinLayer) continue;
      if (market) map.removeLayer(pinLayer);
      else map.addLayer(pinLayer);
    }
    marketLayer.clearLayers();
    marketEntriesRef.current = [];
    if (!market) {
      map.removeLayer(marketLayer);
      return;
    }
    marketLayer.addTo(map);
    let cancelled = false;
    const key = `market|${marketQuery}|${postedWithin ?? ''}`;
    const searchParams = new URLSearchParams();
    if (marketQuery) searchParams.set('q', marketQuery);
    if (postedWithin) searchParams.set('created_within', postedWithin);
    fetch(withPageLang(`/api/listings/map${searchParams.size ? `?${searchParams.toString()}` : ''}`))
      .then((res) => {
        if (!res.ok) throw new Error(res.statusText);
        return res.json() as Promise<{ listings: ListingJson[] }>;
      })
      .then(({ listings }) => {
        if (cancelled) return;
        for (const listing of listings) {
          if (!listing.location) continue;
          const { latitude, longitude } = listing.location;
          const icon = listingIcon(listing, t);
          const open = () => {
            map.closePopup();
            setViewingListing(listing);
          };
          const make = (offset: number) => {
            const marker = L.marker([latitude, longitude + 360 * offset], { icon, title: listingTitle(t, listing) });
            // Opens on hover and stays while the pointer moves onto it, as a pin's does.
            const popup = L.popup({ autoPan: false, closeButton: false, offset: [0, -24], className: 'pin-popup', minWidth: POPUP_WIDTH, maxWidth: POPUP_WIDTH })
              .setLatLng(marker.getLatLng())
              .setContent(() => listingPopupContent(listing, t, open));
            let closeTimer: ReturnType<typeof setTimeout> | undefined;
            const closeSoon = () => {
              clearTimeout(closeTimer);
              closeTimer = setTimeout(() => {
                if (!cancelled) map.closePopup(popup);
              }, 200);
            };
            const show = () => {
              clearTimeout(closeTimer);
              map.openPopup(popup);
              const el = popup.getElement()!;
              el.onmouseenter = () => clearTimeout(closeTimer);
              el.onmouseleave = closeSoon;
            };
            marker.on({ mouseover: show, mouseout: closeSoon, click: open });
            return marker;
          };
          marketEntriesRef.current.push({ pin: { latitude, longitude }, categories: [], focus: false, copies: new Map(), make });
        }
        if (!preserveView && marketByPin && marketEntriesRef.current.length) {
          const bounds = L.latLngBounds(marketEntriesRef.current.map((e) => [e.pin.latitude!, e.pin.longitude!]));
          map.fitBounds(bounds, { padding: [80, 80], maxZoom: 11 });
        }
        syncCopies(map, marketLayer, marketEntriesRef.current, []);
        setMarketResult({ key, count: marketEntriesRef.current.length, error: false });
      })
      .catch(() => {
        if (!cancelled) setMarketResult({ key, count: 0, error: true });
      });
    return () => {
      cancelled = true;
    };
  }, [market, marketByPin, marketQuery, postedWithin, preserveView, t]);

  // An older ?listings=<pinId> link: its filter moved into the query as a
  // pin: term, where the search box shows it.
  useEffect(() => {
    if (!listingPin) return;
    const next = new URLSearchParams(window.location.search);
    next.delete('listings');
    next.set('q', refineQuery(next.get('q') ?? '', 'pin', String(listingPin)));
    router.replace(`/map?${next.toString()}`);
  }, [listingPin, router]);

  // Fetched on its own, so one off the map (sold, say) still opens.
  useEffect(() => {
    if (!openListing) return;
    let cancelled = false;
    api
      .get<{ listing: ListingJson }>(`/api/listings/${openListing}`)
      .then(({ listing }) => {
        if (cancelled) return;
        if (listing.location && !preserveView) mapRef.current?.setView([listing.location.latitude, listing.location.longitude], 13);
        setViewingListing(listing);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [openListing, preserveView]);

  useEffect(() => {
    let cancelled = false;
    const map = mapRef.current;
    const layer = layerRef.current;
    if (!map || !layer) return;
    map.closePopup();
    layer.clearLayers();
    markersRef.current = [];
    setStatus('loading');
    setCount(0);
    setStats([]);

    const now = new Date();
    // Bucket map window boundaries to the UTC hour so /api/pins/map URLs are
    // shared across visitors and cacheable at Cloudflare's edge (1.7 MiB each).
    const boundaryNow = new Date(Math.floor(now.getTime() / 3_600_000) * 3_600_000);
    const pastBoundary = past ? offsetDate(boundaryNow, past, -1) : null;
    const futureBoundary = future ? offsetDate(boundaryNow, future, 1) : null;
    const seen = new Set<number>();
    const markerLabels = pinMarkerLabels(fetchQuery);

    const stick = (pin: MapPinJson, at: L.LatLng) => stickPopup(map, stickyRef, pin, at, t);

    const plot = (pins: MapPinJson[]) => {
      for (const pin of pins) {
        if (seen.has(pin.id) || pin.latitude == null || pin.longitude == null) continue;
        const focus = pin.id === focusId;
        const start = new Date(pin.utcStartDateTime);
        if (!focus && ((pastBoundary && start < pastBoundary) || (futureBoundary && start > futureBoundary))) continue;
        seen.add(pin.id);
        const icon = pinIcon(localStart(pin) <= now, markerLabels.get(pin.id));
        const make = (offset: number) => {
          const marker = L.marker([pin.latitude!, pin.longitude! + 360 * offset], { icon, title: pin.title });
          // Opens on hover, and stays open while the pointer moves from the marker
          // onto the popup so its link can be clicked. Not bindPopup: its click
          // handler toggles, which would close a hover-opened popup (and a tap's
          // emulated mouseover). No autoPan: panning under the pointer ends the hover.
          const popup = pinPopup(pin, t).setLatLng(marker.getLatLng());
          let closeTimer: ReturnType<typeof setTimeout> | undefined;
          const open = () => {
            clearTimeout(closeTimer);
            // Already showing, and staying until a click elsewhere.
            if (stickyRef.current?.pinId === pin.id && map.hasLayer(stickyRef.current.popup)) return;
            map.openPopup(popup);
            const el = popup.getElement()!;
            el.onmouseenter = () => clearTimeout(closeTimer);
            el.onmouseleave = closeSoon;
          };
          const closeSoon = () => {
            clearTimeout(closeTimer);
            closeTimer = setTimeout(() => {
              if (!cancelled) map.closePopup(popup);
            }, 200);
          };
          const click = () => {
            clearTimeout(closeTimer);
            stick(pin, marker.getLatLng());
          };
          marker.on({ mouseover: open, mouseout: closeSoon, click });
          return marker;
        };
        markersRef.current.push({ pin, categories: (pin.categories ?? []).map((c) => c.toLowerCase()), focus, copies: new Map(), make });
        if (focus && focusedRef.current !== pin.id) {
          focusedRef.current = pin.id;
          setFocusPin(pin);
          // The pin's copy nearest the current view, so the map does not swing a world away.
          const at = L.latLng(pin.latitude, pin.longitude + 360 * nearestOffset(pin.longitude, map.getCenter().lng));
          if (!keepViewRef.current && !preserveView) map.setView(at, Math.max(map.getZoom(), 11));
          stick(pin, at);
        }
      }
      syncCopies(map, layer, markersRef.current, categoriesRef.current);
      publishMapStats(markersRef.current, categoriesRef.current, setCount, setStats, numberLocale);
    };

    // Every pin to plot, in one request: the window, the posted-within cutoff
    // and "has a place at all" are all the server's to apply. The boundaries
    // go over as resolved instants so they are the same ones plot compares
    // against. A search reaches the same endpoint through its q.
    const abort = new AbortController();
    const load = async () => {
      const searchParams = new URLSearchParams();
      if (fetchQuery) searchParams.set('q', fetchQuery);
      if (restaurantLayer) searchParams.set('show', 'restaurants');
      if (specials !== null) searchParams.set('specials', specials);
      if (watched) searchParams.set('f', 'watch');
      if (pastBoundary) searchParams.set('from', pastBoundary.toISOString());
      if (futureBoundary) searchParams.set('to', futureBoundary.toISOString());
      if (postedWithin) searchParams.set('created_within', postedWithin);
      // within:me is around the viewer, whose position only this browser knows.
      if (fetchQuery && parseSearchQuery(fetchQuery).within.includes('me:me')) {
        const here = await viewerPlace();
        if (here) searchParams.set('near', `${here.latitude},${here.longitude}`);
      }
      const res = await fetch(withPageLang(`/api/pins/map?${searchParams.toString()}`), { signal: abort.signal });
      if (!res.ok) throw new Error(res.statusText);
      const { pins } = (await res.json()) as { pins: MapPinJson[] };
      if (!cancelled) {
        plot(pins);
        // Regional guides request a view containing every result. Fit after
        // loading their coordinates, once per query, so subsequent refreshes
        // preserve the reader's pan and zoom. Leave room for map controls.
        const fitKey = `${restaurantLayer ? 'restaurants' : 'pins'}|${fetchQuery}|${specials ?? ''}`;
        if (fitResults && !focusId && fittedQueryRef.current !== fitKey) {
          const shown = markersRef.current.filter((entry) => inCategories(entry.categories, categoriesRef.current));
          if (shown.length) {
            resultViewRef.current.bounds = L.latLngBounds(shown.map(({ pin }) => [pin.latitude!, pin.longitude!]));
            fitResultView(map, resultViewRef.current);
            fittedQueryRef.current = fitKey;
          }
        }
      }
    };

    // The focused pin may fall outside the search or time window, so it is
    // fetched on its own; whichever answer plots it first wins.
    if (focusId) {
      fetch(withPageLang(`/api/pins/${focusId}`))
        .then((res) => (res.ok ? (res.json() as Promise<PinJson>) : null))
        .then((pin) => {
          if (pin && !cancelled) plot([pin]);
        })
        .catch(() => {});
    }

    (async () => {
      try {
        await load();
        if (cancelled) return;
        const labels = pinMarkerLabels(fetchQuery);
        setStep(null);
        const stops = markersRef.current
          .filter((m) => labels.has(m.pin.id))
          .map((m) => ({ pin: m.pin, label: labels.get(m.pin.id)! }))
          .sort((a, b) => a.label.localeCompare(b.label, undefined, { numeric: true }));
        setLabelledStops(stops);
        setStatus('ready');
        if (atId && !focusId) {
          const index = stops.findIndex((stop) => stop.pin.id === atId);
          if (index >= 0) walkTo(index, stops);
        }
      } catch {
        if (!cancelled) setStatus('error');
      }
    })();

    return () => {
      cancelled = true;
      abort.abort();
    };
  }, [past, future, postedWithin, fetchQuery, watched, focusId, atId, fitResults, restaurantLayer, preserveView, specials, numberLocale, t, walkTo]);

  useEffect(() => {
    const map = mapRef.current;
    const layer = layerRef.current;
    const picks = categoryKey ? categoryKey.split('|') : [];
    categoriesRef.current = picks;
    if (!map || !layer) return;
    map.closePopup();
    syncCopies(map, layer, markersRef.current, picks);
    publishMapStats(markersRef.current, picks, setCount, setStats, numberLocale);
  }, [categoryKey, numberLocale]);

  // Filtered to Disaster, the map also draws what those pins carry: storm
  // tracks and flood or wildfire extents (/api/pins/hazards), under the markers.
  const hazards = categoryKey.split('|').includes('disaster');
  useEffect(() => {
    const map = mapRef.current;
    if (!map || !hazards) return;
    const abort = new AbortController();
    const group = L.layerGroup().addTo(map);
    const now = new Date();
    const range = new URLSearchParams();
    const fromDate = past ? offsetDate(now, past, -1) : null;
    const toDate = future ? offsetDate(now, future, 1) : null;
    if (fromDate) range.set('from', fromDate.toISOString());
    if (toDate) range.set('to', toDate.toISOString());
    fetch(`/api/pins/hazards?${range.toString()}`, { signal: abort.signal })
      .then((res) => (res.ok ? (res.json() as Promise<{ shapes: { pinId: number; title: string; kind: 'track' | 'flood' | 'wildfire'; points?: [number, number][]; geometry?: unknown }[] }>) : null))
      .then((body) => {
        for (const shape of body?.shapes ?? []) {
          const layer =
            shape.kind === 'track' && shape.points
              ? L.polyline(unwrapLongitudes(shape.points), { color: '#e11d48', weight: 2.5, opacity: 0.8, interactive: false })
              : shape.geometry
                ? L.geoJSON(shape.geometry as never, { style: { color: shape.kind === 'flood' ? '#0284c7' : '#dc2626', weight: 1.5, fillOpacity: shape.kind === 'flood' ? 0.3 : 0.18 }, interactive: false })
                : null;
          layer?.addTo(group);
        }
      })
      .catch(() => {});
    return () => {
      abort.abort();
      group.remove();
    };
  }, [hazards, past, future]);

  // "1,240 km from Los Angeles" clicked on a pin: the line it measured, from
  // where the viewer's browser puts them to the pin, once that pin is plotted.
  // A great circle rather than a straight segment, so the curve on the flat
  // map is the distance the label states.
  useEffect(() => {
    const map = mapRef.current;
    const layer = fromLayerRef.current;
    if (!map || !layer) return;
    layer.clearLayers();
    if (!fromMe || focusPin?.latitude == null || focusPin.longitude == null) return;
    const pin = { latitude: focusPin.latitude, longitude: focusPin.longitude };
    let cancelled = false;
    void viewerPlace().then((place) => {
      if (cancelled || !place || !fromLayerRef.current) return;
      // The copy of the world the focused pin was centered on, which is the one
      // holding its popup, and the viewer on the copy nearest that: the line
      // then ends at the pin the map is showing and takes the short way round
      // rather than back across the whole map.
      const to = { latitude: pin.latitude, longitude: pin.longitude + 360 * nearestOffset(pin.longitude, map.getCenter().lng) };
      const from = { latitude: place.latitude, longitude: place.longitude + 360 * nearestOffset(place.longitude, to.longitude) };
      const distance = formatDistance(distanceKm(from, to), usesImperial(), t.locale);
      const line = L.polyline(greatCirclePoints(from, to), {
        color: FROM_COLOR,
        weight: 2.5,
        opacity: 0.85,
        dashArray: '8 6',
        pane: 'web',
      }).addTo(layer);
      line.bindTooltip(place.name ? t('pin.distanceFrom', { distance, place: place.name }) : t('pin.distanceAway', { distance }), {
        permanent: true,
        direction: 'center',
        className: 'from-line-label',
      });
      // Where the measuring started, which is a city for most viewers and
      // never finer than about a kilometre (see viewerPlace).
      L.circleMarker([from.latitude, from.longitude], {
        radius: 6,
        color: FROM_COLOR,
        weight: 2,
        fillColor: FROM_COLOR,
        fillOpacity: 0.5,
        pane: 'web',
      })
        .addTo(layer)
        .bindTooltip(place.name ?? t('map.yourPlace'), { direction: 'top' });
      // Both ends in view: the whole line is the point of coming here. The
      // right-hand room is for the controls, which sit over the map on a wide
      // screen and would otherwise cover the pin and its popup; narrower they
      // fold into the pills along the bottom.
      const wide = map.getSize().x >= 1280;
      const room = wide ? 300 : 56;
      if (!preserveView) map.fitBounds(line.getBounds(), {
        paddingTopLeft: [rtl ? room : 56, 56],
        paddingBottomRight: [rtl ? 56 : room, wide ? 56 : 120],
        maxZoom: 11,
      });
    });
    return () => {
      cancelled = true;
    };
  }, [fromMe, focusPin, t, rtl, preserveView]);

  // Picks edit the query in the URL, so the navbar search box shows them.
  function go(edit: (q: string) => string) {
    const next = new URLSearchParams(params.toString());
    const q = edit(query);
    if (q) next.set('q', q);
    else next.delete('q');
    // Replaced while on a pin, so "Back to pin" is still one step back.
    const href = next.size ? `/map?${next.toString()}` : '/map';
    if (focusId) router.replace(href);
    else router.push(href);
  }

  // The layer is the URL's (?show=market), so a pick replaces it there. The
  // query goes with it, a pin: term too: it is in the search box to take off.
  function setLayer(next: 'pins' | 'market' | 'restaurants') {
    keepViewRef.current = true;
    resultViewRef.current.bounds = null;
    mapRef.current?.stop();
    const query = new URLSearchParams(window.location.search);
    query.delete('specials');
    query.delete('bounds');
    if (next !== 'pins') query.set('show', next);
    else query.delete('show');
    if (next === 'restaurants') {
      query.set('past', 'all');
      query.set('future', 'all');
    }
    query.set('fit', 'view');
    router.replace(`/map?${query.toString()}`, { scroll: false });
  }

  // Shut, a listing opened by ?listing= takes the mark off the address, so
  // the same link opens it again.
  function closeListing() {
    setViewingListing(null);
    if (!openListing) return;
    const query = new URLSearchParams(window.location.search);
    query.delete('listing');
    router.replace(query.size ? `/map?${query.toString()}` : '/map');
  }

  const layer = market ? 'market' : restaurantLayer ? 'restaurants' : 'pins';
  const available = useLayerAvailability({ layer, fetchQuery, marketQuery, watched, past, future, postedWithin });
  const layerToggle = <LayerToggle layer={layer} available={available} onChange={(next) => next !== layer && setLayer(next)} />;

  const phrase = (span: string | null) => spanPhrase(span, t.locale);
  const hasPast = !!past && past !== '0d';
  const hasFuture = !!future && future !== '0d';

  // Where the layer toggle ends, so the ads begin just after it whatever
  // buttons it holds.
  const toggleBox = useRef<HTMLDivElement>(null);
  const [toggleRight, setToggleRight] = useState(0);
  const [stripEnd, setStripEnd] = useState(80);
  useEffect(() => {
    const box = toggleBox.current;
    if (!box) return;
    // The row of pills (and "Today") on the right: the ads end just before
    // it, as they begin just after the toggle, the same gap either side. It
    // is found by its mark since the controls draw it.
    let bar: Element | null = null;
    const observer = new ResizeObserver(() => measure());
    const measure = () => {
      setToggleRight(Math.round(box.getBoundingClientRect().right) + 12);
      const found = document.querySelector('[data-today-bar]');
      if (found !== bar) {
        if (bar) observer.unobserve(bar);
        bar = found;
        if (bar) observer.observe(bar);
      }
      const left = bar ? bar.getBoundingClientRect().left : window.innerWidth;
      // The locate button's column when the row is not there.
      setStripEnd(Math.max(72, Math.round(window.innerWidth - left + 12)));
    };
    measure();
    observer.observe(box);
    window.addEventListener('resize', measure);
    const poll = setInterval(measure, 1000);
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', measure);
      clearInterval(poll);
    };
  }, []);
  // The pins on show: inside the view, and passing the category picks.
  const visiblePinIds = useCallback(() => {
    const map = mapRef.current;
    if (!map) return [];
    const bounds = map.getBounds();
    const west = bounds.getWest();
    const east = bounds.getEast();
    const ids: number[] = [];
    for (const entry of markersRef.current) {
      const { latitude: lat, longitude: lng, id } = entry.pin;
      if (lat == null || lng == null || !bounds.contains([lat, lng]) && !(lat >= bounds.getSouth() && lat <= bounds.getNorth() && Math.ceil((west - lng) / 360) <= Math.floor((east - lng) / 360))) continue;
      if (entry.focus || inCategories(entry.categories, categoriesRef.current)) ids.push(id);
    }
    return ids;
  }, []);

  function zoomToLocation() {
    const map = mapRef.current;
    if (!map || locating) return;
    setLocationError(null);
    if (!navigator.geolocation) {
      setLocationError(t.dynamic('map.locationUnavailable', 'Your device could not provide a location. Please try again.'));
      return;
    }
    setLocating(true);
    navigator.geolocation.getCurrentPosition(
      ({ coords }) => {
        setLocating(false);
        if (mapRef.current !== map) return;
        // Keep the same kilometre-level precision as viewerPlace: moving the
        // map can cause requests for nearby pins and listings.
        const latitude = Math.round(coords.latitude * 100) / 100;
        const longitude = Math.round(coords.longitude * 100) / 100;
        locationPointRef.current = [latitude, longitude];
        locationMarkerRef.current?.remove();
        locationMarkerRef.current = locationMarker(map, locationPointRef.current, t('map.yourPlace'));
        resultViewRef.current.bounds = null;
        map.setView([latitude, longitude], Math.max(map.getZoom(), 13));
      },
      (error) => {
        setLocating(false);
        if (mapRef.current !== map) return;
        setLocationError(error.code === error.PERMISSION_DENIED
          ? t.dynamic('map.locationDenied', 'Location access is blocked. Allow it in your browser’s settings and try again.')
          : t.dynamic('map.locationUnavailable', 'Your device could not provide a location. Please try again.'));
      },
      { enableHighAccuracy: true, maximumAge: 0, timeout: 10000 },
    );
  }

  return (
    // isolate: the controls need z-[1000] to sit over Leaflet's panes, but that
    // must stay inside the map, under the navbar's menus and panels.
    <div className="relative isolate h-[calc(100dvh-52px)]">
      {/* Leave room for the pin's back button;
          pins-map (globals.css) lifts attribution over the bottom pills. */}
      <div ref={canvasRef} className={`pins-map absolute inset-0 z-0 ${focusId || returnTo ? '[&_.leaflet-top]:pt-10' : ''}`} />
      <div className="fixed end-3 bottom-3 z-[1000] flex max-w-[calc(100%-1.5rem)] flex-col items-end gap-2 lg:end-4 lg:bottom-[5rem] xl:bottom-4">
        {locationError ? (
          <p role="alert" className="floating max-w-72 px-3 py-2 text-sm text-ink">{locationError}</p>
        ) : null}
        <button
          type="button"
          onClick={zoomToLocation}
          disabled={locating}
          aria-label={locating ? t('common.loading') : t('profile.locationUseDevice')}
          aria-busy={locating}
          title={t('profile.locationUseDevice')}
          className="floating flex size-11 items-center justify-center text-ink transition-colors hover:bg-raised disabled:cursor-wait disabled:text-muted"
        >
          <Icon name="target" className={`size-5 ${locating ? 'motion-safe:animate-pulse' : ''}`} />
        </button>
      </div>
      {/* The ads along the bottom: left of the locate button, right of the
          layer toggle where that sits at the bottom (xl). Pins layer only. */}
      {ads && layer === 'pins' ? (
        <AdMapStrip
          ready={status === 'ready' && count > 0}
          getPinIds={visiblePinIds}
          style={{ ["--strip-start" as string]: `${toggleRight}px`, ["--strip-end" as string]: `${stripEnd}px` }}
          className="absolute end-[4.25rem] bottom-3 start-3 z-[1000] lg:start-[var(--strip-start)] lg:end-[var(--strip-end)] lg:bottom-4"
        />
      ) : null}
      {returnTo ? (
        <Anchor
          href={localizeHere(returnTo)}
          onClick={(event) => {
            if (event.metaKey || event.ctrlKey || event.shiftKey || event.button !== 0 || loadedAsMap()) return;
            event.preventDefault();
            router.back();
          }}
          className="floating absolute top-2.5 start-2.5 z-[1000] flex items-center gap-1.5 rounded-full px-3 py-1.5 text-sm font-medium text-ink transition-colors hover:bg-raised hover:no-underline active:bg-raised-2"
        >
          <Icon name="back" className="size-4 text-link" />
          {returnTo.startsWith('/pin/') ? t('map.backToPin') : t.dynamic('map.backToSpecials', 'Back to specials')}
        </Anchor>
      ) : focusId ? (
        // Above Leaflet's zoom buttons. Back through history when the map was
        // reached inside the app (the pin page's link), so the pin page is not
        // stacked twice; a real link to the pin when the page was loaded as
        // the map (a shared link, a new tab, a reload), where back leaves.
        <Anchor
          href={localizeHere(focusPin?.id === focusId ? pinPath(focusPin) : `/pin/${focusId}`)}
          onClick={(event) => {
            if (event.metaKey || event.ctrlKey || event.shiftKey || event.button !== 0 || loadedAsMap()) return;
            event.preventDefault();
            router.back();
          }}
          className="floating absolute top-2.5 start-2.5 z-[1000] flex items-center gap-1.5 rounded-full px-3 py-1.5 text-sm font-medium text-ink transition-colors hover:bg-raised hover:no-underline active:bg-raised-2"
        >
          <Icon name="back" className="size-4 text-link" />
          {t('map.backToPin')}
        </Anchor>
      ) : null}
      {labelledStops.length > 1 ? (
        <div
          role="group"
          aria-label={t.dynamic('map.stepGroup', 'Walk through the numbered pins')}
          className={`floating absolute top-2.5 z-[1000] flex h-8 items-center rounded-full text-sm font-medium text-ink ${returnTo || focusId ? 'start-36' : 'start-2.5'}`}
        >
          <button
            type="button"
            onClick={() => walkTo(step == null ? labelledStops.length - 1 : (step - 1 + labelledStops.length) % labelledStops.length, labelledStops)}
            aria-label={t.dynamic('map.stepPrev', 'Previous pin')}
            className="flex size-8 items-center justify-center rounded-full transition-colors hover:bg-raised active:bg-raised-2"
          >
            <Icon name="chevron" className="size-4 rotate-90 rtl:-rotate-90" />
          </button>
          <span aria-live="polite" className="min-w-14 text-center tabular-nums">
            {step == null ? '–' : labelledStops[step]?.label} / {labelledStops.length}
          </span>
          <button
            type="button"
            onClick={() => walkTo(step == null ? 0 : (step + 1) % labelledStops.length, labelledStops)}
            aria-label={t.dynamic('map.stepNext', 'Next pin')}
            className="flex size-8 items-center justify-center rounded-full transition-colors hover:bg-raised active:bg-raised-2"
          >
            <Icon name="chevron" className="size-4 -rotate-90 rtl:rotate-90" />
          </button>
        </div>
      ) : null}
      {/* As on the timeline: top right on wide screens, folded behind pills at
          the bottom narrower. Its fixed panels stack inside this z-[1000], over
          Leaflet's panes. */}
      {/* Below lg these destinations are already in the navigation drawer. */}
      <div ref={toggleBox} className="absolute bottom-4 start-4 z-[1000] hidden max-w-[calc(100%-2rem)] lg:block">
        {layerToggle}
      </div>
      {/* The same controls on either layer, so a filter set on one is still
          set on the other; the time span only for the pins. */}
      <div className="relative z-[1000]">
        <FloatingControls
          merge
          cards={layer === 'pins' && fetchQuery && status === 'ready' && count > 0 ? (
            <StatsStrip label={t('map.statsLabel')} stats={stats} t={t} />
          ) : undefined}
          drawerTop={<LayerToggle layer={layer} available={available} onChange={(next) => {
            if (next !== layer) setLayer(next);
            closeDrawer();
          }} />}
          typing={sliderTyping}
          summaryCaption={t('controls.postedWithin')}
          summary={spanLabel(postedWithin, t.locale)}
          tags={{
            summary: tagPillSummary(query, t.locale),
            // The timeline's own tag cloud. A pick stays on the map: it edits
            // the query the map is showing rather than leaving for the search
            // results, and a category pick only shows and hides markers.
            control: <TagCloud query={query} onlyWatched={watched} postedWithin={postedWithin} onQuery={go} />,
          }}
          span={
            market
              ? undefined
              : {
                  summary: eventSpanSummary(past, future, t.locale),
                  control: (
                    <TimeRangeSlider
                      steps={EVENT_SPAN_OPTIONS}
                      past={past}
                      future={future}
                      collapsible
                      onChange={(value) => {
                        setPast(value.past);
                        setFuture(value.future);
                      }}
                    />
                  ),
                }
          }
        >
          <TimeRangeSlider steps={SPAN_OPTIONS} past={postedWithin} pastOnly collapsible onChange={(value) => setPostedWithin(value.past)} />
        </FloatingControls>
      </div>
      {/* Narrower, clear of the pills at the bottom, and a layer under the
          controls so an open fold covers it rather than the other way round. */}
      {market ? (
        marketStatus === 'loading' ? (
          <p role="status" className="floating absolute bottom-24 left-1/2 z-[999] -translate-x-1/2 rounded-full px-4 py-2 text-sm text-ink xl:bottom-8">{t('map.loadingListings')}</p>
        ) : marketStatus === 'error' ? (
          <p role="alert" className="floating absolute bottom-24 left-1/2 z-[999] w-max max-w-[calc(100%-2rem)] -translate-x-1/2 rounded-full px-4 py-2 text-center text-sm text-ink xl:bottom-8">
            {t('search.unavailable')}
          </p>
        ) : marketCount === 0 ? (
          <p className="floating absolute bottom-24 left-1/2 z-[999] w-max max-w-[calc(100%-2rem)] -translate-x-1/2 rounded-full px-4 py-2 text-center text-sm text-ink xl:bottom-8">{t('map.noListings')}</p>
        ) : null
      ) : status === 'loading' ? (
        <p role="status" className="floating absolute bottom-24 left-1/2 z-[999] -translate-x-1/2 rounded-full px-4 py-2 text-sm text-ink xl:bottom-8">{t('map.loadingPins')}</p>
      ) : status === 'error' ? (
        <p role="alert" className="floating absolute bottom-24 left-1/2 z-[999] w-max max-w-[calc(100%-2rem)] -translate-x-1/2 rounded-full px-4 py-2 text-center text-sm text-ink xl:bottom-8">
          {t('search.unavailable')}
        </p>
      ) : count === 0 ? (
        <p className="floating absolute bottom-24 left-1/2 z-[999] w-max max-w-[calc(100%-2rem)] -translate-x-1/2 rounded-full px-4 py-2 text-center text-sm text-ink xl:bottom-8">
          {[
            t(watched ? 'map.noWatchedPins' : 'map.noPins'),
            fetchQuery ? t('map.matching', { query: fetchQuery }) : '',
            t('map.withLocation'),
            hasPast ? t('map.inLast', { span: phrase(past) }) : '',
            hasPast && hasFuture ? t('common.or') : '',
            hasFuture ? t('map.inNext', { span: phrase(future) }) : '',
          ]
            .filter(Boolean)
            .join(' ')}
          {postedWithin ? t('map.postedInLast', { span: phrase(postedWithin) }) : ''}
          {categories.length ? ` ${t('map.inCategories', { categories: categories.map((c) => categoryLabel(t, c)).join(` ${t('common.or')} `) })}` : ''}
          {t('map.period')}
        </p>
      ) : null}
      {viewingListing ? <ListingView listing={viewingListing} onClose={closeListing} /> : null}
    </div>
  );
}

// Which layer the map plots: the pins, or the marketplace listings.
type MapLayer = 'pins' | 'market' | 'restaurants';

// Which layers have anything to plot under the current filters, so the toggle
// can leave out an empty one. A layer is assumed to have content until its
// count comes back, and the layer on show always stays.
function useLayerAvailability({ layer, fetchQuery, marketQuery, watched, past, future, postedWithin }: {
  layer: MapLayer;
  fetchQuery: string;
  marketQuery: string;
  watched: boolean;
  past: string | null;
  future: string | null;
  postedWithin: string | null;
}) {
  const [empty, setEmpty] = useState<Record<MapLayer, boolean>>({ pins: false, market: false, restaurants: false });
  useEffect(() => {
    let cancelled = false;
    const now = new Date();
    const boundaryNow = new Date(Math.floor(now.getTime() / 3_600_000) * 3_600_000);
    const base = new URLSearchParams({ count: '1' });
    if (fetchQuery) base.set('q', fetchQuery);
    if (watched) base.set('f', 'watch');
    const from = past ? offsetDate(boundaryNow, past, -1) : null;
    const to = future ? offsetDate(boundaryNow, future, 1) : null;
    if (from) base.set('from', from.toISOString());
    if (to) base.set('to', to.toISOString());
    if (postedWithin) base.set('created_within', postedWithin);
    const restaurants = new URLSearchParams(base);
    restaurants.set('show', 'restaurants');
    const listings = new URLSearchParams();
    if (marketQuery) listings.set('q', marketQuery);
    if (postedWithin) listings.set('created_within', postedWithin);
    const abort = new AbortController();
    // The layer on show always stays in the toggle, so it is never asked.
    const ask = (url: string, count: (body: { count: number; listings: unknown[] }) => number, key: MapLayer) =>
      key === layer ? undefined : fetch(withPageLang(url), { signal: abort.signal })
        .then((res) => (res.ok ? res.json() : null))
        .then((body) => {
          if (body && !cancelled) setEmpty((current) => ({ ...current, [key]: count(body) === 0 }));
        })
        .catch(() => {});
    ask(`/api/pins/map?${base}`, (body) => body.count, 'pins');
    ask(`/api/pins/map?${restaurants}`, (body) => body.count, 'restaurants');
    ask(`/api/listings/map?${listings}`, (body) => body.listings.length, 'market');
    return () => {
      cancelled = true;
      abort.abort();
    };
  }, [layer, fetchQuery, marketQuery, watched, past, future, postedWithin]);
  return (option: MapLayer) => option === layer || !empty[option];
}

function LayerToggle({ layer, available, onChange }: { layer: MapLayer; available: (layer: MapLayer) => boolean; onChange: (layer: MapLayer) => void }) {
  const t = useT();
  const inDrawer = useInDrawerPanel();
  const options = (['pins', 'market', 'restaurants'] as const).filter(available);
  // Nothing to switch to.
  if (options.length < 2) return null;
  return (
    <div
      role="group"
      aria-label={t('map.layer')}
      className={inDrawer ? `my-2 grid ${options.length === 2 ? 'grid-cols-2' : 'grid-cols-3'} gap-1 rounded-2xl border border-line bg-raised p-1.5` : 'floating flex items-center gap-1 rounded-full p-1 text-sm'}
    >
      {options.map((option) => (
        <button
          key={option}
          type="button"
          aria-pressed={layer === option}
          onClick={() => onChange(option)}
          className={inDrawer
            ? `flex min-w-0 flex-col items-center justify-center gap-2 rounded-xl px-1 py-3 text-xs font-semibold transition-colors ${layer === option ? 'bg-panel text-link shadow-sm ring-1 ring-accent/25' : 'text-muted hover:bg-panel/60 hover:text-ink'}`
            : `flex flex-1 items-center justify-center gap-1.5 rounded-full px-3 py-1 font-medium ${layer === option ? 'bg-accent text-white' : 'text-muted hover:text-ink'}`}
        >
          <Icon name={option === 'market' ? 'cart' : 'pin'} className={inDrawer ? 'size-5' : 'size-4'} />
          {option === 'market' ? t('map.layerMarket') : option === 'restaurants' ? t.dynamic('map.layerRestaurants', 'Restaurants') : t('map.layerPins')}
        </button>
      ))}
    </div>
  );
}
