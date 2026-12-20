import { companyHubTree, hubCompanyOfPin } from '../model/companyHub';
import type { CompanyHubJson } from '@/lib/companyHub';
import { factoryForPin } from '../model/pinFactory';
import { forecastSlugsForNames } from '../model/industryForecast';
// Data for server-rendered pages, cached with Cache Components. Every function
// here returns plain JSON (no model instances), keyed by its arguments. Those
// that return pins take the page's language, and swap in the pins'
// translations (services/translations.ts); English, the default, is the pins'
// own words.

import { cacheLife, cacheTag } from 'next/cache';
import * as db from '../db';
import { getPersonalBag, getSliderTyping, getAdPlacements, getAdsenseSlots, getHideThinPins, getTimelineVideo } from '../model/appSetting';
import Company from '../model/company';
import Favorite from '../model/favorite';
import { eventInfoForPin } from '../model/pinEventInfo';
import { powerForPin } from '../model/pinPower';
import { energyForPin } from '../model/pinEnergy';
import { datacenterForPin } from '../model/pinDatacenter';
import { modelTrainingForPin } from '../model/pinModelTraining';
import type { PinModelTrainingJson } from '@/lib/modelTraining';
import { projectForPin } from '../model/pinProject';
import { purposeForPin } from '../model/pinPurpose';
import { proTipsForPin } from '../model/pinProTip';
import type { PinProTipJson } from '@/lib/pinProTip';
import type { PinPurposeJson } from '@/lib/pinPurpose';
import { damForPin } from '../model/pinDam';
import type { PinDamJson } from '@/lib/damSpecs';
import { marketImpactForPin } from '../model/pinMarketImpact';
import { forecastForPin } from '../model/pinForecast';
import type { PinForecastJson } from '@/lib/pinForecast';
import type { PinMarketImpactJson } from '@/lib/marketImpact';
import type { PinProjectJson } from '@/lib/projectSpecs';
import { hasSiteShape, siteShapeForPin } from '../model/pinSiteShape';
import { simplifyForDisplay, type PinSiteShapeJson } from '@/lib/siteShape';
import { perfForPin } from '../model/pinPerf';
import type { PinPerfJson } from '@/lib/pinPerf';
import type { PinEnergyJson } from '@/lib/energy';
import type { PinPowerJson } from '@/lib/power';
import type { PinDatacenterJson } from '@/lib/datacenter';
import { candidatesForPin } from '../model/pinCandidate';
import { competitorsForPin } from '../model/pinCompetitor';
import { gameInfoForPin } from '../model/pinGameInfo';
import { salesForPin } from '../model/pinSales';
import { steamAppsForPin, type SteamApp } from '../model/pinPlayers';
import type { PinSalesJson } from '@/lib/sales';
import { tasteForPin } from '../model/pinTaste';
import { carPerfForPin } from '../model/pinCarPerf';
import { gasCarPerfForPin } from '../model/pinGasCarPerf';
import { gamePerfForPin } from '../model/pinGamePerf';
import { aircraftPerfForPin } from '../model/pinAircraftPerf';
import { videoPerfForPin } from '../model/pinVideoPerf';
import { llmPerfForPin } from '../model/pinLlmPerf';
import { isLatestRelease, serviceStatusForTitle } from '../model/serviceStatus';
import { PRODUCT_STATUS_TITLE, type ServiceStatusJson } from '@/lib/serviceStatus';
import { diningForPin } from '../model/pinDining';
import { hotelForPin } from '../model/pinHotel';
import { criticReviewsForPin } from '../model/pinCriticReview';
import type { PinTasteJson } from '@/lib/pinTaste';
import type { PinCarPerfJson } from '@/lib/pinCarPerf';
import type { PinGasCarPerfJson } from '@/lib/pinGasCarPerf';
import type { PinGamePerfJson } from '@/lib/pinGamePerf';
import type { PinAircraftPerfJson } from '@/lib/pinAircraftPerf';
import type { PinVideoPerfJson } from '@/lib/pinVideoPerf';
import type { PinLlmPerfJson } from '@/lib/pinLlmPerf';
import type { PinDiningJson } from '@/lib/pinDining';
import type { PinHotelJson } from '@/lib/pinHotel';
import type { PinCriticReviewsJson } from '@/lib/pinCriticReviews';
import type { PinCandidateJson } from '@/lib/candidates';
import type { PinCompetitorJson } from '@/lib/competitors';
import type { PinGameInfoJson } from '@/lib/gameInfo';
import type { PinEventInfoJson } from '@/lib/eventInfo';
import type { AlternateNameJson } from '@/lib/alternateNames';
import { alternateNamesForPin } from './alternateNames';
import Pin from '../model/pin';
import Pins from '../model/pins';
import PinTranslation from '../model/pinTranslation';
import PinUpdate from '../model/pinUpdate';
import PinView from '../model/pinView';
import UserWiki from '../model/userWiki';
import { compareDuplicateRank } from '@/lib/duplicates';
import type { PinChange, PinUpdateJson } from '@/lib/pinUpdates';
import { diffWithContext, wordDiff } from '@/lib/textDiff';
import { plainText } from '@/lib/format';
import { safeHtml } from '@/lib/sanitize';
import { toJson, type NewPin, type PinJson, type SearchPage, type TimelinePage, type TrendingPin } from '@/lib/types';
import type { SliderTypingSetting } from '@/lib/sliderTyping';
import type { AdPlacementsSetting } from '@/lib/adPlacements';
import type { AdsenseSlotsSetting } from '@/lib/adsense';
import type { TimelineVideoSetting } from '@/lib/timelineVideo';
import { DEFAULT_HIDE_THIN_PINS, type HideThinPinsSetting } from '@/lib/searchQuality';
import type { UserPreference } from '@/lib/userWiki';
import { TAGS } from './cache';
import { restaurantPreviewPin } from './restaurantPreview';
import { TagCountBusy, withTagCountSlot } from '../tagCountGate';
import { readSearchRequest, searchPinsPage, searchTagCounts, type SearchSort } from './search';
import type { TagCount } from '@/lib/tags';
import { getTimeline, timelineMinConfidence } from './timeline';
import { resolveCreatedSince, type CreatedQuery } from '../util/createdFilter';
import { dependsOnZone, joinSearchQuery, parseSearchQuery, splitSearchQuery } from '../util/searchQuery';
import { DEFAULT_LOCALE, type Locale } from '@/lib/i18n/config';
import { localizePins } from './translations';
import { loadNewPins } from './newPins';

// The video setting the cards on a page of pins read. Cached (and expired)
// with those pages rather than read per request: it is one row that changes
// about never.
export async function timelineVideo(): Promise<TimelineVideoSetting> {
  'use cache';
  cacheLife('minutes');
  cacheTag(TAGS.timeline);
  return getTimelineVideo();
}

// Which ad placements show their ads, cached and expired the same way.
export async function adPlacements(): Promise<AdPlacementsSetting> {
  'use cache';
  cacheLife('minutes');
  cacheTag(TAGS.timeline);
  return getAdPlacements();
}

// The AdSense ad units of the placements that show Google ads, cached and expired the same way.
export async function adsenseSlots(): Promise<AdsenseSlotsSetting> {
  'use cache';
  cacheLife('minutes');
  cacheTag(TAGS.timeline);
  return getAdsenseSlots();
}

// Whether thin pins say noindex (src/lib/searchQuality.ts), read by every pin
// page's metadata and the sitemap; expired by expireSearchIndex.
export async function hideThinPins(): Promise<HideThinPinsSetting> {
  'use cache';
  cacheLife('minutes');
  cacheTag(TAGS.searchIndex);
  return getHideThinPins().catch(() => DEFAULT_HIDE_THIN_PINS);
}

// Whether the filter sliders offer a typed box, cached and expired the same way.
export async function sliderTyping(): Promise<SliderTypingSetting> {
  'use cache';
  cacheLife('minutes');
  cacheTag(TAGS.timeline);
  return getSliderTyping();
}

// The signed-in viewer's preference wiki, which a crowded day's cards are
// weighed by; null when signed out, before their first build, or with the
// admin setting off. Per user, so read per request rather than cached.
export async function viewerPreference(userId: number | undefined): Promise<UserPreference | null> {
  if (!userId || !(await getPersonalBag()).enabled) return null;
  return UserWiki.preference(userId);
}

// The trending panel's sliding window: views over the last 3 UTC days (today
// included) against the 3 days before them, both moving on a day each midnight.
export const TRENDING_DAYS = 3;

// The most viewed pins with views on the rise. Views are recorded without
// expiring anything, so this simply goes stale for a few minutes at a time.
// The cache holds the English list and is not keyed by language: keyed by it,
// every one of the site's languages ran the same query for its own copy.
async function trendingEnglish(): Promise<TrendingPin[]> {
  'use cache';
  cacheLife('minutes');
  cacheTag(TAGS.timeline);
  return PinView.trending(TRENDING_DAYS, 12, await timelineMinConfidence());
}

export async function trendingPins(locale: Locale = DEFAULT_LOCALE): Promise<TrendingPin[]> {
  return localizePins(structuredClone(await trendingEnglish()), locale);
}

// The pins added most recently. A new pin expires the timeline tag, so this
// refreshes as pins are added rather than on a timer alone. Cached in English
// and translated after, like trendingPins above.
async function newPinsEnglish(): Promise<NewPin[]> {
  'use cache';
  cacheLife('minutes');
  cacheTag(TAGS.timeline);
  return loadNewPins();
}

export async function newPins(locale: Locale = DEFAULT_LOCALE): Promise<NewPin[]> {
  return localizePins(structuredClone(await newPinsEnglish()), locale);
}

// around opens the first page on a pin instead of now (the pin page's "To
// timeline").
export type TimelineCursor = { fromDateTime?: string | null; lastPinId?: number; around?: { dateTime: string; pinId: number } | null; initialSize?: number };

// hasFavorite, hasLike and myReaction are the only per-viewer fields a pin carries, and
// they are the reason a cached page used to be keyed by reader: every signed
// in person got a private copy of every cursor, to be told about the handful
// of pins they watch. The cached pages below are built with no viewer and
// drop the fields rather than answer them as false, so a card knows to ask
// (src/lib/client/watched.ts) instead of believing a shared page's no.
const NO_VIEWER = 0;

function withoutViewerState<T extends { pins: PinJson[] }>(page: T): T {
  page.pins.forEach((pin) => {
    delete pin.hasFavorite;
    delete pin.hasLike;
    delete pin.myReaction;
  });
  return page;
}

// A timeline page, plus the cursors for the pages either side of it and the
// confidence bar it was filtered by (null when the filter is off).
export async function timelinePage(
  cursor: TimelineCursor,
  createdWithin: string | null,
  locale: Locale = DEFAULT_LOCALE,
  timeZone = 'UTC',
): Promise<TimelinePage & { links: { previous?: string; next?: string }; minConfidence: number | null }> {
  'use cache';
  cacheLife('minutes');
  cacheTag(TAGS.timeline);

  const createdSince = createdWithin ? resolveCreatedSince({ created_within: createdWithin }) : null;
  const [pins, minConfidence] = await Promise.all([
    getTimeline({
      userId: NO_VIEWER,
      fromDateTime: cursor.fromDateTime,
      around: cursor.around,
      lastPinId: cursor.lastPinId,
      initialSize: cursor.initialSize,
      createdSince,
      timeZone,
    }),
    timelineMinConfidence(),
  ]);
  const range = pins.minMaxDateTimePin();
  const carry = createdSince ? `&created_since=${encodeURIComponent(createdSince.toISOString())}` : '';
  const links = range
    ? {
        previous: `?from_date_time=-${new Date(range.min.utcStartDateTime).toISOString()}&last_pin_id=${range.min.id}${carry}`,
        next: `?from_date_time=${new Date(range.max.utcStartDateTime).toISOString()}&last_pin_id=${range.max.id}${carry}`,
      }
    : {};
  const page = withoutViewerState({ ...toJson<TimelinePage>(pins), links, minConfidence });
  await localizePins(page.pins, locale);
  return page;
}

// One pin as its page shows it (no per-viewer fields). In English it is the
// pin as stored, which is also what the edit form must start from.
export async function pinById(id: number, locale: Locale = DEFAULT_LOCALE): Promise<PinJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  const { pin } = await Pin.queryById(id);
  if (!pin) return restaurantPreviewPin(id);
  const [json] = await localizePins([toJson<PinJson>(pin)], locale);
  return json;
}

// Non-English locales with a non-empty stored translation for this pin.
export async function pinTranslatedLocales(id: number): Promise<string[]> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return PinTranslation.translatedLocales(id);
}

// The website of the company a pin names, the organizer in its event markup.
// A company's links change about never, so this is kept a day.
export async function companyWebsite(companyId: number): Promise<string | null> {
  'use cache';
  cacheLife('days');
  return (await Company.getById(companyId))?.websiteUrl ?? null;
}

// Who performs at an event pin and how to get in, or null when nothing was
// read. Expired with the pin's page when a reading is stored.
export async function pinEventInfo(id: number): Promise<PinEventInfoJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return eventInfoForPin(id);
}

// The pin's capacity in megawatts, or null when none is recorded.
export async function pinPower(id: number): Promise<PinPowerJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return powerForPin(id);
}

// The pin's annual electricity use, or null when none is recorded.
export async function pinEnergy(id: number): Promise<PinEnergyJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return energyForPin(id);
}

// The pin's datacenter water, chip, footprint, cooling and generator stats.
export async function pinDatacenter(id: number): Promise<PinDatacenterJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return datacenterForPin(id);
}

// An AI model pin's training metrics (parameters, compute, hardware, time, dataset), or null.
export async function pinModelTraining(id: number): Promise<PinModelTrainingJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return modelTrainingForPin(id);
}

// How far the pin's information can move markets (score + reason), or null.
export async function pinMarketImpact(id: number): Promise<PinMarketImpactJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return marketImpactForPin(id);
}

// Chronopin's own prediction for a market-predicted pin (PinForecast): the call, its per-row odds column and evidence, or null.
export async function pinForecast(id: number): Promise<PinForecastJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return forecastForPin(id);
}

// The pin's dam height / storage / capacity figures (PinDam).
export async function pinDam(id: number): Promise<PinDamJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return damForPin(id);
}

// Why the project exists: the problem it solves.
export async function pinPurpose(id: number): Promise<PinPurposeJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return purposeForPin(id);
}

// Practical, sourced advice for the pin (PinProTip).
export async function pinProTips(id: number, locale: Locale = 'en'): Promise<PinProTipJson[]> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return proTipsForPin(id, locale);
}

// The pin's homes / rooms / seats / height / area / parking quantities.
export async function pinProject(id: number): Promise<PinProjectJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return projectForPin(id);
}

// The pin's mapped site outline and parts (campus, buildings, cooling, generators,
// substations), or null when none are traced.
export async function pinSiteShape(id: number): Promise<PinSiteShapeJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  const shape = await siteShapeForPin(id);
  return shape ? simplifyForDisplay(shape) : null;
}

// Whether the pin has a traced outline, without loading it (the page's map fetches it).
export async function pinHasSiteShape(id: number): Promise<boolean> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return hasSiteShape(id);
}

// The pin's hardware performance charts and tables, or null when none is recorded.
export async function pinPerf(id: number): Promise<PinPerfJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return perfForPin(id);
}

// The big-four contenders an awards pin lists, empty for any other pin.
// Tagged with the pin and its works' pins, so saving any of them redraws it.
export async function pinCandidates(id: number): Promise<PinCandidateJson[]> {
  'use cache';
  cacheLife('hours');
  const candidates = await candidatesForPin(id);
  // Each row shows its work pin's picture and title, so a change to one of
  // them redraws this page too.
  cacheTag(TAGS.pin(id), ...candidates.flatMap((c) => (c.work ? [TAGS.pin(c.work.id)] : [])));
  return candidates;
}

// The competing products a product pin lists, empty for any other pin. Tagged
// with the pin and its rivals' pins, so saving any of them redraws it.
export async function pinCompetitors(id: number): Promise<PinCompetitorJson[]> {
  'use cache';
  cacheLife('hours');
  const competitors = await competitorsForPin(id);
  cacheTag(TAGS.pin(id), ...competitors.flatMap((c) => (c.pin ? [TAGS.pin(c.pin.id)] : [])));
  return competitors;
}

// A game's maturity rating and platforms, or null when none were read.
export async function pinGameInfo(id: number): Promise<PinGameInfoJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return gameInfoForPin(id);
}

// A product's published sales figures, newest first (empty when none).
export async function pinSales(id: number): Promise<PinSalesJson[]> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return salesForPin(id);
}

// The Steam apps a game pin charts players for (empty when none).
export async function pinSteamApps(id: number): Promise<SteamApp[]> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return steamAppsForPin(id);
}

// A consumable pin's taste profile, or null when it has none.
export async function pinTaste(id: number): Promise<PinTasteJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return tasteForPin(id);
}

// A vehicle pin's car performance rubric, or null when it has none.
export async function pinCarPerf(id: number): Promise<PinCarPerfJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return carPerfForPin(id);
}

// A video game pin's rubric (relative to its release year), or null when it has none.
export async function pinGamePerf(id: number): Promise<PinGamePerfJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return gamePerfForPin(id);
}

// A gasoline car pin's performance rubric, or null when it has none.
export async function pinGasCarPerf(id: number): Promise<PinGasCarPerfJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return gasCarPerfForPin(id);
}

// An airliner variant pin's rubric, or null when it has none.
export async function pinAircraftPerf(id: number): Promise<PinAircraftPerfJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return aircraftPerfForPin(id);
}

// An AI video model pin's rubric, or null when it has none.
export async function pinVideoPerf(id: number): Promise<PinVideoPerfJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return videoPerfForPin(id);
}

// A language model pin's rubric, or null when it has none.
export async function pinLlmPerf(id: number): Promise<PinLlmPerfJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return llmPerfForPin(id);
}

// The vendor health (uptime + any ongoing outage) behind an AI model pin, or null
// when the title names no tracked service or the pin is not the latest generally released model of its thread. Short-lived so an outage shows within minutes.
export async function pinServiceStatus(id: number, title: string, isModel = true): Promise<ServiceStatusJson | null> {
  'use cache';
  cacheLife('minutes');
  cacheTag(TAGS.pin(id));
  // A model pin shows it only while it is the latest release of its thread; a product pin of a
  // tracked service (Cursor's and Antigravity's launches) shows the service's live health on every pin.
  if (!isModel) return PRODUCT_STATUS_TITLE.test(title) ? serviceStatusForTitle(title) : null;
  return (await isLatestRelease(id)) ? serviceStatusForTitle(title) : null;
}

// A restaurant pin's dining rubric, or null when it has none.
export async function pinDining(id: number): Promise<PinDiningJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return diningForPin(id);
}

// A hotel pin's hotel rubric, or null when it has none.
export async function pinHotel(id: number): Promise<PinHotelJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return hotelForPin(id);
}

// A pin's independent critic reviews (a game, a film, an album), or null when it has none.
export async function pinCriticReviews(id: number): Promise<PinCriticReviewsJson | null> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return criticReviewsForPin(id);
}

// All alternate titles, native names, translations and aliases for a pin.
export async function pinAlternateNames(id: number): Promise<AlternateNameJson[]> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return alternateNamesForPin(id);
}

// Tagged with every pin in the thread, so a change to any of them - a
// response posted or moved (its parent's tag is invalidated too) or marked a
// subthread (Pin.subthread) - redraws it.
export async function threadPins(id: number, locale: Locale = DEFAULT_LOCALE): Promise<PinJson[]> {
  'use cache';
  cacheLife('hours');
  const pins = toJson<PinJson[]>((await Pins.getThreadPins(id)).pins);
  cacheTag(TAGS.pin(id), ...pins.map((p) => TAGS.pin(p.id)));
  return localizePins(pins, locale);
}

// The company tree when this pin is a company's hub pin, else null. Tagged
// with the hub pin and every pin the tree lists, so changing any of them redraws it.
export async function pinCompanyHub(id: number): Promise<CompanyHubJson | null> {
  'use cache';
  cacheLife('hours');
  const hub = await hubCompanyOfPin(id);
  if (!hub) return null;
  const tree = await companyHubTree(hub.companyId, hub.companyName);
  const pinIds = (products: CompanyHubJson['products']): number[] => products.flatMap((p) => [...p.pins.map((x) => x.id), ...pinIds(p.children)]);
  cacheTag(TAGS.pin(id), ...pinIds(tree.products).map((n) => TAGS.pin(n)));
  return tree;
}

// The pins in a pin's confirmed duplicate group, itself included, best ranked
// first. Every member's tag is invalidated when the group changes.
export async function duplicateGroupPins(id: number, group: number[], locale: Locale = DEFAULT_LOCALE): Promise<PinJson[]> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  const pins = toJson<PinJson[]>((await Pins.queryByIds(group)).pins);
  return localizePins(pins.sort(compareDuplicateRank), locale);
}

// What changed on a pin after it was posted, newest first, for its Updates
// pane. The text a rewrite replaced is sanitized here, as the pin's own is.
export async function pinUpdates(id: number): Promise<PinUpdateJson[]> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  const updates = await PinUpdate.forPin(id);
  return updates.map((update) => ({
    ...update,
    changes: update.changes.map(updateChange),
  }));
}

// A change as the pane gets it. The text fields carry the word diff of what
// they said then and now instead of the whole of both; a rewrite with nothing
// to compare (no earlier text) keeps its sanitized before.
function updateChange(change: PinChange): PinChange {
  if (change.field !== 'title' && change.field !== 'description' && change.field !== 'longFormSummary') return change;
  const long = change.field !== 'title';
  const was = plainText(change.before);
  const now = plainText(change.after);
  if (was && now) {
    const diff = diffWithContext(wordDiff(was, now));
    return long ? { ...change, before: null, after: null, diff } : { ...change, diff };
  }
  return long ? { ...change, before: change.before && safeHtml(change.before), after: null } : change;
}

// Pins like this one, by what they share with it: tags, then company, then the
// nearer date (Pins.relatedIds). Plain indexed reads: the semantic search this
// replaced stalled the page for minutes when its service did.
export async function relatedPins(id: number, locale: Locale = DEFAULT_LOCALE): Promise<PinJson[]> {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  const ids = await Pins.relatedIds(id, 12);
  if (!ids.length) return [];
  const { pins } = await Pins.queryByIds(ids);
  // The pins are read in date order; put them back in the order of likeness.
  const rank = new Map(ids.map((pinId, i) => [pinId, i]));
  const ordered = pins.slice().sort((a, b) => (rank.get(a.id) ?? 0) - (rank.get(b.id) ?? 0));
  return localizePins(toJson<PinJson[]>(ordered), locale);
}

// The sort and filters a search page's URL names: spans as the sliders set them.
// timeZone: the viewer's, for a query whose days depend on it (date:,
// posted:), else UTC so every zone shares the cached results.
export type SearchView = { sort: SearchSort; posted: string | null; past: string | null; future: string | null; predicted?: boolean; timeZone: string };

// The first page of a search, and the links on to later ones.
export async function searchPage(
  query: string,
  userId: number | null,
  onlyWatched: boolean,
  view: SearchView,
  locale: Locale = DEFAULT_LOCALE,
): Promise<SearchPage & { error?: string; watchVersion?: string }> {
  view = { ...view, timeZone: zoneFor(query, view.timeZone) };
  // Watched results are one person's list and must change the moment they
  // watch or unwatch a pin, so they skip the shared, briefly stale cache.
  // seen:no is one reader's history, so it skips the shared cache too.
  const unseen = !!userId && parseSearchQuery(query).unseen;
  if (unseen && !onlyWatched) {
    const page = await runSearch(query, userId, false, view);
    await localizePins(page.pins, locale);
    return page;
  }
  if (!onlyWatched || !userId) return cachedSearch(query, view, locale);
  // watchVersion keys the results on the page: Next keeps a page left for
  // another mounted but hidden, so without it coming back to Watched after
  // watching a pin elsewhere showed the list as it was.
  const [page, watchVersion] = await Promise.all([runSearch(query, userId, true, view), Favorite.listVersion(userId)]);
  await localizePins(page.pins, locale);
  return { ...page, watchVersion };
}

// Built with no viewer, so one entry serves everyone rather than one per
// signed-in reader; the cards ask who watches what.
async function cachedSearch(query: string, view: SearchView, locale: Locale) {
  'use cache';
  cacheLife('minutes');
  cacheTag(TAGS.timeline, TAGS.industryForecasts);
  const page = withoutViewerState(await runSearch(query, NO_VIEWER, false, view));
  await localizePins(page.pins, locale);
  return page;
}

async function runSearch(query: string, userId: number | null, onlyWatched: boolean, view: SearchView): Promise<SearchPage & { error?: string }> {
  const params = new URLSearchParams({ q: query, sort: view.sort });
  if (onlyWatched) params.set('f', 'watch');
  if (onlyWatched && view.predicted === false) params.set('predicted', '0');
  params.set('tz', view.timeZone);
  if (view.posted) params.set('created_within', view.posted);
  if (view.past) params.set('start_past', view.past);
  if (view.future) params.set('start_future', view.future);
  try {
    const { pins, links } = await searchPinsPage(readSearchRequest(params, userId));
    return { ...toJson<SearchPage>(pins), links };
  } catch (err) {
    return { pins: [], links: {}, error: (err as Error).message };
  }
}

// The viewer's zone if the query's days depend on it, else UTC: one cache
// entry for every zone whenever the zone makes no difference.
function zoneFor(query: string, timeZone: string): string {
  return dependsOnZone(parseSearchQuery(query)) ? timeZone : 'UTC';
}

// The tag cloud: the most used tags on the timeline (under its posted-within
// span) or in a search's results. Cached for everyone, since the tags carry
// nothing per viewer; the Watch list is read per request.
// The panel shows TAG_CLOUD_SIZE; its expanded cloud asks for up to TAG_CLOUD_MAX.
export const TAG_CLOUD_SIZE = 60;
export const TAG_CLOUD_MAX = 200;

// The tag cloud's counts. A cold read scores every pin's confidence (~1.3s on
// production), so they are kept for hours: a pin change still refreshes them
// behind the scenes (TAGS.timeline, 'max'), and 'minutes' let them expire
// after an idle hour, which a quiet site mostly is, so most clouds waited.
export async function timelineTagCounts(created: CreatedQuery, limit = TAG_CLOUD_SIZE): Promise<TagCount[]> {
  'use cache';
  // Include reserved predicted filter
  cacheLife('hours');
  cacheTag(TAGS.timeline);
  return Pins.countTimelineTags(resolveCreatedSince(created), await timelineMinConfidence(), limit);
}

// The places the timeline's pins stand in (countries and cities), for the
// tag cloud's map view. Kept for hours, as the tags are.
export async function timelinePlaceCounts(created: CreatedQuery, limit = TAG_CLOUD_SIZE) {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.timeline);
  return Pins.countTimelinePlaces(resolveCreatedSince(created), await timelineMinConfidence(), limit);
}

export async function searchPageTagCounts(
  query: string,
  userId: number | null,
  onlyWatched: boolean,
  created: CreatedQuery,
  timeZone: string,
  limit = TAG_CLOUD_SIZE,
  related = false,
): Promise<TagCount[]> {
  if (userId && !onlyWatched && parseSearchQuery(query).unseen) {
    return searchTagCounts(query, limit, { userId, onlyWatched: false, timeZone: zoneFor(query, timeZone), createdSince: resolveCreatedSince(created), related });
  }
  if (related) return cachedRelatedTagCounts(joinSearchQuery(splitSearchQuery(query)), created, zoneFor(query, timeZone), limit, userId, onlyWatched);
  // The counts leave out the terms the cloud writes (searchTagCounts), so they
  // are cached without them too: every pick in the cloud then reads the same
  // counts, rather than a snapshot of its own taken minutes apart, whose
  // drift would lay the whole cloud out again.
  const counted = joinSearchQuery(splitSearchQuery(query).filter((part) => part.kind !== 'term' || !CLOUD_FIELDS.has(part.field)));
  const zone = zoneFor(counted, timeZone);
  return onlyWatched && userId
    ? searchTagCounts(counted, limit, { userId, onlyWatched: true, timeZone: zone, createdSince: resolveCreatedSince(created) })
    : cachedTagCounts(counted, created, zone, limit);
}
// Kept for an hour: the tags that come with a search as it stands.
async function cachedRelatedTagCounts(query: string, created: CreatedQuery, timeZone: string, limit: number, userId: number | null, onlyWatched: boolean): Promise<TagCount[]> {
  'use cache';
  cacheTag(TAGS.timeline);
  try {
    const watched = onlyWatched && userId ? { userId, onlyWatched: true } : { userId: null, onlyWatched: false };
    const counts = await withTagCountSlot(() => searchTagCounts(query, limit, { ...watched, timeZone, createdSince: resolveCreatedSince(created), related: true }));
    cacheLife('hours');
    return counts;
  } catch (error) {
    if (!(error instanceof TagCountBusy)) throw error;
    cacheLife('seconds');
    return [];
  }
}
const CLOUD_FIELDS = new Set(['tag', 'category', 'confidence']);

// Kept for hours, as timelineTagCounts is.
async function cachedTagCounts(query: string, created: CreatedQuery, timeZone: string, limit: number): Promise<TagCount[]> {
  'use cache';
  cacheTag(TAGS.timeline);
  try {
    const counts = await withTagCountSlot(() => searchTagCounts(query, limit, { userId: null, onlyWatched: false, timeZone, createdSince: resolveCreatedSince(created) }));
    cacheLife('hours');
    return counts;
  } catch (error) {
    // An uncached count turned away (tagCountGate): no cloud for now. Caught
    // here, not by the caller: an error thrown out of a 'use cache' function
    // is rebuilt on the way out, so `instanceof TagCountBusy` no longer
    // matched and the route answered 500 (the 2026-10-28 deploy warm-up). The
    // empty answer is kept for seconds only, so the cloud returns once the load drops.
    if (!(error instanceof TagCountBusy)) throw error;
    cacheLife('seconds');
    return [];
  }
}

export async function pinComments(id: number) {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  const { default: Comment } = await import('../model/comment');
  return toJson<import('@/lib/types').CommentJson[]>(await Comment.getByPinId(id));
}

// The industry forecast panels a pin's tags and categories file it under.
export async function pinIndustries(id: number, names: string[], title?: string | null) {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id), TAGS.industryForecasts);
  return forecastSlugsForNames(names, 'pin', title);
}

// A factory capability profile; missing axes remain explicit research gaps.
export async function pinFactory(id: number) {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id));
  return factoryForPin(id);
}

// Curated restaurant menu & visit details for a Food pin's source URL, cached
// and invalidated together via TAGS.restaurantContent + TAGS.pin(id).
export async function pinRestaurantData(id: number, sourceUrl: string) {
  'use cache';
  cacheLife('hours');
  cacheTag(TAGS.pin(id), TAGS.restaurantContent);
  const { restaurantPinDataFor } = await import('./restaurantContent');
  return restaurantPinDataFor(sourceUrl);
}

export type PinEnrichmentBundle = {
  updates: PinUpdateJson[];
  eventInfo: PinEventInfoJson | null;
  power: PinPowerJson | null;
  energy: PinEnergyJson | null;
  datacenter: PinDatacenterJson | null;
  project: PinProjectJson | null;
  purpose: PinPurposeJson | null;
  proTips: PinProTipJson[];
  dam: PinDamJson | null;
  marketImpact: PinMarketImpactJson | null;
  forecast: PinForecastJson | null;
  hasSiteShape: boolean;
  perf: PinPerfJson | null;
  gameInfo: PinGameInfoJson | null;
  sales: PinSalesJson[];
  taste: PinTasteJson | null;
  carPerf: PinCarPerfJson | null;
  gasCarPerf: PinGasCarPerfJson | null;
  gamePerf: PinGamePerfJson | null;
  aircraftPerf: PinAircraftPerfJson | null;
  videoPerf: PinVideoPerfJson | null;
  llmPerf: PinLlmPerfJson | null;
  modelTraining: PinModelTrainingJson | null;
  dining: PinDiningJson | null;
  factory: Awaited<ReturnType<typeof factoryForPin>>;
  hotel: PinHotelJson | null;
  criticReviews: PinCriticReviewsJson | null;
  candidates: PinCandidateJson[];
  competitors: PinCompetitorJson[];
  alternateNames: AlternateNameJson[];
  steamApps: SteamApp[];
};

export const EMPTY_PIN_ENRICHMENT: PinEnrichmentBundle = {
  updates: [],
  eventInfo: null,
  power: null,
  energy: null,
  datacenter: null,
  project: null,
  purpose: null,
  proTips: [],
  dam: null,
  marketImpact: null,
  forecast: null,
  hasSiteShape: false,
  perf: null,
  gameInfo: null,
  sales: [],
  taste: null,
  carPerf: null,
  gasCarPerf: null,
  gamePerf: null,
  aircraftPerf: null,
  videoPerf: null,
  llmPerf: null,
  modelTraining: null,
  dining: null,
  factory: null,
  hotel: null,
  criticReviews: null,
  candidates: [],
  competitors: [],
  alternateNames: [],
  steamApps: [],
};

// Consolidates 31 cold pin-page enrichment lookups into a single indexed
// presence probe SQL query (1 pool checkout, <1 ms), loading rows only for the
// 1-3 domain tables actually populated on this pin, and storing a single
// 'use cache' entry instead of ~30 null entries per pin.
export async function pinEnrichmentBundle(
  id: number,
  locale: Locale = 'en',
  { gaming = false }: { gaming?: boolean } = {},
): Promise<PinEnrichmentBundle> {
  'use cache';
  cacheLife('hours');
  const [present] = await db.query<{
    updates: boolean;
    eventInfo: boolean;
    power: boolean;
    energy: boolean;
    datacenter: boolean;
    project: boolean;
    purpose: boolean;
    proTips: boolean;
    dam: boolean;
    marketImpact: boolean;
    forecast: boolean;
    hasSiteShape: boolean;
    perf: boolean;
    gameInfo: boolean;
    sales: boolean;
    taste: boolean;
    carPerf: boolean;
    gasCarPerf: boolean;
    gamePerf: boolean;
    aircraftPerf: boolean;
    videoPerf: boolean;
    llmPerf: boolean;
    modelTraining: boolean;
    dining: boolean;
    factory: boolean;
    hotel: boolean;
    criticReviews: boolean;
    candidates: boolean;
    competitors: boolean;
    steamApps: boolean;
  }>(
    `SELECT
       EXISTS (SELECT 1 FROM "PinUpdate" WHERE "pinId" = $1) AS "updates",
       EXISTS (SELECT 1 FROM "PinEventInfo" WHERE "pinId" = $1) AS "eventInfo",
       EXISTS (SELECT 1 FROM "PinPower" WHERE "pinId" = $1) AS "power",
       EXISTS (SELECT 1 FROM "PinEnergy" WHERE "pinId" = $1) AS "energy",
       EXISTS (SELECT 1 FROM "PinDatacenter" WHERE "pinId" = $1) AS "datacenter",
       EXISTS (SELECT 1 FROM "PinProject" WHERE "pinId" = $1) AS "project",
       EXISTS (SELECT 1 FROM "PinPurpose" WHERE "pinId" = $1) AS "purpose",
       EXISTS (SELECT 1 FROM "PinProTip" WHERE "pinId" = $1) AS "proTips",
       EXISTS (SELECT 1 FROM "PinDam" WHERE "pinId" = $1) AS "dam",
       EXISTS (SELECT 1 FROM "PinMarketImpact" WHERE "pinId" = $1) AS "marketImpact",
       EXISTS (SELECT 1 FROM "PinForecast" WHERE "pinId" = $1) AS "forecast",
       EXISTS (SELECT 1 FROM "PinSiteShape" WHERE "pinId" = $1) AS "hasSiteShape",
       EXISTS (SELECT 1 FROM "PinPerf" WHERE "pinId" = $1) AS "perf",
       ($2::boolean AND EXISTS (SELECT 1 FROM "PinGameInfo" WHERE "pinId" = $1)) AS "gameInfo",
       EXISTS (SELECT 1 FROM "PinSales" WHERE "pinId" = $1) AS "sales",
       EXISTS (SELECT 1 FROM "PinTaste" WHERE "pinId" = $1) AS "taste",
       EXISTS (SELECT 1 FROM "PinCarPerf" WHERE "pinId" = $1) AS "carPerf",
       EXISTS (SELECT 1 FROM "PinGasCarPerf" WHERE "pinId" = $1) AS "gasCarPerf",
       ($2::boolean AND EXISTS (SELECT 1 FROM "PinGamePerf" WHERE "pinId" = $1)) AS "gamePerf",
       EXISTS (SELECT 1 FROM "PinAircraftPerf" WHERE "pinId" = $1) AS "aircraftPerf",
       EXISTS (SELECT 1 FROM "PinVideoPerf" WHERE "pinId" = $1) AS "videoPerf",
       EXISTS (SELECT 1 FROM "PinLlmPerf" WHERE "pinId" = $1) AS "llmPerf",
       EXISTS (SELECT 1 FROM "PinModelTraining" WHERE "pinId" = $1) AS "modelTraining",
       EXISTS (SELECT 1 FROM "PinDining" WHERE "pinId" = $1) AS "dining",
       EXISTS (SELECT 1 FROM "PinFactory" WHERE "pinId" = $1) AS "factory",
       EXISTS (SELECT 1 FROM "PinHotel" WHERE "pinId" = $1) AS "hotel",
       EXISTS (SELECT 1 FROM "PinCriticReview" WHERE "pinId" = $1) AS "criticReviews",
       EXISTS (SELECT 1 FROM "PinCandidate" WHERE "pinId" = $1) AS "candidates",
       EXISTS (SELECT 1 FROM "PinCompetitor" WHERE "pinId" = $1) AS "competitors",
       ($2::boolean AND EXISTS (SELECT 1 FROM "PinSteamApp" WHERE "pinId" = $1)) AS "steamApps"`,
    [id, gaming],
  );
  if (!present) {
    cacheTag(TAGS.pin(id));
    return EMPTY_PIN_ENRICHMENT;
  }

  const [
    rawUpdates,
    eventInfo,
    power,
    energy,
    datacenter,
    project,
    purpose,
    proTips,
    dam,
    marketImpact,
    forecast,
    perf,
    gameInfo,
    sales,
    taste,
    carPerf,
    gasCarPerf,
    gamePerf,
    aircraftPerf,
    videoPerf,
    llmPerf,
    modelTraining,
    dining,
    factory,
    hotel,
    criticReviews,
    candidates,
    competitors,
    alternateNames,
    steamApps,
  ] = await Promise.all([
    present.updates ? PinUpdate.forPin(id) : Promise.resolve([]),
    present.eventInfo ? eventInfoForPin(id) : Promise.resolve(null),
    present.power ? powerForPin(id) : Promise.resolve(null),
    present.energy ? energyForPin(id) : Promise.resolve(null),
    present.datacenter ? datacenterForPin(id) : Promise.resolve(null),
    present.project ? projectForPin(id) : Promise.resolve(null),
    present.purpose ? purposeForPin(id) : Promise.resolve(null),
    present.proTips ? proTipsForPin(id, locale) : Promise.resolve([]),
    present.dam ? damForPin(id) : Promise.resolve(null),
    present.marketImpact ? marketImpactForPin(id) : Promise.resolve(null),
    present.forecast ? forecastForPin(id) : Promise.resolve(null),
    present.perf ? perfForPin(id) : Promise.resolve(null),
    present.gameInfo ? gameInfoForPin(id) : Promise.resolve(null),
    present.sales ? salesForPin(id) : Promise.resolve([]),
    present.taste ? tasteForPin(id) : Promise.resolve(null),
    present.carPerf ? carPerfForPin(id) : Promise.resolve(null),
    present.gasCarPerf ? gasCarPerfForPin(id) : Promise.resolve(null),
    present.gamePerf ? gamePerfForPin(id) : Promise.resolve(null),
    present.aircraftPerf ? aircraftPerfForPin(id) : Promise.resolve(null),
    present.videoPerf ? videoPerfForPin(id) : Promise.resolve(null),
    present.llmPerf ? llmPerfForPin(id) : Promise.resolve(null),
    present.modelTraining ? modelTrainingForPin(id) : Promise.resolve(null),
    present.dining ? diningForPin(id) : Promise.resolve(null),
    present.factory ? factoryForPin(id) : Promise.resolve(null),
    present.hotel ? hotelForPin(id) : Promise.resolve(null),
    present.criticReviews ? criticReviewsForPin(id) : Promise.resolve(null),
    present.candidates ? candidatesForPin(id) : Promise.resolve([]),
    present.competitors ? competitorsForPin(id) : Promise.resolve([]),
    alternateNamesForPin(id),
    present.steamApps ? steamAppsForPin(id) : Promise.resolve([]),
  ]);

  cacheTag(
    TAGS.pin(id),
    ...candidates.flatMap((c) => (c.work ? [TAGS.pin(c.work.id)] : [])),
    ...competitors.flatMap((c) => (c.pin ? [TAGS.pin(c.pin.id)] : [])),
  );

  const updates = rawUpdates.map((update) => ({
    ...update,
    changes: update.changes.map(updateChange),
  }));

  return {
    updates,
    eventInfo,
    power,
    energy,
    datacenter,
    project,
    purpose,
    proTips,
    dam,
    marketImpact,
    forecast,
    hasSiteShape: present.hasSiteShape,
    perf,
    gameInfo,
    sales,
    taste,
    carPerf,
    gasCarPerf,
    gamePerf,
    aircraftPerf,
    videoPerf,
    llmPerf,
    modelTraining,
    dining,
    factory,
    hotel,
    criticReviews,
    candidates,
    competitors,
    alternateNames,
    steamApps,
  };
}
