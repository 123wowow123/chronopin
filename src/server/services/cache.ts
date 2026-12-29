// Cache tags for server-rendered pages. Route handlers that change pins call
// these so the next visitor (and crawler) sees the change.

import { invalidatePublicPages } from './timelineCache';
import { revalidateTag } from 'next/cache';
import { DEFAULT_MULTILINGUAL, type OtherLocale } from '@/lib/multilingual';
import { getMultilingual } from '../model/appSetting';
import { pruneShareCard } from './shareCardAssets';

export const TAGS = {
  industryForecasts: 'industry-forecasts',
  restaurantContent: 'restaurant-content',
  // The /person pages and their index (src/server/services/people.ts).
  people: 'people',
  timeline: 'timeline',
  sitemap: 'sitemap',
  siteVerification: 'site-verification',
  // The hide-thin-pins setting (src/lib/searchQuality.ts), read by every pin page's metadata.
  searchIndex: 'search-index',
  pin: (id: number | string) => `pin:${id}`,
};

// The pin id -> canonical path cache src/proxy.ts keeps. It lives on
// globalThis so the proxy and route handlers share one copy in the process.
export function pinPathCache(): Map<number, { path: string | null; expires: number }> {
  const g = globalThis as unknown as { __chronopinPinPaths?: Map<number, { path: string | null; expires: number }> };
  return (g.__chronopinPinPaths ??= new Map());
}

// Which of the site's other languages are offered (src/lib/multilingual.ts).
// src/proxy.ts asks on every page request, so the answer is kept for a while
// on globalThis, shared with the route handler that changes it (which sets it
// at once). Unreadable - the database down, or a build with none - it is the
// last answer, else the default.
const MULTILINGUAL_TTL_MS = 30_000;

type MultilingualCache = { locales: OtherLocale[]; expires: number; inflight?: Promise<OtherLocale[]> };

function multilingualCache(): MultilingualCache {
  const g = globalThis as unknown as { __chronopinMultilingual?: MultilingualCache };
  return (g.__chronopinMultilingual ??= { locales: DEFAULT_MULTILINGUAL.locales, expires: 0 });
}

export async function offeredLocales(): Promise<OtherLocale[]> {
  const cache = multilingualCache();
  if (cache.expires > Date.now()) return cache.locales;
  if (!cache.inflight) {
    cache.inflight = getMultilingual()
      .then(
        (s) => s.locales,
        () => cache.locales,
      )
      .then((locales) => {
        cache.locales = locales;
        cache.expires = Date.now() + MULTILINGUAL_TTL_MS;
        cache.inflight = undefined;
        return locales;
      });
  }
  return cache.inflight;
}

// After the admin setting changes: the proxy follows at once, and the cached
// pages and sitemap drop (or gain) languages.
export function setOfferedLocales(locales: OtherLocale[]) {
  invalidatePublicPages();
  Object.assign(multilingualCache(), { locales, expires: Date.now() + MULTILINGUAL_TTL_MS, inflight: undefined });
  revalidateTag(TAGS.timeline, { expire: 0 });
  revalidateTag(TAGS.sitemap, { expire: 0 });
}

const safeRevalidateTag = (tag: string, options?: any) => {
  try {
    revalidateTag(tag, options);
  } catch {}
};

// The pin's own page expires at once, so its author sees the edit they just
// made (and the new slug agrees with the proxy's). Lists of pins can be a
// moment stale.
export function invalidatePin(id: number | string) {
  invalidatePublicPages();
  const numId = Number(id);
  pinPathCache().delete(numId);
  (globalThis as unknown as { __chronopinPinSourceHashes?: Map<number, unknown> }).__chronopinPinSourceHashes?.delete(numId);
  safeRevalidateTag(TAGS.pin(id), { expire: 0 });
  safeRevalidateTag(TAGS.timeline, 'max');
  safeRevalidateTag(TAGS.sitemap, 'max');
  // Share-card files the edit made stale go now, not at the card's next request.
  void pruneShareCard(Number(id));
}

// Only the pin's own page changed (a comment's score, say): the timeline and
// sitemap do not show it.
// Safe because the job tools call it from the MCP process, outside Next's
// static generation store, where revalidateTag throws and would skip the
// production push that follows.
export function expirePinPage(id: number | string) {
  safeRevalidateTag(TAGS.pin(id), 'max');
}

export function invalidateTimeline() {
  invalidatePublicPages();
  safeRevalidateTag(TAGS.timeline, 'max');
}

// A setting that changes which pins every timeline page holds: expire at once,
// so the admin sees the effect on their next load rather than after a stale one.
export function expireTimeline() {
  invalidatePublicPages();
  revalidateTag(TAGS.timeline, { expire: 0 });
}

// The hide-thin-pins setting changed: every pin page's robots tag and the
// sitemap follow it at once.
export function expireSearchIndex() {
  revalidateTag(TAGS.searchIndex, { expire: 0 });
  revalidateTag(TAGS.sitemap, { expire: 0 });
}

// A person was added or changed: their page, the index and the sitemap.
export function invalidatePeople() {
  revalidateTag(TAGS.people, { expire: 0 });
  revalidateTag(TAGS.sitemap, 'max');
}
