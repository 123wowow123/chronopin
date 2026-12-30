// The tools a daily job's model works with, one list for both drivers: the
// API driver hands them to the Messages API (./drivers/api.ts), the session
// driver serves them to a headless Claude Code over MCP
// (scripts/jobs/mcp.ts). docs/okf/scraping/daily-jobs.md#tools says which
// is for what.
//
// Only what Claude cannot do natively is a tool. Web search, reading a page
// or a PDF, and looking at a picture are the model's own (web_search and
// web_fetch on the API, WebSearch and WebFetch in Claude Code). What is here
// is the app's data, the app's writes, and the parts of the scrape pipeline
// the model has no equivalent of: a headless Chrome for pages a plain fetch
// cannot read, the whole scrape (media top-up, screen extras, metadata), and
// the image processor that says whether a picture repeats one a pin has.

import { readFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { mediumID } from '@/lib/appConfig';
import { newPinFlags } from '@/lib/newPinFlags';
import { CATEGORIES } from '@/lib/categories';
import * as db from '../db';
import { inspectImage } from '../image';
import { hashDistance, NEAR_DUPLICATE_DISTANCE } from '../imageHash';
import JobRun from '../model/jobRun';
import Medium, { imageHashOf } from '../model/medium';
import DailyHoroscope from '../model/dailyHoroscope';
import HolidayAd from '../model/holidayAd';
import { dayKeyIn } from '@/lib/format';
import PinAd from '../model/pinAd';
import ProductAd from '../model/productAd';
import { stockMovieMerchandise } from '../movieMerchandise';
import { backfillHistoricalRecords, syncAllRecords } from '../services/predictionRecords';
import Products from '../model/products';
import { timelineMinConfidence } from '../services/timeline';
import { PRODUCT_SHELVES, SHELF_SIZE } from '@/lib/products';
import PinRevisit from '../model/pinRevisit';
import { MIN_AD_RATING, MIN_AD_REVIEWS, MIN_HOLIDAY_AD_RATING, MIN_HOLIDAY_AD_REVIEWS } from '@/lib/adQuality';
import PinSentiment, { shortHash } from '../model/pinSentiment';
import Comment from '../model/comment';
import { clampSentiment, PIN_SENTIMENT_PROMPT } from '../extract/pinSentiment';
import { COMMENT_SENTIMENT_PROMPT } from '../extract/sentiment';
import { expirePinPage, invalidateTimeline } from '../services/cache';
import { fetchSourceText } from '../scrape/sourceText';
import { combineReading, describeEvent, describeReading, EVENT_INFO_PROMPT, EVENT_INFO_SCHEMA, eventPins, pagesForReading, readEventPages, type PageRead } from '../eventInfo';
import { markEventChecked, saveEventInfo } from '../model/pinEventInfo';
import { hasEventInfo } from '@/lib/eventInfo';
import { CURATORS } from './curators';
import { checkPinHealth, pinsToCheck } from './health';
import log from '../util/log';
import { filingBatches, importTrades, prodPeopleByName, recentFilings } from '../services/personTradesImport';
import { checkTickerAlerts } from '../services/tickerAlerts';
import { importCampaigns } from '../services/personCampaignsImport';
import PersonCampaign from '../model/personCampaign';
import { getCampaignRefreshDeadline, setCampaignRefreshDeadline } from '../model/appSetting';
import { campaignRefreshDue, cycleOf } from '@/lib/campaigns';
import { pushOutcomePhotos, pushPinSales, personCampaignsRequest, personTradesRequest, tickerAlertsRequest, traderPositionsRequest, sponsoredTranslationRequest, createPin, getPin, localForecastCopy, prodBase, prodForecastCandidates, prodHoroscopeSource, saveProdForecast, pushEventInfo, pushHoroscope, pushModelPerf, pushProductBlurb, pushSentiment, scrapeUrl, updatePin, type PinPatch } from './pinApi';
import * as signals from './signals';
import { syncMonthlyOilCommodities } from './commodityOil';
import { marketCandidates } from './markets';
import { modelScores } from './modelScores';
import { modelPerformanceUpdate, modelRubricGaps } from './modelRubrics';
import { saveModelTraining } from '../model/pinModelTraining';
import { TRAINING_BASES } from '@/lib/modelTraining';
import { competitorGaps } from './productCompetitors';
import { buildFactoryProfile, factoryEvidenceProblem, factoryGaps } from './factoryProfiles';
import { saveFactory } from '../model/pinFactory';
import { competitorsProblem, saveCompetitors } from '../model/pinCompetitor';
import { saveCompetitorPictures } from '../model/competitorPicture';
import { ACTIONS, INSTRUMENTS, TRADER_SOURCES } from '@/lib/traders';
import TraderPosition from '../model/traderPosition';
import { saveOutlook, saveWeekForecastItems, stockOutlookEvidence } from './stockOutlook';
import { addPosition } from '../services/traders';
import { impactCandidates, saveMarketImpact } from '../model/pinMarketImpact';
import { forecastCandidates, saveForecast } from '../model/pinForecast';
import { parseForecast } from '@/lib/pinForecast';
import { salesStatus, savePinSales } from './productSales';
import { photoGaps } from './outcomePhotos';
import { photosProblem, savePhotosPartial } from '../model/pinOutcomePhoto';
import { forecastStatus, refreshBtos, refreshOrnnGpuPrices, refreshRampTokens, saveResearched } from './industryForecasts';
import { pendingReviewSentiment, REVIEW_SENTIMENT_PROMPT, saveReviewSentiments } from './reviewSentiment';
import { reviewResearchGaps, saveResearchedReviews } from './reviewResearch';
import type { ReviewTable } from '@/lib/pinReviews';
import { llmPerfProblem, saveLlmPerf } from '../model/pinLlmPerf';
import { saveVideoPerf, videoPerfProblem } from '../model/pinVideoPerf';
import { savePerf } from '../model/pinPerf';
import { predictedPins } from './threadPredicted';
import { predictedDateChecks } from './predictedDates';
import { DUPLICATE_BATCH, DUPLICATE_DECISIONS, MAX_DUPLICATE_BATCH, decideDuplicate, duplicateBatch, type DuplicateDecision } from './duplicateCleanup';
import { syncProductLifecycle } from './productLifecycle';
import { NEW_PIN_DAYS, syncSteamPlayers } from './steamPlayers';
import { trendCandidates } from './trends';
import { syncStorms } from './stormTracks';
import { jobStormTransport } from './stormTransport';

export type JobContext = {
  runId: number;
  jobId: string;
  maxNewPins: number;
  // null: no limit on pin updates.
  maxUpdates: number | null;
  created: number;
  updated: number;
  // When this job last finished a run, for "since the last run".
  since: Date | null;
};

type Schema = { type: 'object'; properties: Record<string, unknown>; required?: string[]; additionalProperties?: boolean };

export type JobTool = {
  name: string;
  description: string;
  input_schema: Schema;
  run: (input: Record<string, any>, ctx: JobContext) => Promise<unknown>;
};

// A tool result the model can read in one go.
export const MAX_RESULT_CHARS = 40000;
const PAGE_CHARS = 30000;

export const OKF_ROOT = path.join(process.cwd(), 'docs', 'okf');

const int = (value: unknown, fallback: number, min: number, max: number) => {
  const n = Number(value);
  return Number.isInteger(n) ? Math.min(max, Math.max(min, n)) : fallback;
};

const str = (description: string) => ({ type: 'string', description });
const num = (description: string) => ({ type: 'integer', description });
const obj = (properties: Record<string, unknown> = {}, required: string[] = []): Schema => ({ type: 'object', properties, required, additionalProperties: false });

async function act(ctx: JobContext, action: { tool: string; pinId?: number; title?: string; detail: string }) {
  await JobRun.addAction(ctx.runId, { at: new Date().toISOString(), ...action });
}

// The OKF page at a path under docs/okf, or its sections that mention
// `search`. Nothing outside the folder is readable.
export async function readOkf(relative: string, search?: string, offset = 0) {
  const file = path.resolve(OKF_ROOT, relative.replace(/^docs\/okf\//, ''));
  if (!file.startsWith(OKF_ROOT + path.sep) || !file.endsWith('.md')) throw new Error('Only .md pages under docs/okf can be read');
  const text = await readFile(file, 'utf8');
  if (search) {
    const needle = search.toLowerCase();
    const sections = text.split(/\n(?=#{1,3} )/).filter((s) => s.toLowerCase().includes(needle));
    return { path: relative, matchingSections: sections.length, text: sections.join('\n\n').slice(0, PAGE_CHARS) };
  }
  return { path: relative, length: text.length, offset, text: text.slice(offset, offset + PAGE_CHARS) };
}

// The eventInfo task re-reads a pin's pages at most this often, so the two
// news runs a day read each pin once a day; and shows this much of each page.
const EVENT_INFO_HOURS = 20;
const EVENT_INFO_PAGE_CHARS = 3000;

// The pages pending_event_info handed out, by pin, so record_event_info can
// hold an answer to the links those pages actually carry. Kept per process:
// one run's tools all run in one (the app, or the session driver's MCP server).
function eventPagesRead(): Map<number, PageRead[]> {
  const g = globalThis as unknown as { __chronopinEventPages?: Map<number, PageRead[]> };
  return (g.__chronopinEventPages ??= new Map());
}

export const TOOLS: JobTool[] = [
  // --- What the app knows -------------------------------------------------
  {
    name: 'category_coverage',
    description: `Every category's live pins: in total, ahead of today, in the next 90 and 365 days, thinnest future first. A category with a past and no future is the one that needs pins. The fixed category list is: ${CATEGORIES.join(', ')}.`,
    input_schema: obj(),
    run: () => signals.categoryCoverage(),
  },
  {
    name: 'trending_categories',
    description: 'Pin-page opens per category over the last `days` (default 7) against the days before, most opened first, with each one\'s future pin count.',
    input_schema: obj({ days: num('Window in days, 1-60') }),
    run: (input) => signals.trendingCategories(int(input.days, 7, 1, 60)),
  },
  {
    name: 'most_viewed_pins',
    description: 'The most opened pins of the last `days` (default 7): what readers are looking at inside the trending categories.',
    input_schema: obj({ days: num('Window in days, 1-60') }),
    run: (input) => signals.mostViewedPins(int(input.days, 7, 1, 60)),
  },
  {
    name: 'google_trends',
    description:
      "Google Trends' daily trending searches across geographies, scored for whether the news behind each term points at a dated event, with coveredByPin when a pin already has it. About 3% of terms are pinnable events; most are same-day sport, lotteries or names. Set includeNoise to see everything.",
    input_schema: obj({ geos: { type: 'array', items: { type: 'string' }, description: 'Two-letter country codes; default ten large markets' }, includeNoise: { type: 'boolean' } }),
    run: async (input) => {
      const { total, candidates } = await trendCandidates({ geos: Array.isArray(input.geos) && input.geos.length ? input.geos.slice(0, 15) : undefined, all: !!input.includeNoise });
      return { termsRead: total, candidates: candidates.slice(0, 40).map((c) => ({ ...c, news: c.news.slice(0, 3) })) };
    },
  },
  {
    name: 'prediction_markets',
    description:
      "What Kalshi and Polymarket are betting on: interesting is top high-volume and noteworthy events being predicted across politics, technology, space, economics, championships and culture; thisWeek is events resolving in the next `days` (default 7); newlyListed is events listed since the last run resolving later. Each candidate has its odds, dollars traded, close time, and coveredByPin when an existing pin cites the market. Includes monthly Brent and WTI commodity contracts. Use these to create predicted pins (tagged 'Predicted', dateConfidence 'estimated' at predicted event start, odds and volume quoted, and threaded to parent pins via parentId where available). Reads about 50 pages, so call it once a run.",
    input_schema: obj({ days: num('Window in days, 1-14'), limit: num('At most this many per list, default 30'), minVolume: num('Dollars traded, default 10000') }),
    run: (input, ctx) =>
      marketCandidates({ days: int(input.days, 7, 1, 14), limit: int(input.limit, 30, 1, 60), minVolume: int(input.minVolume, 10_000, 0, 10_000_000), since: ctx.since }),
  },
  {
    name: 'oil_commodity_markets',
    description:
      "Scrapes prediction markets (Kalshi, Polymarket) for Brent and WTI crude oil commodity prices every month. Returns monthly forecasts and settlements: creates predicted pins (tagged 'Predicted', dateConfidence 'estimated' at month-end settlement), threads each month to the preceding month's pin (parentId), and after price realization updates with the realized final value and reasoning explaining why the prediction was missed or on point. Set apply: true to save pins and thread connections.",
    input_schema: obj({ apply: { type: 'boolean', description: 'When true, applies pin creations, threading and realization updates' } }),
    run: async (input, ctx) => {
      const result = await syncMonthlyOilCommodities({ apply: !!input.apply });
      await act(ctx, {
        tool: 'oil_commodity_markets',
        detail: `scanned ${result.scanned} monthly contracts, created ${result.created}, updated ${result.updated}, threaded ${result.threaded}`,
      });
      return result;
    },
  },
  {
    name: 'prediction_accuracy',
    description:
      "Updates the track record shown on /predictions: records the odds each Predicted pin's Kalshi/Polymarket markets gave (once, when first seen) and marks the markets that have closed as settled. Run once in predictionMarkets after creating pins. Set apply: true to write; otherwise reports what it would do. Set historical: true instead to score markets that settled before they were recorded, on their price 7 days before closing (a one-off backfill, slow: reads price history).",
    input_schema: obj({ apply: { type: 'boolean' }, historical: { type: 'boolean' }, limit: num('Predicted pins to read, default 2000, at most 10000') }),
    run: async (input, ctx) => {
      if (input.historical) return backfillHistoricalRecords({ apply: !!input.apply });
      const result = await syncAllRecords({ apply: !!input.apply, limit: int(input.limit, 2000, 1, 10000) });
      await act(ctx, {
        tool: 'prediction_accuracy',
        detail: `${result.pins} predicted pin(s) read: recorded ${result.recorded}, settled ${result.settled}, void ${result.voided}, already closed ${result.skipped}`,
      });
      return result;
    },
  },
  {
    name: 'duplicate_pairs',
    description:
      `The next small batch of "Possible duplicates" waiting for a decision (production's when the run writes there): pairs already judged but undecided, then same-source pairs, then the closest titles, each with both pins and the links they share. Call once a run, then decide_duplicate for every pair returned, as daily-jobs.md#duplicates says. Do not ask for a second batch.`,
    input_schema: obj({ limit: num(`Pairs in the batch, default ${DUPLICATE_BATCH}, at most ${MAX_DUPLICATE_BATCH}`) }),
    run: async (input, ctx) => {
      const result = await duplicateBatch(int(input.limit, DUPLICATE_BATCH, 1, MAX_DUPLICATE_BATCH));
      await act(ctx, { tool: 'duplicate_pairs', detail: `${result.pairs.length} pair(s) to decide of ${result.undecided} undecided${result.gone ? `, ${result.gone} set aside (deleted pin)` : ''}` });
      return result;
    },
  },
  {
    name: 'decide_duplicate',
    description:
      "Decides one suggested pair from duplicate_pairs. 'same' confirms it: only when both pins are the very same event on the same occasion (the newer pin's links go to the older one, which can move its date, and threads are tidied). 'different' rejects it: another edition, variant, mission, episode, branch, tour date, milestone or announcement-versus-release. 'unsure' leaves it for a person. reasoning says what in the two pins or their sources decides it; open the sources when the pins alone do not.",
    input_schema: obj(
      { pinId: num('First pin id'), otherPinId: num('Second pin id'), decision: { type: 'string', enum: [...DUPLICATE_DECISIONS] }, reasoning: str('What makes them one event or two') },
      ['pinId', 'otherPinId', 'decision', 'reasoning'],
    ),
    run: async (input, ctx) => {
      const id = (value: unknown) => int(value, 0, 1, 2 ** 31 - 1);
      const result = await decideDuplicate(id(input.pinId), id(input.otherPinId), input.decision as DuplicateDecision, String(input.reasoning ?? ''));
      await act(ctx, { tool: 'decide_duplicate', pinId: result.pinId, detail: `${result.pinId}/${result.otherPinId} ${result.verdict}: ${input.reasoning}` });
      return result;
    },
  },
  {
    name: 'predicted_date_checks',
    description:
      "Estimated-date market pins whose date needs another look, each with its live odds: reason 'missed' (the pin's day passed, the market is still open), 'resolved' (the market closed or settled, the date is still an estimate and production does not already have it confirmed), 'odds' (open market, date still ahead, the title quotes a percentage not refreshed for 12 hours: refresh the title, odds bullet and description, move the date only if the likeliest window moved) or 'ladder' (an open 'when will it happen' market whose likeliest window may have moved). Missed dates first, then ladders, then resolved (found is the total; limit cuts the list). Run once in predictionMarkets and work every pin returned, as daily-jobs.md#predicted-dates says: update_pin with the new utcStartDateTime (the end of the likeliest window, not the last priced line), a dated odds bullet, description and dateConfidenceReasoning, the title when it quotes odds or a date, and for a missed date moved later originalStartDate (only if empty: the first date missed) with delayReasoning starting 'Estimated:'. Also look at each pin's picture and replace one whose words or version number disagree with the title. Reads the local database: match the production pin by sourceUrl before editing.",
    input_schema: obj({ limit: num('At most this many pins, default 25, at most 60'), exclude: { type: 'array', items: { type: 'integer' }, description: 'Pin ids already checked' } }),
    run: async (input, ctx) => {
      const result = await predictedDateChecks({ limit: int(input.limit, 25, 1, 60), exclude: Array.isArray(input.exclude) ? input.exclude.map(Number).filter(Number.isInteger) : [] });
      await act(ctx, { tool: 'predicted_date_checks', detail: `${result.pins.length} predicted date(s) to check (${result.read} of ${result.candidates} market pin(s) read)` });
      return result;
    },
  },
  {
    name: 'predicted_pins',
    description:
      "Predicted pins (market-predicted events and pins tagged 'Predicted'): unthreaded pins first, curators' pins (editable) first, each with its current parentId, company, author, and candidate earlier pins/threads to join if available. Also rethreads duplicate pins marked as same event so that duplicate pins do not appear on threads (detaches duplicate pins with parentId: null, and re-parents child pins to the canonical pin). For each pin, check candidate pins (or run find_pins) for an earlier event in its story, series or franchise (the previous flight, the previous election, the earlier model release, the earlier tournament). If an earlier pin is available, attach the pin to the parent pin with update_pin ({ parentId }), or mark it for revisiting with mark_revisit if by a non-curator.",
    input_schema: obj({
      limit: num('At most this many pins, default 20, at most 50'),
      unthreadedOnly: { type: 'boolean', description: 'Only pins without a parent (default true)' },
      exclude: { type: 'array', items: { type: 'integer' }, description: 'Pin ids already checked' },
    }),
    run: async (input, ctx) => {
      const result = await predictedPins({
        limit: int(input.limit, 20, 1, 50),
        unthreadedOnly: input.unthreadedOnly !== false,
        exclude: Array.isArray(input.exclude) ? input.exclude.map(Number).filter(Number.isInteger) : [],
      });
      await act(ctx, {
        tool: 'predicted_pins',
        detail: `${result.pins.length} predicted pin(s) returned (${result.unthreaded} unthreaded of ${result.total} total)${result.duplicateRethreads?.length ? `, ${result.duplicateRethreads.length} duplicate group(s) rethreaded` : ''}`,
      });
      return result;
    },
  },
  {
    name: 'revisit_queue',
    description: 'Pins marked for revisiting by an earlier run, oldest mark first, with why. Resolve each one you finish with resolve_revisit.',
    input_schema: obj({ limit: num('At most this many, default 25') }),
    run: (input) => PinRevisit.listOpen(int(input.limit, 25, 1, 100)),
  },
  {
    name: 'soft_dated_soon',
    description: "Pins in the next `days` (default 30) whose date is still 'estimated', 'unknown' or 'delayed': the ones most likely to have firmed up.",
    input_schema: obj({ days: num('Horizon in days, default 30') }),
    run: (input) => signals.softDatedSoon(int(input.days, 30, 1, 365)),
  },
  {
    name: 'low_confidence_pins',
    description:
      "Pins whose confidence score is below `below` (default the timeline's bar, which hides them from the home page): curators' pins (editable) first, then lowest score, then longest unchanged, with the date confidence, reference count and author. Pins changed in the last `skipDays` (default 25) or already marked for revisiting are left out, so a pin you update or mark drops off; pass the ids you checked and left alone as `exclude` when you ask for the next batch. `waiting` is how many are left in all.",
    input_schema: obj({
      below: num('Score bar, 0-100'),
      limit: num('At most this many, default 30, at most 100'),
      skipDays: num('Leave out pins changed this recently, default 25'),
      exclude: { type: 'array', items: { type: 'integer' }, description: 'Pin ids already checked this run' },
    }),
    run: (input) =>
      signals.lowConfidencePins({
        below: input.below == null ? undefined : int(input.below, 70, 1, 100),
        limit: int(input.limit, 30, 1, 100),
        skipDays: int(input.skipDays, 25, 0, 365),
        exclude: Array.isArray(input.exclude) ? input.exclude.map((id: unknown) => int(id, 0, 0, 2 ** 31 - 1)).filter(Boolean) : [],
      }),
  },
  {
    name: 'thin_pins',
    description:
      "Thin pins, which ask search engines not to index them: under `needs.textChars` characters of summary text (`short`) or citing nothing but their own source (`oneSource`). Curators' pins (editable) first, then the most opened in the last `viewDays` (`views`), then pins that are both, then upcoming ones, then the shortest text, with the text length, cited-page count, source and author. Pins changed in the last `skipDays` (default 14) or already marked for revisiting are left out, so a pin you update or mark drops off; pass the ids you checked and left alone as `exclude` when you ask for the next batch. `waiting` is how many are left in all.",
    input_schema: obj({
      limit: num('At most this many, default 20, at most 100'),
      skipDays: num('Leave out pins changed this recently, default 14'),
      viewDays: num('Count views over this many days, default 30'),
      exclude: { type: 'array', items: { type: 'integer' }, description: 'Pin ids already checked this run' },
    }),
    run: (input) =>
      signals.thinPins({
        limit: int(input.limit, 20, 1, 100),
        skipDays: int(input.skipDays, 14, 0, 365),
        viewDays: int(input.viewDays, 30, 1, 365),
        exclude: Array.isArray(input.exclude) ? input.exclude.map((id: unknown) => int(id, 0, 0, 2 ** 31 - 1)).filter(Boolean) : [],
      }),
  },
  {
    name: 'product_candidates',
    description:
      "The products on the /products landing page (by shelf: " + PRODUCT_SHELVES.map((s) => s.label).join(', ') + ") that need a look: no why-it-is-good line yet (new to the page) or a line older than `staleDays` (default 21). Each has the pin's productName, title, description, company, its current line and age, and the rating now shown. Research each product online (the maker's page, reviews, best-seller lists) and save it with save_product_blurb. Empty means the page is up to date.",
    input_schema: obj({ staleDays: num('Lines older than this many days are stale, default 21') }),
    run: async (input) => ({ shelfSize: SHELF_SIZE, products: await Products.needingReview(PRODUCT_SHELVES.map((s) => s.name), SHELF_SIZE, int(input.staleDays, 21, 1, 365), await timelineMinConfidence()) }),
  },
  {
    name: 'save_product_blurb',
    description:
      "Saves a product's why-it-is-good line (at most 220 characters, one or two sentences) and, when a source publishes one, its rating, for the /products page. State a rank, award, score or feature only when a page you opened says so, and give that page as sourceUrl. rating is a reviewer's score or a retailer's average stars on its own scale, with the source's name and the page it is on; leave it out when there is none. Only a product product_candidates lists may be saved. Counts as an update.",
    input_schema: obj(
      {
        pinId: num('Pin id'),
        blurb: str('Why the product is good, 220 characters at most'),
        sourceUrl: str('The page backing the line'),
        rating: { type: 'object', properties: { score: { type: 'number' }, max: { type: 'number' }, source: { type: 'string' }, url: { type: 'string' } }, required: ['score', 'max', 'source'], additionalProperties: false },
      },
      ['pinId', 'blurb'],
    ),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      if (String(input.blurb).trim().length > 220) throw new Error('Keep the line to 220 characters');
      if (ctx.maxUpdates !== null && ctx.updated >= ctx.maxUpdates) throw new Error(`This run's limit of ${ctx.maxUpdates} updates is reached.`);
      const listed = (await Products.needingReview(PRODUCT_SHELVES.map((s) => s.name), SHELF_SIZE, 365, await timelineMinConfidence())).some((p) => p.pinId === pinId);
      if (!listed) throw new Error('That pin is not a product on the products page, or is not one product_candidates lists');
      await Products.saveBlurb({ pinId, blurb: String(input.blurb), sourceUrl: input.sourceUrl ?? null, rating: input.rating ?? null });
      ctx.updated++;
      invalidateTimeline();
      const pushed = await pushProductBlurb(pinId, { blurb: String(input.blurb).trim(), sourceUrl: input.sourceUrl ?? null, rating: input.rating ?? null }).catch((err) => {
        log.warn(`pin ${pinId}'s blurb did not reach production:`, (err as Error).message);
        return false;
      });
      await act(ctx, { tool: 'save_product_blurb', pinId, detail: `${String(input.blurb)}${pushed ? ' (prod saved)' : ''}` });
      return { saved: true, production: pushed };
    },
  },
  {
    name: 'restaurant_regions',
    description:
      "Restaurant landing pages (/restaurants/<slug>) needing new-pin refresh or replenishment toward at least 35 distinct restaurants per tab in China (12 elsewhere). Returns new opening pins since the last completed run, current counts and needed counts for upcoming (Coming soon), new (Just opened, confirmed within 90 days), top (live curated selections), and discounts (Specials: distinct restaurants with active or upcoming verified offers), plus content check dates. Research all four undersupplied tabs using operator announcements, local reporting, branch menus and promotions. Save menus, details and tiles through /api/admin/restaurant-content and offers through /api/admin/restaurant-specials; verify the guide and pin after saving. Never invent dates, ratings, dishes or offers to reach the target; document sources checked and remaining gaps. Empty means all tabs meet the target and no new opening pins need review.",
    input_schema: obj(),
    run: (_input, ctx) => signals.restaurantRegionsToRefresh(ctx.since ?? new Date(Date.now() - 24 * 60 * 60 * 1000)),
  },
  {
    name: 'pins_this_week',
    description: 'Pins happening from yesterday to a week out, least vetted first: date confidence, reference and media counts, whether it has a place, when it last changed, and its author.',
    input_schema: obj(),
    run: () => signals.pinsThisWeek(),
  },
  {
    name: 'pins_changed_since_last_run',
    description: "Pins created or edited since this job's last completed run (or the last 24 hours before its first).",
    input_schema: obj(),
    run: (_input, ctx) => signals.pinsChangedSince(ctx.since ?? new Date(Date.now() - 24 * 60 * 60 * 1000)),
  },
  {
    name: 'recent_comments',
    description: 'Comments from the last `days` (default 14), newest first, with the pin each is on and its sentiment (-1 to 1). Find the subjects people keep raising.',
    input_schema: obj({ days: num('Window in days, default 14') }),
    run: (input) => signals.recentComments(int(input.days, 14, 1, 90)),
  },
  {
    name: 'active_user_places',
    description:
      "Where the active users are (signed-in people who opened or commented on pins in the last `days`), grouped by their saved default location, with how many pins already sit within `radiusKm` over the next 60 days. Users with no saved location are only counted - never guess their place.",
    input_schema: obj({ days: num('Activity window, default 30'), radiusKm: num('Radius for nearby pins, default 50') }),
    run: (input) => signals.activeUserPlaces(int(input.days, 30, 1, 180), int(input.radiusKm, 50, 5, 500)),
  },
  {
    name: 'traffic_places',
    description:
      "Where readers are by the network address their pin views came from, placed to a city: the cities with the most distinct viewers (guests included) over the last `days` (default 14), with how many pins already sit within `radiusKm` over the next 60 days. Complements active_user_places, which only sees signed-in people with a saved location. Cities with fewer than `minViewers` (default 3) are left out and no address is ever returned: a place is a market to cover, never a person to describe.",
    input_schema: obj({ days: num('Window in days, default 14'), radiusKm: num('Radius for nearby pins, default 50'), minViewers: num('Fewest distinct viewers a city needs, default 3, at least 3') }),
    run: (input) => signals.trafficPlaces(int(input.days, 14, 1, 90), int(input.radiusKm, 50, 5, 500), int(input.minViewers, 3, 3, 1000)),
  },
  // --- Beats (fortune100, layoffs) -----------------------------------------
  {
    name: 'company_coverage',
    description:
      "How well each named company is already covered: its matching Company rows, its live pins in total, ahead of today and in the next 90 days, when one was last posted, and the tags most of its pins share (use its shared tag on new pins). Stalest first - never pinned, then longest since a post - so pass the whole Fortune 100 list and work down from the top. A name matches a company named the same or starting with it (\"Abbott\" finds \"Abbott Laboratories\"); an empty `companies` means none matched, so check the name the app uses (find_pins) before treating it as uncovered.",
    input_schema: obj({ names: { type: 'array', items: { type: 'string' }, description: 'Company names, up to 150' } }, ['names']),
    run: (input) => signals.companyCoverage(Array.isArray(input.names) ? input.names.map(String) : []),
  },
  {
    name: 'tagged_pins',
    description:
      "The live pins carrying a tag (any case), newest event first, with company, source, parent and author, plus how many there are in all and ahead of today: what a standing beat (tag 'Layoffs') has already pinned, so a run adds only what is missing and threads a follow-up onto the pin it continues.",
    input_schema: obj({ tag: str('The tag, e.g. Layoffs'), limit: num('At most this many, default 40') }, ['tag']),
    run: (input) => signals.taggedPins(String(input.tag), int(input.limit, 40, 1, 100)),
  },
  // --- Sentiment (the sentiment task) -------------------------------------
  {
    name: 'review_research_gaps',
    description: 'Review research queue: existing rubrics below three reviews (one for taste), undated non-MICHELIN extracts, and released pins in Gaming, Movie, TV, Music, Computing or Fashion without critic reviews. Categories also contain awards, concerts and business: skip those, never manufacture product reviews. The `construction` list is the exception: development pins (In Progress/Completed, nearing completion first) with fewer than three critic reviews, researched as reaction excerpts from local news and saved to PinCriticReview. Research the exact work, model, variant or restaurant branch. Return skip pinIds already checked this run to move through the queue. Dates must be explicit publication days, never modified dates, review/check dates, URL guesses or placeholder year 0001. Pages genuinely undated remain null; directories and shops stay off the graph.',
    input_schema: obj({ limit: num('Per queue, default 5, at most 20'), skip: { type: 'array', items: num('Pin id already researched this run') } }),
    run: (input) => reviewResearchGaps(int(input.limit, 5, 1, 20), (input.skip ?? []).filter((id: unknown) => Number.isInteger(id))),
  },
  {
    name: 'save_researched_reviews',
    description: 'Merge verified reviews into an existing rubric, or create/extend PinCriticReview. Uses native pin APIs locally and in production, resolves production ids by unique sourceUrl, preserves author, rubric axes and existing reviews, refuses hand rows, and reads back to verify. Each source must be an opened HTTPS page with exact title, verbatim quote <=300 characters, explicit publishedDate (YYYY-MM-DD or empty when genuinely unpublished), and sentiment from reviewRubric (-1..1). Supply a basis explaining exact product matching, sources checked and any gaps. Up to 6 reviews for rubrics or 8 for critics. Retain source evidence in references/source wikis and synchronize replay catalogs before reporting completion.',
    input_schema: obj({ table: str('One of the nine review table names, e.g. PinCriticReview or PinCarPerf'), pinId: num('Local pin id'), basis: str('Research basis, at most 1000 characters'), reviews: { type: 'array', items: obj({ url: str('Opened HTTPS review'), title: str('Exact article title'), publishedDate: str('Explicit publication day or empty'), quote: str('Verbatim extract, at most 300 characters'), sentiment: { type: 'number', description: '-1 to 1 from reviewRubric' } }, ['url','title','publishedDate','quote','sentiment']) } }, ['table','pinId','basis','reviews']),
    run: async (input, ctx) => {
      if (ctx.maxUpdates !== null && ctx.updated >= ctx.maxUpdates) throw new Error(`This run's limit of ${ctx.maxUpdates} updates is reached.`);
      const result = await saveResearchedReviews(input.table as ReviewTable, int(input.pinId, 0, 1, 2 ** 31 - 1), (input.reviews ?? []).map((r: Record<string, unknown>) => ({ ...r, publishedDate: r.publishedDate || null })), String(input.basis ?? ''));
      ctx.updated++;
      await act(ctx, { tool: 'save_researched_reviews', pinId: input.pinId, title: result.title, detail: JSON.stringify(result.saved) });
      return result;
    },
  },
  {
    name: 'pending_sentiment',
    description:
      "The company pins whose title or summary changed since their tone was scored, or that were never scored, the comments with no tone yet, and the scraped rubric reviews with no sentiment yet (the ones kept beside a taste, car, aircraft, model, hotel or dining rubric, each with its quote and publication day) - with the rubric for each. Before scoring, check that company, title and summary describe the same entity. If they conflict, get_pin and research the sources and existing canonical pins; repair stale company links, dates, references, tags and other collided fields in this run, verify the readback, then fetch this queue again. Do not score unrelated hotel text for an energy company or merely re-queue a repairable mismatch. Score each valid item from -1 to 1 by its rubric, name each pin's product (reusing one of its company's knownProducts when it fits, empty for none), and save them with record_sentiment, then ask again until nothing is left.",
    input_schema: obj({ limit: num('At most this many of each, default 50, at most 200') }),
    run: async (input) => {
      const limit = int(input.limit, 50, 1, 200);
      const [pins, commentIds] = await Promise.all([PinSentiment.unscored(100_000), Comment.unscoredIds(100_000)]);
      const comments = (await Promise.all(commentIds.slice(0, limit).map(async (id) => ({ id, context: await Comment.sentimentContext(id) }))))
        .filter((c) => c.context)
        .map(({ id, context }) => ({ id, pin: context!.pinTitle, replyingTo: context!.parentText ?? undefined, text: context!.text }));
      const batch = pins.slice(0, limit);
      const reviews = await pendingReviewSentiment(limit);
      // Each company's product names once, not with every one of its pins,
      // and a short hash: the call's tokens go on the pins' own text.
      const knownProducts: { [company: string]: string[] } = {};
      for (const p of batch) knownProducts[p.company] ??= await PinSentiment.productsOf(p.companyId, 20);
      return {
        pinRubric: PIN_SENTIMENT_PROMPT,
        commentRubric: COMMENT_SENTIMENT_PROMPT,
        reviewRubric: REVIEW_SENTIMENT_PROMPT,
        knownProducts,
        pins: batch.map((p) => ({ id: p.id, company: p.company, title: p.title, summary: p.description ?? '', textHash: shortHash(p) })),
        comments,
        reviews: reviews.reviews,
        remaining: { pins: Math.max(0, pins.length - limit), comments: Math.max(0, commentIds.length - limit), reviews: reviews.remaining },
      };
    },
  },
  {
    name: 'record_sentiment',
    description:
      'Saves tones from pending_sentiment: pins as { id, sentiment, product, textHash } (textHash exactly as given, product empty for none) comments as { id, sentiment, text } (text exactly as given) and rubric reviews as { table, pinId, url, sentiment } (as given; saved on production too when the run writes there). A pin or comment edited since it was handed out is skipped, to be scored again.',
    input_schema: obj({
      pins: {
        type: 'array',
        items: obj(
          { id: num('Pin id'), sentiment: { type: 'number', description: '-1 to 1' }, product: str('The product line, empty for none'), textHash: str('As given') },
          ['id', 'sentiment', 'textHash'],
        ),
      },
      comments: { type: 'array', items: obj({ id: num('Comment id'), sentiment: { type: 'number', description: '-1 to 1' }, text: str('As given') }, ['id', 'sentiment', 'text']) },
      reviews: { type: 'array', items: obj({ table: str('As given'), pinId: num('As given'), url: str('As given'), sentiment: { type: 'number', description: '-1 to 1' } }, ['table', 'pinId', 'url', 'sentiment']) },
    }),
    run: async (input, ctx) => {
      const score = (value: unknown) => (typeof value === 'number' && Number.isFinite(value) ? clampSentiment(value) : null);
      let pins = 0;
      let comments = 0;
      let skipped = 0;
      for (const p of Array.isArray(input.pins) ? input.pins : []) {
        const value = score(p?.sentiment);
        const product = typeof p?.product === 'string' ? p.product : undefined;
        const pinId = int(p.id, 0, 1, 2 ** 31 - 1);
        if (value != null && (await PinSentiment.setIfUnchanged(pinId, String(p.textHash ?? ''), value, product))) {
          pins++;
          // Written to production too when the run writes there.
          const scored = await PinSentiment.context(pinId);
          if (scored) await pushSentiment(pinId, value, product, scored).catch((err) => log.warn(`pin ${pinId}'s score did not reach production:`, (err as Error).message));
        } else skipped++;
      }
      for (const c of Array.isArray(input.comments) ? input.comments : []) {
        const value = score(c?.sentiment);
        if (value != null && (await Comment.setSentiment(int(c.id, 0, 1, 2 ** 31 - 1), String(c.text ?? ''), value))) comments++;
        else skipped++;
      }
      const scoredReviews = await saveReviewSentiments(Array.isArray(input.reviews) ? input.reviews : []);
      skipped += scoredReviews.skipped;
      if (pins || comments || scoredReviews.saved) {
        await act(ctx, { tool: 'record_sentiment', detail: `scored ${pins} pin(s), ${comments} comment(s) and ${scoredReviews.saved} review(s)${skipped ? `, ${skipped} skipped` : ''}` });
        // The company graphs ride in the cached search results.
        try {
          invalidateTimeline();
        } catch {
          // Outside a request the cache is not ours to expire; it lapses in minutes.
        }
      }
      return { pins, comments, reviews: scoredReviews.saved, skipped };
    },
  },
  // --- Arena scores (the modelScores task) ---------------------------------
  {
    name: 'model_scores',
    description:
      "The AI model pins whose model OpenRouter prices but LMArena has not scored yet (`awaiting`, longest first, with the model's price and how many days its pin has waited), and the pins whose model the arena has scored and that sit on its year's cost/quality frontier without the 'Frontier Model' tag (`needsFrontierTag`, with the pin's own `userTags`). Both sources are read fresh. The chart on each pin picks up a new score by itself; the tag does not. Add the tag to each `needsFrontierTag` pin with update_pin, sending `tags` as its `userTags` plus 'Frontier Model'. Reads the arena's leaderboard (a few pages), so call it once a run.",
    input_schema: obj(),
    run: async (_input, ctx) => {
      const result = await modelScores();
      await act(ctx, {
        tool: 'model_scores',
        detail: `${result.awaiting.length} model pin(s) still awaiting an arena score, ${result.needsFrontierTag.length} frontier pin(s) to tag`,
      });
      return result;
    },
  },
  // --- Announced and Released tags on goods pins (the productLifecycle task) ---
  {
    name: 'product_lifecycle_sync',
    description:
      "The productLifecycle task's only call. Tags every goods pin (a productName on a /products shelf, or tagged Automotive or Product; not restaurants, films or events) Announced, and Released once its start date has come, taking Released off a pin still to launch. Runs on this database and, when the run writes to production, on production. Returns, for each side, goods (pins checked), tagged (tags added) and untagged (Released taken off). Mechanical: nothing to review.",
    input_schema: obj({}),
    run: async (_input, ctx) => {
      const result = await syncProductLifecycle();
      await act(ctx, { tool: 'product_lifecycle_sync', detail: `local ${result.local.tagged} tagged / ${result.local.untagged} untagged of ${result.local.goods}${result.production ? `; production ${result.production.tagged} / ${result.production.untagged} of ${result.production.goods}` : ''}` });
      return result;
    },
  },
  // --- Steam player charts on new game pins (the steamPlayers task) --------
  {
    name: 'steam_players_sync',
    description:
      "The steamPlayers task's only call. Attaches the Steam player chart to Gaming pins posted in the last `days` (default 14) that link a Steam page and chart nothing, on this database and, when the run writes to production, on production. Returns, for each side, checked, attached (pin and app names), review (links left out, and ones kept although the pin title does not name the app) and failed. Read the attached and review lists; a chart of the wrong game is removed with DELETE /api/pins/:id/players.",
    input_schema: obj({ days: num('Look at pins posted this many days back, default 14') }),
    run: async (input, ctx) => {
      const result = await syncSteamPlayers(int(input.days, NEW_PIN_DAYS, 1, 365));
      const side = (s: typeof result.local) => `${s.attached.length} attached of ${s.checked}${s.failed.length ? `, ${s.failed.length} failed` : ''}`;
      await act(ctx, { tool: 'steam_players_sync', detail: `local ${side(result.local)}${result.production ? `; production ${side(result.production)}` : ''}` });
      return result;
    },
  },
  // --- Market-moving weights (the marketImpact task) -----------------------
  {
    name: 'market_impact_candidates',
    description:
      "Pins starting from `daysBack` days ago to `daysAhead` days ahead (default 3 and 14) that have no market-impact score yet, listed company/ticker pins first, biggest companies first. Each has title, description, start, company, marketCap, tickers and sourceUrl. For each one with a real market angle research the page, then save_market_impact; a pin with none (a restaurant, a game trailer) goes in `skip`, never scored 1 just to clear it. `remaining` is how many more wait. At most `limit` (default 10, at most 30).",
    input_schema: obj({ limit: num('At most this many, default 10'), daysBack: num('Default 3'), daysAhead: num('Default 14'), skip: { type: 'array', items: { type: 'integer' }, description: 'Pin ids judged to have no market angle this run' } }),
    run: async (input, ctx) => {
      const result = await impactCandidates(int(input.limit, 10, 1, 30), int(input.daysBack, 3, 0, 365), int(input.daysAhead, 14, 0, 365), Array.isArray(input.skip) ? input.skip.map(Number).filter(Number.isInteger) : []);
      await act(ctx, { tool: 'market_impact_candidates', detail: `${result.candidates.length} pin(s) listed, ${result.remaining} more waiting` });
      return result;
    },
  },
  {
    name: 'save_market_impact',
    description:
      "Scores how far a pin's information can move markets. weight 1-10: 1-2 negligible, 3-4 sector news, 5-6 notable for one company or commodity, 7-8 a major mover (a mega-cap's earnings, a central-bank decision, a big regulatory or court ruling, an OPEC move), 9-10 a market-wide shock. Only 3+ lead the timeline and show the icon. `reason` (required, at most 500 characters) is the mechanism in one or two sentences, from a page you opened, never a guess; `assets` (optional, at most 200) names what moves ('NVDA, SOXX, 10Y yield'). Saved here, and on production when the run writes there (matched by sourceUrl).",
    input_schema: obj({ pinId: num('Pin id'), weight: num('1-10'), reason: str('Why it can move markets'), assets: str('What moves') }, ['pinId', 'weight', 'reason']),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      const weight = Number(input.weight);
      const reason = typeof input.reason === 'string' ? input.reason.trim() : '';
      if (!Number.isInteger(weight) || weight < 1 || weight > 10) throw new Error('weight must be an integer 1-10');
      if (!reason || reason.length > 500) throw new Error('reason is required, at most 500 characters');
      const assets = typeof input.assets === 'string' && input.assets.trim() ? input.assets.trim().slice(0, 200) : null;
      await saveMarketImpact(pinId, { weight, reason, assets });
      expirePinPage(pinId);
      const pushed = await pushModelPerf(pinId, 'market-impact', { weight, reason, assets }).catch((err) => {
        log.warn(`pin ${pinId}'s market impact did not reach production:`, (err as Error).message);
        return false;
      });
      await act(ctx, { tool: 'save_market_impact', pinId, detail: `weight ${weight}${pushed ? '; prod saved' : ''}` });
      return { pinId, weight, production: pushed };
    },
  },
  // --- Chronopin's call on predicted pins (the predictionMarkets task) -------
  {
    name: 'forecast_candidates',
    description:
      "Open Polymarket/Kalshi predicted pins that have no Chronopin prediction yet, or one older than `staleDays` (default 3), unreviewed first, soonest event first. Read from production, with production ids, when the run writes there. For each: read the market, research the underlying question, run find_pins / get_pin on related pins on the site (earlier instalments of the series, the company's recent pins, data-series pins), then save_pin_forecast. `remaining` is how many more wait.",
    input_schema: obj({ limit: num('At most this many, default 10, at most 30'), staleDays: num('Re-do a call older than this, default 3'), skip: { type: 'array', items: { type: 'integer' }, description: 'Pin ids already handled this run' } }),
    run: async (input, ctx) => {
      const list = prodBase() ? prodForecastCandidates : forecastCandidates;
      const result = await list(int(input.limit, 10, 1, 30), int(input.staleDays, 3, 1, 90), Array.isArray(input.skip) ? input.skip.map(Number).filter(Number.isInteger) : []);
      await act(ctx, { tool: 'forecast_candidates', detail: `${result.candidates.length} pin(s) listed, ${result.remaining} more waiting` });
      return result;
    },
  },
  {
    name: 'save_pin_forecast',
    description:
      "Saves Chronopin's own prediction for a market-predicted pin, shown as a block under the market odds. `outcome` (required, at most 200 characters) is the call in one line; `probability` (0-100) is Chronopin's estimate that the market's headline outcome happens, `marketProbability` the market's figure today; `reasoning` (required, at most 1200) is the case from pages you opened (trend, base rates, scheduled catalysts), never a guess, and says what would change the call; `evidence` lists up to 6 other pins on the site the call rests on, each { pinId, note }. `outcomes` gives Chronopin's chance for every row of the market's ladder or field (labels exactly as the odds panel shows them), drawn from one distribution so the rows are consistent; the panel shows them in a column beside the market's. Disagree with the market only with a reason. When the run writes to production, pinId and every evidence pinId are production ids (get_pin reads production; find_pins lists local ids, so open each with get_pin and check its title): it is saved there, read back, and copied to this database by sourceUrl. Otherwise saved here.",
    input_schema: obj({
      pinId: num('Pin id'),
      outcome: str('The call, one line'),
      probability: num('0-100'),
      marketProbability: num('0-100'),
      reasoning: str('The case and what would change it'),
      evidence: { type: 'array', items: { type: 'object', properties: { pinId: { type: 'integer' }, note: { type: 'string' } }, required: ['pinId', 'note'] }, description: 'Other pins the call rests on, at most 6' },
      outcomes: { type: 'array', items: { type: 'object', properties: { label: { type: 'string' }, probability: { type: 'number' }, market: { type: 'string' } }, required: ['label', 'probability'] }, description: "Chronopin's chance for each row of the market (label exactly as the odds panel shows it, e.g. 'Above $3.00'); shown as a column beside the market's percentages. Give every row of a ladder, from one distribution so the rows never cross. Cover every open market the pin cites: a row for any market but the pin's own (sourceUrl) carries `market`, that market's link, and keep the markets consistent with each other." },
    }, ['pinId', 'outcome', 'reasoning']),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      const forecast = parseForecast(input);
      const detail = `${forecast.probability ?? '-'}% vs market ${forecast.marketProbability ?? '-'}%`;
      if (!prodBase()) {
        await saveForecast(pinId, forecast);
        expirePinPage(pinId);
        await act(ctx, { tool: 'save_pin_forecast', pinId, detail });
        return { pinId, probability: forecast.probability, production: false };
      }
      const { pin, saved, evidencePins } = await saveProdForecast(pinId, forecast);
      const localCopy = await localForecastCopy(pin, evidencePins, forecast)
        .then(async (copy) => {
          if (!copy) return false;
          await saveForecast(copy.pinId, copy.forecast);
          expirePinPage(copy.pinId);
          return true;
        })
        .catch((err) => {
          log.warn(`pin ${pinId}'s forecast was saved on production but not copied here:`, (err as Error).message);
          return false;
        });
      await act(ctx, { tool: 'save_pin_forecast', pinId, detail: `${detail}; prod saved` });
      return { pinId, title: pin.title, probability: forecast.probability, production: true, localCopy, evidence: saved.evidence.map((e) => ({ pinId: e.pinId, title: e.title })) };
    },
  },
  // --- Industry forecast panels (the industryForecasts task) ----------------
  {
    name: 'industry_forecast_status',
    description:
      "Every industry forecast panel (IndustryForecast): its tags, FRED handles, newest survey date, current projection points, earlier editions, sources and when it was last checked. Compare each projection with its publisher's newest edition (Gartner, Goldman Sachs, FactSet, IDC, Census) by the rules in daily-jobs.md#industryforecasts.",
    input_schema: obj({}),
    run: async (_input, ctx) => {
      const rows = await forecastStatus();
      await act(ctx, { tool: 'industry_forecast_status', detail: `${rows.length} forecast panel(s)` });
      return rows;
    },
  },
  {
    name: 'refresh_btos',
    description:
      "Downloads the Census Bureau's Business Trends and Outlook Survey national file and replaces the AI adoption panel's two survey lines (AI used now, expected in six months), here and on production when the run writes there. Mechanical: nothing to review. Returns the newest reference day.",
    input_schema: obj({}),
    run: async (_input, ctx) => {
      const result = await refreshBtos();
      await act(ctx, { tool: 'refresh_btos', detail: `BTOS through ${result.through}, ${result.points} points${result.production ? '; prod saved' : ''}` });
      return result;
    },
  },
  {
    name: 'refresh_ramp_tokens',
    description:
      "Reads the Ramp AI Index tokenomics feeds (ramp.com/data/ai-index?metric=token-volume) and replaces the weekly lines of the three token panels (token volume in trillions, token spend in $M, blended price per million tokens) by model maker, here and on production when the run writes there. Mechanical: nothing to review. Returns the newest week.",
    input_schema: obj({}),
    run: async (_input, ctx) => {
      const result = await refreshRampTokens();
      await act(ctx, { tool: 'refresh_ramp_tokens', detail: `Ramp tokens through ${result.through}, ${result.weeks} weeks${result.production ? '; prod saved' : ''}` });
      return result;
    },
  },
  {
    name: 'refresh_ornn_gpu_prices',
    description:
      "Reads Ornn's Compute Price Index (data.ornn.com/home/h100) and replaces the daily lines of the GPU rental price panel (USD per GPU-hour for B300, B200, H200, H100, A100, RTX PRO 6000, RTX 5090), merged into the days already stored because Ornn only serves the latest three months, here and on production when the run writes there. Mechanical: nothing to review. Returns the newest day.",
    input_schema: obj({}),
    run: async (_input, ctx) => {
      const result = await refreshOrnnGpuPrices();
      await act(ctx, { tool: 'refresh_ornn_gpu_prices', detail: `Ornn GPU prices through ${result.through}, ${result.days} days${result.production ? '; prod saved' : ''}` });
      return result;
    },
  },
  {
    name: 'save_industry_forecast',
    description:
      "Saves one industry forecast row whole, here and on production when the run writes there. When a publisher has revised a projection (a newer Gartner edition, say), put the figures being replaced in `earlier` as { label ('Gartner, May 2026'), publishedDate, points } and the new figures in `projection`: the panel draws earlier editions grey and dotted and says they were revised. Never drop an earlier edition. `sources` are pages you opened this run, each { label, url (https), date, quote (verbatim, at most 300 characters, the sentence or table row stating the figure) }; a projection needs at least one quote. `points` are { x: '2027', value } in the row's unit (prefix/suffix, e.g. '$' and 'T'). Never invent or convert a figure; leave a projection null when none is published.",
    input_schema: obj(
      {
        slug: str('Row slug, an existing one from industry_forecast_status or a new lowercase-hyphen one'),
        industry: str('Industry label'),
        title: str('Panel title'),
        tags: { type: 'array', items: { type: 'string' }, description: 'Pin tag or category names the panel appears under' },
        prefix: str("Value prefix, e.g. '$'"),
        suffix: str("Value suffix, e.g. 'T', 'B' or '%'"),
        projection: { type: 'object', description: '{ label, points: [{ x, value }] } or null' },
        earlier: { type: 'array', items: { type: 'object' }, description: 'Earlier editions: [{ label, publishedDate, points }], oldest first' },
        sources: { type: 'array', items: { type: 'object' }, description: '[{ label, url, date, quote }]' },
        note: str('A line on what the figures are, at most 1500 characters'),
      },
      ['slug', 'industry', 'title', 'tags', 'sources'],
    ),
    run: async (input, ctx) => {
      const result = await saveResearched(input);
      await act(ctx, { tool: 'save_industry_forecast', detail: `${result.slug}${result.production ? '; prod saved' : ''}` });
      return result;
    },
  },
  // --- Sales figures on product pins (the productSales task) ---------------
  {
    name: 'product_sales_status',
    description:
      "Pins for the productSales task: `refresh` = pins that already show a Sales figures panel, least recently saved first (each with its row count, newest asOf date and when it was last saved), `candidates` = goods pins tagged Released in the last 120 days with no figure yet. At most `limit` (default 8, at most 15) per call; `remaining` is how many more wait. Research by the rules in daily-jobs.md#productsales, then save_pin_sales; pass pins judged to have nothing published in `skip`.",
    input_schema: obj({ limit: num('At most this many pins, default 8, at most 15'), skip: { type: 'array', items: { type: 'number' }, description: 'Pin ids already handled or with nothing published this run' } }),
    run: async (input, ctx) => {
      const result = await salesStatus(int(input.limit, 8, 1, 15), Array.isArray(input.skip) ? input.skip.map(Number).filter(Number.isInteger) : []);
      await act(ctx, { tool: 'product_sales_status', detail: `${result.refresh.length} to refresh, ${result.candidates.length} new candidate(s), ${result.remaining} more waiting` });
      return result;
    },
  },
  {
    name: 'save_pin_sales',
    description:
      "Replaces a product pin's Sales figures panel with `figures`: [{ metric: 'units' | 'revenue', value (a number as stated, no estimates), currency (ISO, revenue only), asOf (YYYY-MM-DD the figure is dated), period (at most 80 characters, plain words such as 'Life to date' or 'First four days'), scope ('Worldwide'), sourceUrl (HTTPS page opened this run), quote (verbatim sentence, at most 500 characters) }]. Send every row the pin should show, existing ones included, newest figures plus the launch-window figure. Saved here, and on production when the run writes there.",
    input_schema: obj({ pinId: num('Pin id'), figures: { type: 'array', items: { type: 'object' } } }, ['pinId', 'figures']),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      const rows = await savePinSales(pinId, input.figures);
      expirePinPage(pinId);
      const pushed = await pushPinSales(pinId, input.figures as unknown[]).catch((err) => {
        log.warn(`pin ${pinId}'s sales figures did not reach production:`, (err as Error).message);
        return false;
      });
      await act(ctx, { tool: 'save_pin_sales', pinId, detail: `${rows.length} figure(s)${pushed ? '; prod saved' : ''}` });
      return { pinId, figures: rows.length, production: pushed };
    },
  },
  // --- Pictures of the people behind market outcomes (the outcomePhotos task) ---
  {
    name: 'outcome_photo_status',
    description:
      "Prediction-market pins whose leading outcomes have no picture yet, for the outcomePhotos task: each gap has the pin, its market and `missing` outcomes (label, chance, and a Wikipedia lead-image `hint` when an article has exactly that title - a lead, not proof). Pins that already have pictures come first: a contest whose contestants or candidates changed. At most `limit` (default 5, at most 10) pins per call; `remaining` is how many more wait. Markets of dates, thresholds, parties, countries or teams are not people: pass those pins in `skip`. Then research each person and save_outcome_photos. With `kind` 'logo' it lists the markets of teams, parties, companies and countries instead (a crest, party logo or flag each), and with 'cover' the markets of films, albums and games (a poster, cover or box art): judge each pin, skip the ones that are people or neither, and save with the same kind.",
    input_schema: obj({ limit: num('At most this many pins, default 5, at most 10'), kind: { type: 'string', enum: ['person', 'logo', 'cover'], description: 'person (default), logo (teams, parties, companies, countries) or cover (films, albums, games)' }, skip: { type: 'array', items: { type: 'number' }, description: 'Pin ids already handled, or not of this kind, this run' } }),
    run: async (input, ctx) => {
      const result = await photoGaps(int(input.limit, 5, 1, 10), Array.isArray(input.skip) ? input.skip.map(Number).filter(Number.isInteger) : [], input.kind === 'logo' || input.kind === 'cover' ? input.kind : 'person');
      await act(ctx, { tool: 'outcome_photo_status', detail: `${result.gaps.length} pin(s) with outcomes lacking a picture, ${result.remaining} more waiting` });
      return result;
    },
  },
  {
    name: 'save_outcome_photos',
    description:
      "Adds or replaces pictures of people on a market pin's odds bars: `photos`: [{ label (the outcome exactly as outcome_photo_status printed it), person (who is pictured, full name), imageSource (an https picture of THAT person from any source found by search: a Wikipedia/Commons file, a team or university roster headshot, ESPN, the organiser's or label's page, a press photo; it is downloaded, cropped square and stored in Azure here), authorName (the credit, e.g. 'Wikimedia Commons, <file title>' or '<outlet> / <photographer>'), authorUrl (the page it came from), kind ('person' by default; 'logo' for a team crest, party, company or flag, 'cover' for a film poster, album cover or game box art: those are kept whole on a tile, and `person` is then the name of the team or work) }]. For a person never a flag, logo, team crest, group shot or look-alike: verify the picture shows the named person (open the page, read the caption). Other outcomes' pictures stay. Saved here, and on production when the run writes there.",
    input_schema: obj({ pinId: num('Pin id'), photos: { type: 'array', items: { type: 'object' } } }, ['pinId', 'photos']),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      const rows = photosProblem(input.photos);
      if (typeof rows === 'string') throw new Error(rows);
      const { saved, failed } = await savePhotosPartial(pinId, rows);
      if (!saved.length) throw new Error(failed.map((f) => f.reason).join('; '));
      expirePinPage(pinId);
      const pushed = await pushOutcomePhotos(pinId, saved).catch((err) => {
        log.warn(`pin ${pinId}'s outcome photos did not reach production:`, (err as Error).message);
        return false;
      });
      await act(ctx, { tool: 'save_outcome_photos', pinId, detail: `${saved.length} picture(s)${pushed ? '; prod saved' : ''}${failed.length ? `; ${failed.length} failed` : ''}` });
      return { pinId, photos: saved.length, production: pushed, failed };
    },
  },
  // --- Competing products on goods pins (the productCompetitors task) -------
  {
    name: 'product_competitor_gaps',
    description:
      "Goods pins (tagged Announced or Released, not Predicted) with fewer than two competing products listed, none first, then newest. Each has its title, productName, start, how many `rivals` it has and its author. Not every one is a product: an event, award, shop or one-off auction is skipped (pass it in `skip` and record_learning why). For each real product research 2-5 same-segment rivals by the rules in daily-jobs.md#productcompetitors. A rival with no pin is not left unlinked: find_pins for it, and when none exists scrape_url its official/publisher page and create_pin it (same curator desk as the pin, dated to its real release or announcement), then save with save_product_competitors using the new pin's id as competitorPinId. At most `limit` (default 5, at most 10) per call; `remaining` is how many more wait.",
    input_schema: obj({ limit: num('At most this many pins, default 5, at most 10'), skip: { type: 'array', items: { type: 'number' }, description: 'Pin ids already judged not products or without a sourceable rival this run' } }),
    run: async (input, ctx) => {
      const result = await competitorGaps(int(input.limit, 5, 1, 10), Array.isArray(input.skip) ? input.skip.map(Number).filter(Number.isInteger) : []);
      await act(ctx, { tool: 'product_competitor_gaps', detail: `${result.gaps.length} goods pin(s) listed, ${result.remaining} more waiting` });
      return result;
    },
  },
  {
    name: 'save_product_competitors',
    description:
      "Replaces a goods pin's competing products with 2-5 rows { rank (1 = closest rival), name, maker, competitorPinId (the live pin for that rival: find_pins first, create_pin it when missing; omit only when it cannot be pinned), summary (how it competes, at most 400 characters), sourceUrl (an HTTPS page opened this run that names the rival), imageSource (a direct HTTPS picture of that exact product) and imagePage (the page the picture is on) }. Give imageSource and imagePage for every rival whose pin is missing or has no picture, so its row has a thumbnail; look at the picture first. Send every row the pin should have, existing ones included. Saved here, and on production when the run writes there, as the pin's author.",
    input_schema: obj({ pinId: num('Pin id'), competitors: { type: 'array', items: { type: 'object' } } }, ['pinId', 'competitors']),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      const rows = competitorsProblem(input.competitors);
      if (typeof rows === 'string') throw new Error(rows);
      await saveCompetitors(pinId, rows);
      const pictures = await saveCompetitorPictures(input.competitors);
      expirePinPage(pinId);
      const pushed = await pushModelPerf(pinId, 'competitors', input.competitors as unknown as Record<string, unknown>).catch((err) => {
        log.warn(`pin ${pinId}'s competitors did not reach production:`, (err as Error).message);
        return false;
      });
      await act(ctx, { tool: 'save_product_competitors', detail: `Pin ${pinId}: ${rows.length} competitor(s)${pushed ? '; prod saved' : ''}` });
      return { pinId, competitors: rows.length, pictures: pictures.saved, pictureFailures: pictures.failed, production: pushed };
    },
  },
  // --- Factory buildout profiles on plant pins (the factoryProfiles task) ---
  {
    name: 'factory_profile_gaps',
    description:
      "Construction pins that have no buildout/timeline profile, newest first: plant, factory and fab pins (tagged Manufacturing or Factory, with a construction price or a Proposed / In Progress / Completed tag) and any other pin with both a construction price and a Proposed / In Progress / Completed tag (pipelines, power plants, dams, data centres, rail), never Predicted. Each has its title, start, construction `status` tag, price, author and sourceUrl. Not every one is a build: a closure, sale, layoff or restart milestone event is skipped (pass it in `skip` and record_learning why). A pin covering several plants is split: one create_pin per plant with parentId = this pin, then a profile for each (daily-jobs.md#factoryprofiles). For each real plant research the profile by the rules in daily-jobs.md#factoryprofiles, then save with save_factory_profile. At most `limit` (default 5, at most 10) per call; `remaining` is how many more wait.",
    input_schema: obj({ limit: num('At most this many pins, default 5, at most 10'), skip: { type: 'array', items: { type: 'number' }, description: 'Pin ids already judged not a single plant build, or with too little published to profile, this run' } }),
    run: async (input, ctx) => {
      const result = await factoryGaps(int(input.limit, 5, 1, 10), Array.isArray(input.skip) ? input.skip.map(Number).filter(Number.isInteger) : []);
      await act(ctx, { tool: 'factory_profile_gaps', detail: `${result.gaps.length} plant pin(s) listed, ${result.remaining} more waiting` });
      return result;
    },
  },
  {
    name: 'save_factory_profile',
    description:
      "Saves a plant pin's factory buildout profile: { sector, status ('announced' | 'construction' | 'commissioning' | 'production' | 'offline', the project's stage today), axes (all six of scale, automation, technical, efficiency, supplyChain, workforce; each { score: 0-5 in half steps or null, basis: 'planned' | 'demonstrated' | 'unknown', reasoning, sources }; null needs basis 'unknown' and the gap named, and null is the right answer whenever no peer cohort or named capability is published), metrics (up to 12 { key: investment | employment | floorArea | siteArea | capacity | timeline | stage | products, label, value with units and planned/actual wording, basis, source }), milestones (up to 12 { label, date at the source's precision, basis, source }, in time order) }. Every source is { url (HTTPS, opened this run), title (exact), publishedDate (YYYY-MM-DD or null), quote (verbatim, at most 300 characters) } and its page must already be the pin's sourceUrl or one of its references (update_pin with addReferences first). At least three distinct metric keys, or the panel stays hidden. Saved here, and on production when the run writes there, as the pin's author.",
    input_schema: obj({ pinId: num('Pin id'), profile: { type: 'object', description: 'The profile above; source, rubricYear and assessmentDate are filled in' } }, ['pinId', 'profile']),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      const profile = buildFactoryProfile((input.profile ?? {}) as Record<string, unknown>, new Date().toISOString().slice(0, 10));
      if (typeof profile === 'string') throw new Error(profile);
      const [pin] = await db.query<{ sourceUrl: string | null }>('SELECT "sourceUrl" FROM "Pin" WHERE "id" = $1 AND "utcDeletedDateTime" IS NULL', [pinId]);
      if (!pin) throw new Error(`Pin ${pinId} not found`);
      const refs = await db.query<{ url: string }>('SELECT "url" FROM "PinReference" WHERE "pinId" = $1', [pinId]);
      const problem = factoryEvidenceProblem(profile, [...(pin.sourceUrl ? [pin.sourceUrl] : []), ...refs.map((r) => r.url)]);
      if (problem) throw new Error(problem);
      if (!(await saveFactory(pinId, profile))) throw new Error('This factory profile was set by hand and stays.');
      expirePinPage(pinId);
      const pushed = await pushModelPerf(pinId, 'factory', profile as unknown as Record<string, unknown>).catch((err) => {
        log.warn(`pin ${pinId}'s factory profile did not reach production:`, (err as Error).message);
        return false;
      });
      await act(ctx, { tool: 'save_factory_profile', detail: `Pin ${pinId}: ${profile.status}, ${profile.metrics.length} metric(s), ${profile.milestones?.length ?? 0} milestone(s)${pushed ? '; prod saved' : ''}` });
      return { pinId, status: profile.status, metrics: profile.metrics.length, milestones: profile.milestones?.length ?? 0, production: pushed };
    },
  },
  // --- Model rubrics, reviews and spec tables (the modelRubrics task) -------
  {
    name: 'model_rubric_gaps',
    description:
      "AI language/video model release or announcement pins missing their rubric, sourced spec graphs/tables, or a picture, including pins with an existing rubric, newest first. Each has kind, needs and author. Follow daily-jobs.md#modelrubrics: save_model_rubric, save_model_tables (charts and tables), check_image and update_pin (addMedia type 1, source/credit). Research official launch galleries and benchmark graphics. Never borrow sibling specs or invent graph values; record specific missing evidence. At most limit (default 5, max 10); remaining counts additional gaps.",
    input_schema: obj({ limit: num('At most this many pins, default 5, at most 10'), skip: { type: 'array', items: { type: 'number' }, description: 'Pin ids already judged not scoreable this run (a pin that is not a model release, an announcement whose release pin carries the rubric)' } }),
    run: async (input, ctx) => {
      const result = await modelRubricGaps(int(input.limit, 5, 1, 10), Array.isArray(input.skip) ? input.skip.map(Number).filter(Number.isInteger) : []);
      await act(ctx, { tool: 'model_rubric_gaps', detail: `${result.gaps.length} model pin(s) listed, ${result.remaining} more waiting` });
      return result;
    },
  },
  {
    name: 'save_model_rubric',
    description:
      "Saves a model pin's six-axis rubric and its independent reviews. kind 'llm': reasoning, coding, context, price, speed, modalities; kind 'video': resolution, duration, audio, control, speed, realism. Each 0-5 in half steps or null when not published (never guessed from a sibling model); `basis` (at most 1000 characters) names the figures and disputes; `sourceUrl` is the maker's page opened this run; `reviews` is up to 6 of { url, title, publishedDate (YYYY-MM-DD or null), quote (verbatim, at most 300 characters) } from pages you opened. Saved here, and on production when the run writes there, as the pin's author.",
    input_schema: obj(
      {
        pinId: num('Pin id'),
        kind: str("'llm' or 'video'"),
        scores: { type: 'object', description: 'The six axes for the kind, each 0-5 in half steps or null' },
        basis: str('How the scores were set, at most 1000 characters'),
        sourceUrl: str("The maker's announcement or model page"),
        reviews: { type: 'array', items: obj({ url: str('Opened page'), title: str('Exact title'), publishedDate: str('YYYY-MM-DD or empty'), quote: str('Verbatim, at most 300 characters') }, ['url', 'quote']) },
      },
      ['pinId', 'kind', 'scores', 'basis', 'reviews'],
    ),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      const kind = input.kind === 'video' ? 'video' : input.kind === 'llm' ? 'llm' : null;
      if (!kind) throw new Error("kind must be 'llm' or 'video'");
      const body = { ...(input.scores ?? {}), basis: input.basis, sourceUrl: input.sourceUrl || null, reviews: (input.reviews ?? []).map((r: Record<string, unknown>) => ({ ...r, publishedDate: r.publishedDate || null })), rubricYear: 2026, source: 'session' };
      let reviewCount: number;
      let saved: boolean;
      if (kind === 'llm') {
        const checked = llmPerfProblem(body);
        if (typeof checked === 'string') throw new Error(checked);
        reviewCount = checked.reviews?.length ?? 0;
        saved = await saveLlmPerf(pinId, checked.scores, checked);
        Object.assign(body, checked.scores, { basis: checked.basis, sourceUrl: checked.sourceUrl, reviews: checked.reviews });
      } else {
        const checked = videoPerfProblem(body);
        if (typeof checked === 'string') throw new Error(checked);
        reviewCount = checked.reviews?.length ?? 0;
        saved = await saveVideoPerf(pinId, checked.scores, checked);
        Object.assign(body, checked.scores, { basis: checked.basis, sourceUrl: checked.sourceUrl, reviews: checked.reviews });
      }
      if (!saved) throw new Error('This pin has a rubric set by hand; it is kept.');
      expirePinPage(pinId);
      const pushed = await pushModelPerf(pinId, kind === 'llm' ? 'llm-performance' : 'video-performance', body).catch(async (err) => {
        log.warn(`pin ${pinId}'s rubric did not reach production:`, (err as Error).message);
        await PinRevisit.mark(pinId, `Model rubric production API/save verification failed: ${(err as Error).message}`, { jobRunId: ctx.runId });
        return false;
      });
      await act(ctx, { tool: 'save_model_rubric', detail: `Pin ${pinId}: ${kind} rubric with ${reviewCount} review(s)${pushed ? '; prod saved' : ''}` });
      return { pinId, kind, reviews: reviewCount, production: pushed };
    },
  },
  {
    name: 'save_model_tables',
    description:
      "Saves sourced spec graphs and tables for BOTH language and video models. charts: [{title, unit, bars:[{label,value,highlight?}], note, sourceUrl, i18n?}]; tables: [{title,columns,rows,note,sourceUrl,i18n?}]. Only published figures from opened HTTPS sources; compare like-for-like benchmark versions/settings, predecessor first and this model highlighted last. Translate text for all supported locales. Each supplied collection replaces itself; omitted charts/tables are preserved. Saved here and on production when configured; preserve author and verify readbacks.",
    input_schema: obj({ pinId: num('Pin id'), charts: { type: 'array', items: { type: 'object' } }, tables: { type: 'array', items: { type: 'object' } } }, ['pinId']),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      const parsed = await modelPerformanceUpdate(pinId, input);
      // Let production retain its own omitted collection, which may differ
      // from this database's saved graphs or tables.
      const body = { ...(input.charts === undefined ? {} : { charts: parsed.charts }), ...(input.tables === undefined ? {} : { tables: parsed.tables }) };
      await savePerf(pinId, parsed.charts, parsed.tables);
      expirePinPage(pinId);
      const pushed = await pushModelPerf(pinId, 'performance', body).catch(async (err) => {
        log.warn(`pin ${pinId}'s tables did not reach production:`, (err as Error).message);
        await PinRevisit.mark(pinId, `Model graphs/tables production API/save verification failed: ${(err as Error).message}`, { jobRunId: ctx.runId });
        return false;
      });
      await act(ctx, { tool: 'save_model_tables', detail: `Pin ${pinId}: ${parsed.charts.length} graph(s), ${parsed.tables.length} spec table(s)${pushed ? '; prod saved' : ''}` });
      return { pinId, charts: parsed.charts.length, tables: parsed.tables.length, production: pushed };
    },
  },
  {
    name: 'save_model_training',
    description:
      "Saves an AI model pin's Training tiles (the Epoch AI model page's Training block, shown like a datacenter's water tile): parametersBillions (1.8 trillion = 1800), trainingComputeFlop (9.4e26), trainingHardware (e.g. 'NVIDIA GB200'), hardwarePinId (the live pin for that accelerator when one exists, found with find_pins, so the tile links to it; else null and the tile is plain text, never a search link), trainingDays, datasetSize + datasetUnit (tokens/words/images), basis ('published' by the maker or 'estimated' by Epoch AI), sourceUrl (opened HTTPS page, preferably epoch.ai/models/<slug> or the maker's report), note. Send null for every figure unpublished - the tile then reads Unknown; never guess or borrow a sibling model's figure. Replaces the whole row. Saved here and on production when configured.",
    input_schema: obj(
      { pinId: num('Pin id'), parametersBillions: { type: ['number', 'null'] }, trainingComputeFlop: { type: ['number', 'null'] }, trainingHardware: { type: ['string', 'null'] }, hardwarePinId: { type: ['number', 'null'] }, trainingDays: { type: ['number', 'null'] }, datasetSize: { type: ['number', 'null'] }, datasetUnit: { type: ['string', 'null'] }, basis: { type: ['string', 'null'], enum: [...TRAINING_BASES, null] }, sourceUrl: str('Opened HTTPS page that states the figures'), note: { type: ['string', 'null'] } },
      ['pinId', 'sourceUrl'],
    ),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      const pos = (v: unknown) => (v == null ? null : Number(v) > 0 && Number.isFinite(Number(v)) ? Number(v) : (() => { throw new Error('Figures must be positive numbers or null (unpublished).'); })());
      const text = (v: unknown, max: number) => (typeof v === 'string' && v.trim() ? v.trim().slice(0, max) : null);
      const sourceUrl = text(input.sourceUrl, 4000);
      if (!sourceUrl || !/^https?:\/\/\S+$/i.test(sourceUrl)) throw new Error('sourceUrl must be an opened HTTPS page.');
      const basis = input.basis == null ? null : String(input.basis);
      if (basis && !(TRAINING_BASES as readonly string[]).includes(basis)) throw new Error(`basis must be one of ${TRAINING_BASES.join(', ')}.`);
      const row = {
        parametersBillions: pos(input.parametersBillions), trainingComputeFlop: pos(input.trainingComputeFlop), trainingHardware: text(input.trainingHardware, 200), hardwarePinId: input.hardwarePinId == null ? null : int(input.hardwarePinId, 0, 1, 2 ** 31 - 1),
        trainingDays: pos(input.trainingDays), datasetSize: pos(input.datasetSize), datasetUnit: text(input.datasetUnit, 24), basis: basis as 'published' | 'estimated' | null, sourceUrl, note: text(input.note, 500),
      };
      if (row.datasetSize != null && !row.datasetUnit) throw new Error('datasetUnit is required with datasetSize.');
      await saveModelTraining(pinId, row);
      expirePinPage(pinId);
      const pushed = await pushModelPerf(pinId, 'model-training', row).catch(async (err) => {
        log.warn(`pin ${pinId}'s training tiles did not reach production:`, (err as Error).message);
        await PinRevisit.mark(pinId, `Model training tiles production API/save verification failed: ${(err as Error).message}`, { jobRunId: ctx.runId });
        return false;
      });
      await act(ctx, { tool: 'save_model_training', detail: `Pin ${pinId}: training tiles${pushed ? '; prod saved' : ''}` });
      return { pinId, production: pushed };
    },
  },
  // --- Performers and tickets (the eventInfo task) -------------------------
  {
    name: 'pending_event_info',
    description:
      "The next upcoming event pins (concerts, matches, conferences, festivals) whose performers and tickets were never read or were read more than 20 hours ago, never-read first, each with its pages as the browser read them - text, the links that look like tickets, and the page's own Event markup - and the rules for reading them. Read each by the rules and save every one with record_event_info (empty fields when the pages say nothing), then ask again until nothing is left.",
    input_schema: obj({ limit: num('At most this many pins, default 2, at most 4 (each takes a browser visit to up to three pages)') }),
    run: async (input) => {
      const pins = await eventPins({ hours: EVENT_INFO_HOURS, limit: int(input.limit, 2, 1, 4) });
      const due = (await eventPins({ hours: EVENT_INFO_HOURS, limit: 1000 })).length;
      if (!pins.length) return { rules: EVENT_INFO_PROMPT, pins: [], remaining: 0 };
      const { launchBrowser, closeBrowser } = await import('../scrape');
      const browser = await launchBrowser();
      try {
        const read = [];
        for (const pin of pins) {
          const pages = (await readEventPages(browser, pin, EVENT_INFO_PAGE_CHARS)).map((p) => ({ ...p, ticketLinks: p.ticketLinks.slice(0, 12) }));
          eventPagesRead().set(pin.id, pages);
          read.push({ pinId: pin.id, event: describeEvent(pin), pages: pagesForReading(pages) });
        }
        return { rules: EVENT_INFO_PROMPT, answerShape: EVENT_INFO_SCHEMA, pins: read, remaining: Math.max(0, due - pins.length) };
      } finally {
        await closeBrowser(browser);
      }
    },
  },
  {
    name: 'record_event_info',
    description:
      'Saves readings of pins handed out by pending_event_info: { pinId, performers: [{ name, type, url }], lowPrice, highPrice, priceCurrency, tiers: [{ label, price, note }], availability, onSaleDate, ticketUrl, sourceUrl } per the rules, "" or null where the pages say nothing. The page markup\'s claims win, a ticketUrl must be one of the links given, and a pin whose pages said nothing is marked checked. A row someone set by hand is kept.',
    input_schema: obj({
      readings: {
        type: 'array',
        items: obj(
          {
            pinId: num('Pin id, as handed out'),
            performers: { type: 'array', items: obj({ name: str('As billed'), type: str('Person or PerformingGroup'), url: str('Their own page if linked, else empty') }, ['name', 'type']) },
            lowPrice: { type: ['number', 'null'], description: 'Cheapest ticket, null for none quoted' },
            highPrice: { type: ['number', 'null'], description: 'Dearest ticket, null for none quoted' },
            priceCurrency: str('ISO 4217, empty with no price'),
            tiers: { type: 'array', description: 'Every named ticket price when the pages list more than one, else empty', items: obj({ label: str('As the page names it'), price: num('Price in priceCurrency, 0 for free'), note: str('Condition, else empty') }, ['label', 'price']) },
            availability: str('InStock, SoldOut, PreOrder or empty'),
            onSaleDate: str('ISO 8601 for PreOrder, else empty'),
            ticketUrl: str('Exactly one of the ticket links given, else empty'),
            sourceUrl: str('The page it mostly came from'),
          },
          ['pinId'],
        ),
      },
    }),
    run: async (input, ctx) => {
      const results: { pinId: number; stored: string }[] = [];
      for (const answer of Array.isArray(input.readings) ? input.readings : []) {
        const pinId = int(answer?.pinId, 0, 1, 2 ** 31 - 1);
        const pages = eventPagesRead().get(pinId);
        if (!pages) {
          results.push({ pinId, stored: 'not handed out by pending_event_info in this run' });
          continue;
        }
        const reading = combineReading(answer, pages);
        if (typeof reading === 'string') {
          results.push({ pinId, stored: `rejected: ${reading}` });
          continue;
        }
        if (hasEventInfo(reading.fields)) {
          const saved = await saveEventInfo(pinId, reading.fields, { source: reading.source, sourceUrl: reading.sourceUrl });
          results.push({ pinId, stored: saved ? describeReading(reading.fields) : 'kept the reading set by hand' });
          if (saved) {
            await act(ctx, { tool: 'record_event_info', pinId, detail: describeReading(reading.fields) });
            await pushEventInfo(pinId, reading).catch((err) => log.warn(`pin ${pinId}'s event info did not reach production:`, (err as Error).message));
          }
        } else {
          await markEventChecked(pinId, reading);
          await pushEventInfo(pinId, { fields: reading.fields, source: reading.source, sourceUrl: reading.sourceUrl }).catch((err) =>
            log.warn(`pin ${pinId}'s event check did not reach production:`, (err as Error).message),
          );
          results.push({ pinId, stored: 'nothing stated; marked checked' });
        }
        eventPagesRead().delete(pinId);
        try {
          expirePinPage(pinId);
        } catch {
          // Outside a request the cache is not ours to expire; the page lapses within hours.
        }
      }
      return { results };
    },
  },
  {
    name: 'pin_ads_check',
    description:
      `Reads every pin ad's Amazon listing again (the ones not read in the last 11 hours): refreshes its price, reviews and urgency line ("Only 12 left", "90-day low price", shown on its ad tile) and marks it broken when it is gone, out of stock, unbranded, or below ${MIN_AD_RATING} stars from ${MIN_AD_REVIEWS} reviews. Also stocks film pins on its own (plush, toys, figures named for the film; movieMerchandise lists what it added, at most 6 pins a run), so those need no add_pin_ad. Returns newlyBroken (each with its pin and why) and needsAds: upcoming pins with fewer than two working ads, the pins with a broken ad first, with the pin's company and categories. Call it once at the start of the pinAds task; then replace the broken ones and fill the pins a product genuinely suits with add_pin_ad.`,
    input_schema: obj({ limit: num('Listings to read, default 40, at most 80'), pins: num('Pins to list in needsAds, default 20, at most 40') }),
    run: async (input) => {
      const checked = await PinAd.check({ limit: int(input.limit, 40, 1, 80) });
      const productAds = await ProductAd.check({ limit: int(input.limit, 40, 1, 80) });
      const movieMerchandise = await stockMovieMerchandise({ limit: 6 }).catch((err) => {
        log.warn('movie merchandise failed:', (err as Error).message);
        return [];
      });
      return { ...checked, productAds, movieMerchandise, needsAds: await PinAd.needingAds({ limit: int(input.pins, 20, 1, 40) }) };
    },
  },
  {
    name: 'pin_ads',
    description: "A pin's ads, working and broken, with brand, price, stars and review count.",
    input_schema: obj({ pinId: num('Pin id') }, ['pinId']),
    run: (input) => PinAd.forPin(int(input.pinId, 0, 1, 2 ** 31 - 1)),
  },
  {
    name: 'add_pin_ad',
    description:
      `Advertises an Amazon product on a pin. \`url\` must be an amazon.com product link that came back from a search or fetch in this run (any form with /dp/<ASIN>; tracking is dropped, the Associates tag is added when served). The tool reads the listing and refuses it unless it is in stock with a brand, at least ${MIN_AD_RATING} stars and ${MIN_AD_REVIEWS} reviews - say what it refused and try another. brandMatchesPin says whether the listing's brand is the pin's company; prefer a match (a Tamiya kit on a Tamiya pin), then the best-reviewed trusted brand that suits what the pin is about. Never a product that has nothing to do with the pin, never a restricted product (vapes, tobacco, weapons).`,
    input_schema: obj({ pinId: num('Pin id'), url: str('amazon.com product link'), reason: str('Why this suits the pin') }, ['pinId', 'url', 'reason']),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      const result = await PinAd.add(pinId, String(input.url));
      if ('added' in result) await act(ctx, { tool: 'add_pin_ad', pinId, title: result.added.title, detail: `${input.reason} (${result.added.brand}, ${result.added.rating} stars / ${result.added.reviewCount} reviews${result.brandMatchesPin ? ', brand matches the pin' : ''})` });
      return result;
    },
  },
  {
    name: 'remove_pin_ad',
    description: "Drops a pin's ad that no longer suits it (use for a broken one you have replaced, or one that was a poor fit).",
    input_schema: obj({ pinId: num('Pin id'), asin: str('The ad\'s ASIN') }, ['pinId', 'asin']),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      const removed = await PinAd.remove(pinId, String(input.asin));
      if (removed) await act(ctx, { tool: 'remove_pin_ad', pinId, detail: String(input.asin) });
      return { removed };
    },
  },
  {
    name: 'holiday_ads_check',
    description:
      `The holidayAds task's first call. Reads every holiday ad's Amazon listing again (the ones not read in the last 11 hours): refreshes price, reviews, picture and price tier, and marks one broken when it is gone, out of stock, unbranded, or below ${MIN_HOLIDAY_AD_RATING} stars from ${MIN_HOLIDAY_AD_REVIEWS} reviews. Then stocks the holidays coming up (ads run from a month before a holiday to three weeks after, and are stocked two weeks ahead of that) and, three a run, any other holiday a pin falls on (that pin's page shows its goods whatever the day): for each price tier - inexpensive, middle, expensive - short of two working ads it searches Amazon with the holiday's own searches and adds the best-reviewed listings that name the holiday or its traditional goods. Returns newlyBroken, added (each with its tier, price, stars and reviews), lacking (tiers still short, and why) and problems (a search Amazon refused). The searches are mechanical: review every item in added and drop, with remove_holiday_ad, anything that is not truly traditional for that holiday (a supplement that shares an ingredient, a generic party decoration, a product for another holiday).`,
    input_schema: obj({ limit: num('Listings to read, default 40, at most 80') }),
    run: async (input, ctx) => {
      const checked = await HolidayAd.check({ limit: int(input.limit, 40, 1, 80) });
      const stocked = await HolidayAd.fill();
      for (const a of stocked.added) await act(ctx, { tool: 'holiday_ads_check', detail: `${a.holiday} ${a.tier}: ${a.title.slice(0, 90)} ($${a.price}, ${a.rating} stars / ${a.reviews} reviews)` });
      return { ...checked, ...stocked, coverage: await HolidayAd.coverage() };
    },
  },
  {
    name: 'storm_tracks',
    description:
      "The stormTracks task's only call. Reads NASA EONET's severe-storm events from the last 30 days (positions and winds from JTWC and NOAA NHC every six hours) and keeps the storm pins current as @QuakeDesk: a storm that reached 64 knots with no pin yet becomes a confirmed Disaster pin (title, description, first position, track and three NASA satellite pictures); a pinned storm whose track grew or ended gets its track, end date, peak, description and pictures brought up to date. Returns created, updated (with the new track length and whether it ended) and unchanged. Writes to production when the run does. The saved text changes for updated pins, so every created and updated pin needs its translations refreshed afterwards.",
    input_schema: obj({ days: num('Days of storms to read, default 30, at most 60'), dry: { type: 'boolean', description: 'Report what would change without saving' } }),
    run: async (input, ctx) => {
      const result = await syncStorms(jobStormTransport, { days: int(input.days, 30, 1, 60), dry: input.dry === true });
      for (const c of result.created) await act(ctx, { tool: 'storm_tracks', pinId: c.id || undefined, title: c.title, detail: 'storm pin created' });
      for (const u of result.updated) await act(ctx, { tool: 'storm_tracks', pinId: u.id, title: u.title, detail: `track now ${u.points} points${u.ended ? ', storm ended' : ''}` });
      return { ...result, translationsDue: [...result.created, ...result.updated].map((p) => p.id).filter(Boolean) };
    },
  },
  {
    name: 'person_trades_update',
    description:
      "The personTrades task's only call. Reads the House Clerk's periodic transaction reports for this year, the Senate's eFD reports from the last 30 days (or, with senateFile, a browser export of them: the live site refuses this server) and the executive branch's OGE 278-T reports (president, VP, cabinet), saves every filing not stored yet to the people's pages (telling the people watching each person), and - when the run writes to production - sends the filings filed in the last 21 days to production, whose watchers are told of the new ones. Returns filings and trades newly stored here, what production added (and any bioguide ids it has no page for), members with no person page (unmatched) and filings that failed to read. Mechanical: nothing to review except unmatched and failed.",
    input_schema: obj({ days: num('Days of Senate reports to read, default 30, at most 120'), senateFile: str('Path to a Senate eFD export JSON made in the owner\'s Chrome (skill senate-trades-browser); read instead of the live site, which refuses this server') }),
    run: async (input, ctx) => {
      const result = await importTrades({ house: true, senate: true, executive: true, days: int(input.days, 30, 1, 120), senateFile: typeof input.senateFile === 'string' && input.senateFile.trim() ? input.senateFile.trim() : undefined });
      let prod: { added: number; missing: string[] } | null = null;
      if (process.env.JOBS_PROD_BASE?.trim()) {
        prod = { added: 0, missing: [] };
        // A person with no bioguide id is sent by id, and ids differ between here and production: look them up by name there.
        const prodIds = await prodPeopleByName(process.env.JOBS_PROD_BASE!.trim());
        const filings = (await recentFilings(21)).flatMap((f: Record<string, any>) => {
          const { personName, ...rest } = f;
          if (!rest.personId) return [rest];
          const id = prodIds.get(personName);
          if (!id) {
            prod!.missing.push(personName);
            return [];
          }
          return [{ ...rest, personId: id }];
        });
        for (const batch of filingBatches(filings)) {
          const r = await personTradesRequest(batch);
          prod.added += r.added;
          prod.missing.push(...r.missing);
        }
      }
      await act(ctx, { tool: 'person_trades_update', detail: `${result.trades} trades in ${result.filings} new filings${prod ? `; prod added ${prod.added}` : ''}` });
      return { ...result, unmatched: result.unmatched.slice(0, 40), failed: result.failed.slice(0, 20), production: prod };
    },
  },
  {
    name: 'ticker_alerts_update',
    description:
      "The tickerAlerts task's only call. Reads the daily prices of every ticker readers added to the trades pages (\"Add my ticker\") and tells each reader, in the bell and by Web Push, of a new high-volume up or down day (close up or down on at least 2x the 50-day average volume, in the last few days and not before they added it), once per stock and session. Runs here and, when the run writes to production, on production for production's readers. Returns, for each, the stocks held, those with no price data (unchecked) and the alerts newly sent. Mechanical: nothing to review except unchecked and an error.",
    input_schema: obj({}),
    run: async (_input, ctx) => {
      const here = await checkTickerAlerts();
      const production = await tickerAlertsRequest().catch((err) => ({ error: (err as Error).message }));
      await act(ctx, { tool: 'ticker_alerts_update', detail: `${here.symbols} stocks, ${here.sent} alerts${production ? ('error' in production ? '; production failed' : `; production ${production.symbols} stocks, ${production.sent} alerts`) : ''}` });
      return { ...here, production };
    },
  },
  {
    name: 'stock_outlook_evidence',
    description:
      "The stockOutlook task's first call. For the 30 stocks most covered by pins from a week back to a week ahead (company, related and supplier tickers): pin count, mean pin sentiment (-1..1), the newest pin titles with ids, the last close and 5-session change, the up/down streak, distance above the 200-week average and any high-volume days in the last 14 days, and `searchInterest` (Google search interest in the ticker over the last `searchInterestDays` days: `now` and `peak` 0-100 against the busiest hour, `lastDay` the last 24 hours against the days before as a ratio, null when Google gave nothing; a surge with no news behind it is worth a search of your own); plus `current`, the picks now saved. Read from production when the run writes there (`source`), else the local database with a `warning` that it may be stale: then confirm dates of cited pins with get_pin first. Weigh it with what pins_this_week, pins_changed_since_last_run and your own searches show, then choose ONE bullish and ONE bearish stock for the week.",
    input_schema: obj({}),
    run: () => stockOutlookEvidence(),
  },
  {
    name: 'save_stock_outlook',
    description:
      "Saves the week's top bullish and bearish stock for the Notable trades page, here and on production when the run writes there; each side is replaced. `picks`: exactly [{ side: 'bullish'|'bearish', symbol, name, weekOf (the Monday of the week, YYYY-MM-DD), rationale (YOUR OWN words, 40-600 characters: the catalysts and price/volume signals, with the dates they land), evidence: [{ pinId, title }] (1-6 pins the reasoning rests on, pins that exist) }]. The two symbols must differ. A projection from public news, never a price target or advice: say what would change the view. Pick from stocks the pins actually name; never invent a catalyst. Every cited pin must exist (its title is replaced by the pin's own) and any date in the reasoning must match the pin's start date and the company's own announcement.",
    input_schema: obj({ picks: { type: 'array', items: { type: 'object' }, description: 'The bullish and bearish pick' } }, ['picks']),
    run: async (input, ctx) => {
      const out = await saveOutlook((Array.isArray(input.picks) ? input.picks : []).slice(0, 2) as never);
      await act(ctx, { tool: 'save_stock_outlook', detail: `${out.saved} picks${out.production ? ('error' in out.production ? '; production failed' : '; production saved') : ''}` });
      return out;
    },
  },
  {
    name: 'save_stock_week_forecast',
    description:
      "Part of the stockOutlook task: saves each high-volume ticker's forecast move for this week, here and on production when the run writes there; the Notable trades panels show it beside the move actually made, and the reason on hover. `forecasts`: [{ symbol, weekOf (this week's Monday, YYYY-MM-DD), predictedPct (percent, 2 = +2%, from -100 to 500), reason (YOUR OWN words, 30-400 characters: the catalyst or price/volume signal and its date) }], up to 60. Always include the two picks saved by save_stock_outlook (their panel shows the same forecast), and cover the tickers in stock_outlook_evidence's stocks and any whose high-volume day is on the panels (high-volume days in the last 14 days). A projection from public news and prices, never a price target or advice; never invent a catalyst. A ticker's initial forecast percentage for a week is locked once saved; subsequent saves for the same week record the updated percentage (shown in the tooltip) and refresh the reason.",
    input_schema: obj({ forecasts: { type: 'array', items: { type: 'object' }, description: 'One forecast per ticker' } }, ['forecasts']),
    run: async (input, ctx) => {
      const out = await saveWeekForecastItems((Array.isArray(input.forecasts) ? input.forecasts : []).slice(0, 60) as never);
      await act(ctx, { tool: 'save_stock_week_forecast', detail: `${out.saved} forecasts${out.production ? ('error' in out.production ? '; production failed' : '; production saved') : ''}` });
      return out;
    },
  },
  {
    name: 'trader_positions_status',
    description:
      "The traderPositions task's first call. Lists the followed traders (Michael Burry, HFIR, Shrubstack) with their archive address, how many positions are stored, the newest stored trade date and the last 25 stored positions (ticker, instrument, action, date, source). Compare with the traders' newest posts opened in the owner's Chrome (@browser) and save only what is not stored.",
    input_schema: obj({}),
    run: async (_input, ctx) => {
      const out = [];
      for (const trader of TRADER_SOURCES) {
        const rows = await TraderPosition.list(trader.slug);
        out.push({ ...trader, stored: rows.length, newestTradeDate: rows[0]?.tradeDate ?? null, recent: rows.slice(0, 25).map((r) => ({ ticker: r.ticker, instrument: r.instrument, action: r.action, tradeDate: r.tradeDate, sourceUrl: r.sourceUrl })) });
      }
      await act(ctx, { tool: 'trader_positions_status', detail: `${out.map((t) => `${t.slug} ${t.stored}`).join(', ')}` });
      return out;
    },
  },
  {
    name: 'save_trader_positions',
    description:
      "Saves newly disclosed trader positions, here and on production when the run writes there; a new one is pushed once to premium subscribers and its estimated entry price is read from the close on the trade date. One entry per ticker and move: { traderSlug (michael-burry, hfir or shrubstack), traderName, ticker (US ticker; the underlying for options), instrument (stock|call|put|short), action (buy|sell|hold|swap), tradeDate (YYYY-MM-DD, the post's date unless the post dates the trade), summary (YOUR OWN words, at most 280 characters: what was done and why; never the author's sentences), sourceUrl (the https post), sourceTitle (its exact title), and for a call or put strikePrice (number) and expirationDate (YYYY-MM-DD) exactly as the post states them, null when it does not }. Only moves the post states the trader made; never infer one. A move already stored is skipped.",
    input_schema: obj(
      { positions: { type: 'array', items: { type: 'object' }, description: 'The positions to save, at most 30' } },
      ['positions'],
    ),
    run: async (input, ctx) => {
      const list = (Array.isArray(input.positions) ? input.positions : []).slice(0, 30) as Record<string, unknown>[];
      const clean = list.map((raw) => {
        const text = (k: string) => String(raw[k] ?? '').trim();
        const trader = TRADER_SOURCES.find((t) => t.slug === text('traderSlug'));
        if (!trader) throw new Error(`Unknown trader ${text('traderSlug')}`);
        if (!INSTRUMENTS.includes(text('instrument') as never) || !ACTIONS.includes(text('action') as never)) throw new Error(`Bad instrument or action for ${text('ticker')}`);
        if (!/^\d{4}-\d{2}-\d{2}$/.test(text('tradeDate')) || !/^https:\/\//.test(text('sourceUrl')) || !text('ticker') || !text('summary')) throw new Error(`Incomplete position for ${text('ticker')}`);
        return { traderSlug: trader.slug, traderName: trader.name, ticker: text('ticker').toUpperCase(), instrument: text('instrument'), action: text('action'), tradeDate: text('tradeDate'), summary: text('summary').slice(0, 280), sourceUrl: text('sourceUrl'), sourceTitle: text('sourceTitle'), strikePrice: Number(raw.strikePrice) > 0 ? Number(raw.strikePrice) : null, expirationDate: /^\d{4}-\d{2}-\d{2}$/.test(text('expirationDate')) ? text('expirationDate') : null };
      });
      let added = 0;
      for (const p of clean) if (await addPosition(p as never)) added++;
      const production = await traderPositionsRequest(clean).catch((err) => ({ error: (err as Error).message }));
      await act(ctx, { tool: 'save_trader_positions', detail: `${added} of ${clean.length} new${production && 'added' in production ? `; prod added ${production.added.length}` : ''}` });
      return { added, skipped: clean.length - added, production };
    },
  },
  {
    name: 'person_campaigns_update',
    description:
      "The personCampaigns task's only call. Campaign finance changes with the FEC's quarterly reports (due April 15, July 15, October 15 and January 31), so this does nothing (returns due: false) until a deadline has passed by three days and has not been refreshed for yet. When due it reads the FEC bulk files for the current two-year cycle and the one before (weball, pas2, cm), replaces each matched member's campaign finance on their page - totals, money sources, top PACs and the other candidates in the race - sends the same to production when the run writes there, and records the deadline so it runs once. Returns due, deadline, people saved, people with no FEC match, cycles the FEC has no files for yet, and what production saved. The match is mechanical (state, office, district, name); nothing to review beyond a surprising drop in people saved.",
    input_schema: obj({}),
    run: async (_input, ctx) => {
      const now = new Date();
      const { due, deadline } = campaignRefreshDue(now, await getCampaignRefreshDeadline());
      if (!due) return { due: false, deadline };
      const cycle = cycleOf(now);
      const { byPerson, unmatched, skippedCycles } = await importCampaigns({ cycles: [cycle, cycle - 2] });
      if (!byPerson.size) throw new Error(`No campaign finance read for ${cycle}; not marking ${deadline} done`);
      for (const [id, cycles] of byPerson) await PersonCampaign.replace(id, cycles);
      let production: { saved: number; missing: string[] } | null = null;
      if (process.env.JOBS_PROD_BASE?.trim()) {
        production = { saved: 0, missing: [] };
        const bioguides = new Map((await db.query<{ id: number; bioguideId: string }>(`SELECT "id", "bioguideId" FROM "Person" WHERE "bioguideId" IS NOT NULL`)).map((r) => [r.id, r.bioguideId]));
        const entries = [...byPerson].filter(([id]) => bioguides.has(id)).map(([id, cycles]) => ({ bioguideId: bioguides.get(id), cycles }));
        for (let i = 0; i < entries.length; i += 20) {
          const r = await personCampaignsRequest(entries.slice(i, i + 20));
          production.saved += r.saved;
          production.missing.push(...r.missing);
        }
      }
      // Only after every write above succeeded, so a failure is retried next run.
      await setCampaignRefreshDeadline(deadline);
      await act(ctx, { tool: 'person_campaigns_update', detail: `${deadline} filings: ${byPerson.size} people${production ? `; prod saved ${production.saved}` : ''}` });
      return { due: true, deadline, saved: byPerson.size, unmatched: unmatched.length, skippedCycles, production };
    },
  },
  {
    name: 'pending_ad_translations',
    description: 'Enabled sponsored ads (including admin-owned ads) missing translations. Returns exact title/body, sourceHash and missingLocales. Translate these yourself; no extra model call. Follow nextAfter until null, even when a page has no pending ads. Reads production when JOBS_PROD_BASE is set, otherwise local.',
    input_schema: obj({ after: num('Last scanned ad ID; start at 0'), limit: num('Ads to scan per page, 1–25') }),
    run: (input) => sponsoredTranslationRequest('GET', `/api/admin/sponsored-ads/translations?after=${int(input.after, 0, 0, Number.MAX_SAFE_INTEGER)}&limit=${int(input.limit, 25, 1, 25)}`),
  },
  {
    name: 'save_ad_translations',
    description: 'Save session-written translations for one ad using its exported sourceHash. Translate every missing locale, preserving prices, currency, names and conditions. Does not enable opted-out ads or change copy, links, pictures, budget or frequency. A stale hash is refused: fetch again and translate current copy.',
    input_schema: obj({ adId: num('Ad ID'), sourceHash: str('Hash from pending_ad_translations'), translations: { type: 'object', description: 'Locale-keyed objects with title and body. Empty source body stays empty.', additionalProperties: { type: 'object', properties: { title: { type: 'string' }, body: { type: 'string' } }, required: ['title', 'body'], additionalProperties: false } } }, ['adId', 'sourceHash', 'translations']),
    run: async (input, ctx) => {
      const id = int(input.adId, 0, 1, Number.MAX_SAFE_INTEGER);
      if (!id) throw new Error('adId must be a positive integer');
      const result = await sponsoredTranslationRequest('POST', `/api/admin/sponsored-ads/${id}/translations`, { sourceHash: input.sourceHash, translations: input.translations });
      await act(ctx, { tool: 'save_ad_translations', detail: `Ad ${id}: saved ${result.saved} translations (${result.locales?.join(', ')})` });
      return result;
    },
  },
  {
    name: 'holiday_ads',
    description: "A holiday's ads (an id from the catalog: mid-autumn, diwali, hanukkah, halloween...), working and broken, with tier, brand, price, stars and review count.",
    input_schema: obj({ holiday: str('Holiday id, e.g. mid-autumn') }, ['holiday']),
    run: (input) => HolidayAd.forHoliday(String(input.holiday)),
  },
  {
    name: 'add_holiday_ad',
    description:
      `Advertises an Amazon product for a holiday, for the shortfalls holiday_ads_check reports in lacking (a tier with fewer than two ads - the prices that split inexpensive from middle from expensive are the holiday's budget in the catalog; the tool sets the tier from the price). \`url\` must be an amazon.com product link that came back from a search or fetch in this run (any form with /dp/<ASIN>). The tool reads the listing and refuses it unless it is in stock with a brand, at least ${MIN_HOLIDAY_AD_RATING} stars and ${MIN_HOLIDAY_AD_REVIEWS} reviews - say what it refused and try another. Only goods traditionally tied to the holiday (what people eat, give, wear, light or decorate with that day: mooncakes and mooncake molds for the Mid-Autumn Festival, a menorah for Hanukkah), never a restricted product (alcohol, vapes, tobacco, weapons, adult products) and never a supplement.`,
    input_schema: obj({ holiday: str('Holiday id, e.g. mid-autumn'), url: str('amazon.com product link'), reason: str('Why it is traditional for the holiday') }, ['holiday', 'url', 'reason']),
    run: async (input, ctx) => {
      const result = await HolidayAd.add(String(input.holiday), String(input.url));
      if ('added' in result) await act(ctx, { tool: 'add_holiday_ad', title: result.added.title, detail: `${input.holiday} ${result.added.tier}: ${input.reason} ($${result.added.price}, ${result.added.rating} stars / ${result.added.reviewCount} reviews)` });
      return result;
    },
  },
  {
    name: 'horoscopes_needed',
    description:
      "The horoscopes task's first call. Works out each user's transits (the planets' positions today and tomorrow, UTC days, against the natal chart from their birthday - and their birth time and place when they gave them) and returns what still has no reading: `transits` - each distinct set of aspects (`key`, exactly as to be saved; `aspects`, readable) with its `day` and how many `users` have it - and `signs`, the users with nothing in aspect that day, who get their sun sign's reading instead. Write each one yourself and save it with save_horoscope; the site never calls an LLM for these. Biggest groups first. Returns days, transits, signs and totalMissing.",
    input_schema: obj(),
    run: async () => {
      const now = Date.now();
      const days = [dayKeyIn(now, 'UTC'), dayKeyIn(now + 86_400_000, 'UTC')];
      // A run that writes to production works out the keys from production's own users and charts.
      const source = await prodHoroscopeSource(days).catch((err) => {
        log.warn('production horoscope inputs unavailable, using local:', (err as Error).message);
        return null;
      });
      const needed = await DailyHoroscope.needed(days, source ?? undefined);
      return { days, ...needed, totalMissing: needed.transits.length + needed.signs.length };
    },
  },
  {
    name: 'save_horoscope',
    description:
      "Saves one reading for one UTC day, replacing any: pass `transits` (a key exactly as horoscopes_needed gave it) for a set of aspects, or `sign` (lowercase, e.g. sagittarius) for a sun sign. 2-4 sentences, under 90 words, plain warm second person. For a set of transits, ground it in those aspects - what the planet in aspect to that part of the chart stirs up (Sun conjunct Pluto: intensity, repair, taking back control) - without jargon beyond naming the main aspect once; for a sign, a mood, one area of life to lean into and one small thing to try. Specific, never interchangeable with another entry's text; no medical, financial, legal or fear-based claims, no predictions of events, no dates, never naming the user. Original wording only: do not copy any horoscope site.",
    input_schema: obj({ transits: str('A transits key from horoscopes_needed'), sign: str('Lowercase sun sign, instead of transits'), day: str('UTC day, YYYY-MM-DD'), text: str('The reading') }, ['day', 'text']),
    run: async (input, ctx) => {
      const day = String(input.day);
      const text = String(input.text);
      const key = typeof input.transits === 'string' && input.transits.trim() ? input.transits : null;
      const sign = typeof input.sign === 'string' ? input.sign.toLowerCase() : '';
      const saved = key ? await DailyHoroscope.saveTransit(key, day, text) : await DailyHoroscope.save(sign, day, text);
      let pushed = false;
      if (saved) {
        pushed = await pushHoroscope(key ? 'TransitHoroscope' : 'DailyHoroscope', key ? { transits: key, day, text } : { sign, day, text }).catch((err) => {
          log.warn(`the ${key ?? sign} reading for ${day} did not reach production:`, (err as Error).message);
          return false;
        });
        await act(ctx, { tool: 'save_horoscope', detail: `${key ?? sign} ${day}${pushed ? ' (prod saved)' : ''}`.slice(0, 120) });
      }
      return { saved, production: pushed };
    },
  },
  {
    name: 'remove_holiday_ad',
    description: "Drops a holiday's ad that is not truly traditional for it, or that a better listing replaces.",
    input_schema: obj({ holiday: str('Holiday id'), asin: str("The ad's ASIN") }, ['holiday', 'asin']),
    run: async (input, ctx) => {
      const removed = await HolidayAd.remove(String(input.holiday), String(input.asin));
      if (removed) await act(ctx, { tool: 'remove_holiday_ad', detail: `${input.holiday} ${input.asin}` });
      return { removed };
    },
  },
  {
    name: 'find_pins',
    description:
      'The already-pinned test: live pins whose title has every word of `text` (whole words, punctuation ignored) or whose source is exactly `sourceUrl`, optionally within `windowDays` of the ISO date `around`. Run it before creating any pin.',
    input_schema: obj({ text: str('Words of the title'), sourceUrl: str('Exact source URL'), around: str('ISO date'), windowDays: num('Days either side, default 30') }),
    run: (input) => signals.findPins({ text: input.text, sourceUrl: input.sourceUrl, around: input.around, windowDays: int(input.windowDays, 30, 1, 3650) }),
  },
  {
    name: 'get_pin',
    description: "One pin's full JSON as the API serves it: fields, media, references, tags, categories, author.",
    input_schema: obj({ pinId: num('Pin id') }, ['pinId']),
    run: (input) => getPin(int(input.pinId, 0, 1, 2 ** 31 - 1)),
  },
  {
    name: 'pin_health_scan',
    description:
      "Checks up to `limit` (default 25) of the pins most worth checking (this week's, the next month's, the most opened) and returns only those with problems: a picture that 404s or is no longer an image, a removed or unembeddable YouTube video, a deleted X post, a dead source. 'blocked' (403/429) is not broken - leave those.",
    input_schema: obj({ limit: num('Pins to check, default 25, at most 60') }),
    run: async (input) => {
      const ids = await pinsToCheck(int(input.limit, 25, 1, 60));
      const found = [];
      for (const { id } of ids) {
        const health = await checkPinHealth(id);
        if (health?.problems.length) found.push(health);
      }
      return { checked: ids.length, withProblems: found };
    },
  },
  {
    name: 'check_pin_health',
    description: "One pin's media, source and (with references: true) reference links, each as ok or with its problem.",
    input_schema: obj({ pinId: num('Pin id'), references: { type: 'boolean' } }, ['pinId']),
    run: (input) => checkPinHealth(int(input.pinId, 0, 1, 2 ** 31 - 1), { references: !!input.references }),
  },
  {
    name: 'read_okf',
    description:
      "Reads a page of the Open Knowledge Format docs (docs/okf), the strategy these jobs follow: e.g. scraping/strategy.md, scraping/fields.md, scraping/enrichment.md, scraping/sources.md, scraping/verticals.md, scraping/learnings.md (long - pass `search` to get only the sections that mention a word). `offset` pages through a long file.",
    input_schema: obj({ path: str('Path under docs/okf'), search: str('Only sections mentioning this'), offset: num('Character offset') }, ['path']),
    run: (input) => readOkf(String(input.path), input.search ? String(input.search) : undefined, int(input.offset, 0, 0, 10_000_000)),
  },

  // --- What Claude cannot do natively ------------------------------------
  {
    name: 'read_page',
    description:
      "A page's text as a real browser sees it: a headless Chrome render when a plain fetch is blocked or the page builds itself with JavaScript, a YouTube video's transcript, a podcast episode's transcript, an X post's text, a scanned PDF's OCR. Use it when your own web fetch fails or comes back empty. `offset` pages through long text.",
    input_schema: obj({ url: str('http(s) URL'), offset: num('Character offset') }, ['url']),
    run: async (input) => {
      const found = await fetchSourceText(String(input.url));
      const offset = int(input.offset, 0, 0, found.text.length);
      return { title: found.title, length: found.text.length, offset, text: found.text.slice(offset, offset + PAGE_CHARS) };
    },
  },
  {
    name: 'scrape_url',
    description:
      "The app's whole scrape of a URL into a draft pin: headless Chrome, the page's own metadata (Open Graph, JSON-LD), its pictures and embedded videos, picture and video top-up, trailer and ratings for screen media, studio HQ, and the field extraction. When the app's own API key has no credit, the draft carries `llmTasks` (extract, references) for you to answer yourself - merge your answers over the draft. Review the draft against the quality bar before create_pin.",
    input_schema: obj({ url: str('The source URL'), curator: str('The curator the pin would be posted as'), note: str('What the pin is about, when the page covers more than one event') }, ['url', 'curator']),
    run: async (input) => {
      const draft = await scrapeUrl(String(input.url), String(input.curator), input.note ? String(input.note) : undefined);
      // The tasks carry the app's own prompts and up to 60,000 characters of
      // page text, which would crowd the draft out of one tool result. The
      // model reads the page itself and has the field rules
      // (scraping/fields.md), so each task keeps only what it is and, for
      // the extraction, the schema its answer fills.
      if (Array.isArray(draft.llmTasks)) {
        draft.llmTasks = draft.llmTasks.map((task: { stage: string; schema?: unknown }) =>
          task.stage === 'extract'
            ? { stage: 'extract', todo: 'Read the page and fill these fields yourself (rules: read_okf scraping/fields.md); merge them over the draft.', schema: task.schema }
            : { stage: task.stage, todo: 'Find up to 5 independent references at confidence 70+ and write the cited longFormSummary (rules: read_okf scraping/enrichment.md).' },
        );
      }
      return draft;
    },
  },
  {
    name: 'check_image',
    description:
      "Downloads and decodes a picture: its size, type and fingerprint, and - with pinId - whether it is a near-duplicate of a picture that pin already has (the same image at another size or from another CDN). Use before adding a picture; skip anything under about 400px wide or that repeats one the pin has.",
    input_schema: obj({ url: str('Picture URL'), pinId: num('Compare with this pin\'s pictures') }, ['url']),
    run: async (input) => {
      const found = await inspectImage(String(input.url));
      if (!input.pinId) return found;
      const rows = await db.query(
        `SELECT "m".* FROM "PinMedium" AS "pm" JOIN "Medium" AS "m" ON "m"."id" = "pm"."mediumId" WHERE "pm"."pinId" = $1 AND "pm"."utcDeletedDateTime" IS NULL AND "m"."type" = $2`,
        [input.pinId, String(mediumID.image)],
      );
      const repeats = [];
      for (const row of rows) {
        const hash = await imageHashOf(new Medium(row));
        if (hash && hashDistance(hash, found.hash) <= NEAR_DUPLICATE_DISTANCE) repeats.push({ mediumId: row.id, originalUrl: row.originalUrl });
      }
      return { ...found, repeatsPictureOnPin: repeats };
    },
  },

  // --- Writes ----------------------------------------------------------
  {
    name: 'create_pin',
    description: `Posts a new pin through the real API as a curator: ${Object.entries(CURATORS)
      .map(([h, v]) => `${h} (${v})`)
      .join('; ')}. \`pin\` is the POST /api/pins body: title, description, sourceUrl, utcStartDateTime, utcEndDateTime, allDay, dateConfidence, dateConfidenceReasoning, address, latitude, longitude, price, priceCurrency, company, companyWikiUrl, categories (from the fixed list), tags, media [{type: 1 picture | 3 YouTube, originalUrl}], references [{url, title, confidence, publishedDate, reasoning}], longFormSummary (HTML list, each point cited), stocks, parentId. Run find_pins first; the route also rejects a source URL already pinned.`,
    input_schema: obj({ curator: str('Curator handle, e.g. @TechDesk'), pin: { type: 'object', description: 'The pin body' }, why: str('One line: why this event is worth a pin now') }, ['curator', 'pin', 'why']),
    run: async (input, ctx) => {
      const pin = (input.pin ?? {}) as Record<string, unknown>;
      if (!pin.title || !pin.utcStartDateTime || !pin.sourceUrl) throw new Error('pin needs at least title, utcStartDateTime and sourceUrl');
      if (ctx.created >= ctx.maxNewPins) throw new Error(`This run's limit of ${ctx.maxNewPins} new pins is reached; report the rest as candidates instead.`);
      // Counted before the first await, so calls made in parallel cannot
      // overshoot the limit, and given back if nothing is created.
      ctx.created++;
      try {
        const existing = await signals.findPins({ sourceUrl: String(pin.sourceUrl) });
        if (existing.length) throw new Error(`Already pinned: ${existing.map((p) => `#${p.id} ${p.title}`).join('; ')}. Add it as a reference there instead.`);
        const saved = await createPin(String(input.curator), pin);
        await act(ctx, { tool: 'create_pin', pinId: saved.id, title: saved.title, detail: `${input.curator}: ${input.why}` });
        // Flagged, not refused: the pin is posted, the run is told what to add.
        const flags = newPinFlags({ ...pin, ...saved } as Parameters<typeof newPinFlags>[0]);
        return flags.length ? { created: saved.id, title: saved.title, needs: flags } : { created: saved.id, title: saved.title };
      } catch (err) {
        ctx.created--;
        throw err;
      }
    },
  },
  {
    name: 'update_pin',
    description:
      "Edits a pin through the real API as its curator or an authenticated admin. `patch` holds only the fields that change (e.g. parentId to thread the pin, title, description, longFormSummary, dateConfidence, utcStartDateTime), plus the helpers addReferences [{url, title, confidence, publishedDate, reasoning}], addMedia [{type, originalUrl}] and removeMediumIds [ids]; everything else is kept. Uses authenticated admin fallback for non-curator authors, preserving ownership, and reads the saved pin back. Repair verified identity/content mismatches in this run; an allowlist mismatch alone is not a reason to defer.",
    input_schema: obj({ pinId: num('Pin id'), patch: { type: 'object', description: 'Changed fields and helpers' }, reason: str('What changed and on what evidence') }, ['pinId', 'patch', 'reason']),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      if (ctx.maxUpdates !== null && ctx.updated >= ctx.maxUpdates) throw new Error(`This run's limit of ${ctx.maxUpdates} updates is reached; mark the rest for revisiting.`);
      const patch = (input.patch ?? {}) as PinPatch;
      ctx.updated++;
      const saved = await updatePin(pinId, patch).catch((err) => {
        ctx.updated--;
        throw err;
      });
      await act(ctx, { tool: 'update_pin', pinId, title: saved.title, detail: `${input.reason} [${Object.keys(patch).join(', ')}]` });
      return { updated: pinId, title: saved.title };
    },
  },
  {
    name: 'mark_revisit',
    description: "Marks a pin to be looked at again, with what needs doing: something you could not fix now, a pin you may not edit, a date that should firm up later. The midnight job works these.",
    input_schema: obj({ pinId: num('Pin id'), reason: str('What needs doing and why') }, ['pinId', 'reason']),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      const marked = await PinRevisit.mark(pinId, String(input.reason), { jobRunId: ctx.runId });
      await act(ctx, { tool: 'mark_revisit', pinId, detail: String(input.reason) });
      return { marked };
    },
  },
  {
    name: 'resolve_revisit',
    description: "Closes a pin's open revisit mark with what was done (or why nothing needed doing).",
    input_schema: obj({ pinId: num('Pin id'), resolution: str('What was done') }, ['pinId', 'resolution']),
    run: async (input, ctx) => {
      const pinId = int(input.pinId, 0, 1, 2 ** 31 - 1);
      const resolved = await PinRevisit.resolve(pinId, String(input.resolution), ctx.runId);
      if (resolved) await act(ctx, { tool: 'resolve_revisit', pinId, detail: String(input.resolution) });
      return { resolved };
    },
  },
  {
    name: 'record_learning',
    description:
      'Records something this run taught that should change how the next runs work: a source that blocks, a rule that misfired, a category that turned out to have no future to pin. The newest are read back into every run\'s instructions and added to the OKF learnings log.',
    input_schema: obj({ topic: str('A few words: the source, task or rule'), text: str('What was learned, concretely, and what to do differently') }, ['topic', 'text']),
    run: async (input, ctx) => {
      await JobRun.addLearning(ctx.runId, { at: new Date().toISOString(), topic: String(input.topic).slice(0, 120), text: String(input.text).slice(0, 2000) });
      return { recorded: true };
    },
  },
];

export const TOOLS_BY_NAME = new Map(TOOLS.map((t) => [t.name, t]));

// Runs a tool by name and gives back the text the model reads: the result as
// JSON, cut to MAX_RESULT_CHARS, or the error as a message it can act on.
export async function runTool(name: string, input: Record<string, any>, ctx: JobContext): Promise<{ text: string; isError: boolean }> {
  const tool = TOOLS_BY_NAME.get(name);
  if (!tool) return { text: `No tool named ${name}`, isError: true };
  try {
    const result = await tool.run(input ?? {}, ctx);
    const text = JSON.stringify(result ?? null);
    return { text: text.length > MAX_RESULT_CHARS ? `${text.slice(0, MAX_RESULT_CHARS)}... [cut at ${MAX_RESULT_CHARS} characters]` : text, isError: false };
  } catch (err) {
    return { text: (err as Error)?.message || String(err), isError: true };
  }
}

// The run's context from its row, so a second process (the MCP server)
// counts what the run has already written against the same limits.
export async function contextForRun(runId: number, job: { maxNewPins: number; maxUpdates: number | null }): Promise<JobContext> {
  const run = await JobRun.get(runId);
  if (!run) throw new Error(`No job run ${runId}`);
  // Manually prepared and full runs share this entry point. Reattaching
  // an MCP session to an open run must not trigger another network pass.
  if (run.jobId === 'midnight' && run.trigger === 'manual' && run.status === 'running'
      && !run.actions.some(a => a.tool === 'refresh_component_prices')) {
    const { recordPriceRefresh } = await import('./componentPriceRun');
    await recordPriceRefresh(runId);
  }
  const count = (tool: string) => run.actions.filter((a) => a.tool === tool).length;
  return {
    runId,
    jobId: run.jobId,
    maxNewPins: job.maxNewPins,
    maxUpdates: job.maxUpdates,
    created: count('create_pin'),
    updated: count('update_pin'),
    since: await JobRun.lastFinished(run.jobId),
  };
}

// Whether the OKF docs are on this machine (a production image copies them).
export async function okfAvailable(): Promise<boolean> {
  return stat(OKF_ROOT).then((s) => s.isDirectory(), () => false);
}
