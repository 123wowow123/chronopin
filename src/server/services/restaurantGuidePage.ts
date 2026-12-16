import { cacheLife, cacheTag } from 'next/cache';
import { dayKeyIn } from '@/lib/format';
import { GUIDE_PAGE_SIZE, type GuideItem, type GuidePage, type GuideQuery, type GuideSummary, type GuideView } from '@/lib/restaurantGuide';
import { arrangeRestaurantOfferSections, scheduleRestaurantOffers, type OfferSchedule, type RestaurantOffer } from '@/lib/restaurantOffers';
import { sortRestaurants } from '@/lib/restaurantSort';
import { RESTAURANT_REGIONS, openingGroup } from '@/lib/restaurants';
import type { RestaurantSpecialVenue } from '../model/restaurantSpecialVenue';
import { TAGS } from './cache';
import { restaurantGuideDetails } from './restaurantGuideDetails';
import { regionalRestaurantOffers } from './restaurantOffers';
import { allRegionalGuideCounts, regionalOpeningDays, regionalRestaurants, regionalTopRestaurants } from './restaurants';

// Everything one region's guide is built from, kept for a few minutes so a
// reader paging through a list does not rebuild it for every 25 cards.
async function guideBase(regionSlug: string) {
  'use cache';
  cacheLife('minutes');
  cacheTag(TAGS.timeline);
  cacheTag(TAGS.restaurantContent);
  const region = RESTAURANT_REGIONS.find((item) => item.slug === regionSlug)!;
  const [data, allTops] = await Promise.all([regionalRestaurants(region.name), regionalTopRestaurants(region.slug)]);
  // Food trucks and food courts have their own tabs; their specials still count (offers read all).
  const tops = allTops.filter((restaurant) => !restaurant.foodTruck && !restaurant.foodCourt);
  const trucks = allTops.filter((restaurant) => restaurant.foodTruck);
  const courts = allTops.filter((restaurant) => restaurant.foodCourt);
  const iconic = allTops.filter((restaurant) => restaurant.iconicDish);
  const today = dayKeyIn(new Date(), region.timeZone);
  const [offers, details] = await Promise.all([regionalRestaurantOffers(data.restaurants, allTops, today, region.slug), restaurantGuideDetails(data.restaurants, allTops)]);
  const active = data.restaurants.filter((restaurant) => openingGroup(restaurant, today));
  return {
    // Changes only when this cache entry is rebuilt, so it tells a memo below when the offers did.
    version: crypto.randomUUID(),
    today, tops, iconic, trucks, courts, offers, details, previewSnapshot: data.previewSnapshot,
    upcoming: active.filter((restaurant) => openingGroup(restaurant, today) === 'upcoming').sort((a, b) => a.day.localeCompare(b.day)),
    recent: active.filter((restaurant) => openingGroup(restaurant, today) === 'new').sort((a, b) => b.day.localeCompare(a.day)),
  };
}

// Every region's list sizes (discounts left at 0) from a handful of queries in
// all instead of ~100 per-region rounds: what /sitemap-restaurants.xml needs.
export async function allGuideCounts(now: Date): Promise<Record<string, Record<GuideView, number>>> {
  const all = await allRegionalGuideCounts();
  return Object.fromEntries(RESTAURANT_REGIONS.filter((region) => all[region.slug]).map((region) => {
    const today = dayKeyIn(now, region.timeZone);
    const groups = all[region.slug].openings.map((opening) => openingGroup(opening, today));
    return [region.slug, { upcoming: groups.filter((g) => g === 'upcoming').length, new: groups.filter((g) => g === 'new').length, top: all[region.slug].tops, iconic: all[region.slug].iconic, trucks: all[region.slug].trucks, courts: all[region.slug].courts, discounts: 0 }];
  }));
}

// The four list sizes alone, for the sitemap. guideBase also assembles every
// card's menus and visit details (restaurantGuideDetails), which a count never
// reads: across ~100 regions that made /sitemap-restaurants.xml a 75 s build.
export async function guideCounts(regionSlug: string, now: Date, venues?: RestaurantSpecialVenue[], withDiscounts = true): Promise<Record<GuideView, number> | null> {
  const region = RESTAURANT_REGIONS.find((item) => item.slug === regionSlug);
  if (!region) return null;
  const [openings, allTops] = await Promise.all([regionalOpeningDays(region.name), regionalTopRestaurants(region.slug)]);
  const tops = allTops.filter((restaurant) => !restaurant.foodTruck && !restaurant.foodCourt);
  const today = dayKeyIn(now, region.timeZone);
  // Building the offers is the costly part; `withDiscounts: false` (the sitemap, which never lists the discounts view) leaves it at 0.
  let discounts = 0;
  if (withDiscounts) {
    const { restaurants } = await regionalRestaurants(region.name);
    const offers = await regionalRestaurantOffers(restaurants, allTops, today, region.slug, venues);
    const sections = arrangeRestaurantOfferSections(scheduleRestaurantOffers(offers, now, region.timeZone));
    discounts = sections.available.length + sections.upcoming.length;
  }
  const groups = openings.map((opening) => openingGroup(opening, today));
  return {
    upcoming: groups.filter((group) => group === 'upcoming').length,
    new: groups.filter((group) => group === 'new').length,
    top: tops.length,
    iconic: allTops.filter((restaurant) => restaurant.iconicDish).length,
    trucks: allTops.filter((restaurant) => restaurant.foodTruck).length,
    courts: allTops.filter((restaurant) => restaurant.foodCourt).length,
    discounts,
  };
}

// The schedule of one region's offers for one minute. The page asks for it
// three times (counts, available, next) and the API once per scroll.
const schedules = new Map<string, OfferSchedule>();
function offerSchedule(regionSlug: string, version: string, offers: RestaurantOffer[], now: Date, timeZone: string): OfferSchedule {
  const minute = Math.floor(now.getTime() / 60_000);
  const key = `${regionSlug}|${version}|${minute}`;
  let schedule = schedules.get(key);
  if (!schedule) {
    // Entries from earlier minutes are never asked for again.
    for (const stale of schedules.keys()) if (!stale.endsWith(`|${minute}`)) schedules.delete(stale);
    schedule = scheduleRestaurantOffers(offers, now, timeZone);
    schedules.set(key, schedule);
  }
  return schedule;
}

export async function guideSummary(regionSlug: string, now: Date): Promise<(GuideSummary & { today: string; previewSnapshot: boolean }) | null> {
  const region = RESTAURANT_REGIONS.find((item) => item.slug === regionSlug);
  if (!region) return null;
  const { today, tops, iconic, trucks, courts, offers, upcoming, recent, previewSnapshot, version, details } = await guideBase(region.slug);
  const sections = arrangeRestaurantOfferSections(offerSchedule(region.slug, version, offers, now, region.timeZone));
  const names = (list: { neighborhood: string }[]) => [...new Set(list.map((item) => item.neighborhood))].sort();
  const featured = recent.find((restaurant) => restaurant.id === 6434 && restaurant.image) ?? recent.find((restaurant) => restaurant.image && !restaurant.imageNote) ?? recent.find((restaurant) => restaurant.image) ?? upcoming.find((restaurant) => restaurant.image) ?? null;
  const featuredTop = featured ? null : tops.find((restaurant) => restaurant.image) ?? null;
  return {
    featuredPhotos: details[featured?.id ?? featuredTop?.pinId ?? 0]?.photos,
    today, previewSnapshot, featured,
    featuredTop,
    counts: { upcoming: upcoming.length, new: recent.length, top: tops.length, iconic: iconic.length, trucks: trucks.length, courts: courts.length, discounts: sections.available.length + sections.upcoming.length },
    neighborhoods: { upcoming: names(upcoming), new: names(recent), top: names(tops), iconic: names(iconic), trucks: names(trucks), courts: names(courts), discounts: names(offers) },
  };
}

// One page of one list, ordered and filtered the way the guide shows it.
export async function guidePage(query: GuideQuery, offset: number, now: Date, limit = GUIDE_PAGE_SIZE): Promise<GuidePage<GuideItem> | null> {
  const region = RESTAURANT_REGIONS.find((item) => item.slug === query.region);
  if (!region) return null;
  const { tops, iconic, trucks, courts, offers, details, upcoming, recent, version } = await guideBase(region.slug);
  const view: GuideView = query.view;
  const words = (query.q ?? '').toLowerCase().split(/\s+/).filter(Boolean);
  const matches = (item: { neighborhood: string }) => (query.neighborhood === 'all' || item.neighborhood === query.neighborhood)
    && (!words.length || words.every((word) => [(item as any).name, (item as any).cuisine, item.neighborhood, (item as any).address, (item as any).iconicDish, (item as any).recognition, (item as any).special?.title, (item as any).special?.description].some((field) => typeof field === 'string' && field.toLowerCase().includes(word))));
  const withDetails = (items: GuideItem[], idOf: (item: any) => number): GuidePage<GuideItem>['details'] => Object.fromEntries(items.flatMap((item) => (details[idOf(item)] ? [[idOf(item), details[idOf(item)]]] : [])));
  if (view === 'discounts') {
    const sections = arrangeRestaurantOfferSections(offerSchedule(region.slug, version, offers, now, region.timeZone), { sort: query.sort === 'distance' || query.sort === 'lunch' || query.sort === 'starts' || query.sort === 'food-price' || query.sort === 'drink-price' ? query.sort : 'rating', origin: query.origin, reverse: query.reverse }, matches);
    const list = query.section === 'next' ? sections.upcoming : sections.available;
    const located = list.flatMap((offer) => offer.location && Number.isFinite(offer.location.latitude) && Math.abs(offer.location.latitude) <= 90 && Number.isFinite(offer.location.longitude) && Math.abs(offer.location.longitude) <= 180 ? [offer.location] : []);
    const bounds = located.length ? [Math.min(...located.map((place) => place.latitude)), Math.min(...located.map((place) => place.longitude)), Math.max(...located.map((place) => place.latitude)), Math.max(...located.map((place) => place.longitude))].join(',') : undefined;
    return { items: list.slice(offset, offset + limit), offset, total: list.length, ids: list.flatMap((offer) => (offer.offers ?? [offer]).map((item) => item.id)), bounds, details: {} };
  }
  if (view === 'top' || view === 'iconic' || view === 'trucks' || view === 'courts') {
    const list = sortRestaurants((view === 'top' ? tops : view === 'iconic' ? iconic : view === 'trucks' ? trucks : courts).filter(matches), (r) => details[r.pinId], query.sort, query.origin, undefined, query.reverse);
    const items = list.slice(offset, offset + limit);
    return { items, offset, total: list.length, ids: list.map((r) => r.pinId), details: withDetails(items, (r) => r.pinId) };
  }
  const source = view === 'upcoming' ? upcoming : recent;
  const list = sortRestaurants(source.filter(matches), (r) => details[r.id], query.sort, query.origin, view === 'upcoming' ? (r) => r.day : undefined, query.reverse);
  const items = list.slice(offset, offset + limit);
  return { items, offset, total: list.length, ids: list.map((r) => r.id), details: withDetails(items, (r) => r.id) };
}
