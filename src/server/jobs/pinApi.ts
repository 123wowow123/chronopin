import * as db from '../db';
import { SignJWT } from 'jose';
import { signToken } from '../auth';
import { sentimentHash, type SentimentText } from '../model/pinSentiment';
import { REVIEW_TABLES, type PinReview, type ReviewTable } from '@/lib/pinReviews';
import type { PinForecastJson } from '@/lib/pinForecast';
import { curatorId, isCurator } from './curators';
export { isCurator };
import { productionWrite } from './productionWrites';
import { pinMarketRefs } from '@/lib/predictionMarkets';
import { wallOfText } from '@/lib/wallOfText';
import { hasEventInfo, type EventInfoFields } from '@/lib/eventInfo';

// The daily jobs save through the app's own HTTP API, as a curator, because a
// save anywhere else skips the live feed, the search index, the duplicate
// checks, threading and tag sync (docs/okf/scraping/strategy.md, principle 7).
// The token is signed here for the curator, so no password is ever handled.

// The app on this machine: reads, scrapes (headless Chrome and the pipeline
// run here, never on the small production VM) and the signals all come from it.
export function apiBase(): string {
  return (process.env.JOBS_API_BASE || `http://127.0.0.1:${process.env.PORT || 3000}`).replace(/\/$/, '');
}

// Production, when the run is set to write there (owner, 2026-09-29: the
// daily jobs' pins and edits belong on prod). JOBS_PROD_BASE is its address
// (https://www.chronopin.com) and JOBS_PROD_SESSION_SECRET its SESSION_SECRET,
// so curator tokens are signed as they are locally and no password is handled.
// Both are set in .env.local, never committed. Local ids match production's
// only after `npm run db:pull-prod`, so pull before a run. The owner requests
// no automatic production-to-local sync after a job (2026-10-06).
export function prodBase(): string | null {
  const base = process.env.JOBS_PROD_BASE?.trim().replace(/\/$/, '');
  if (!base) return null;
  if (!process.env.JOBS_PROD_SESSION_SECRET) throw new Error('JOBS_PROD_BASE is set but JOBS_PROD_SESSION_SECRET is not');
  return base;
}

// Where pins are read for editing and written: production when set, else here.
const writeBase = () => prodBase() ?? apiBase();

export class ApiCallError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

async function call<T>(
  method: string,
  path: string,
  { token, body, timeoutMs = 180000, base = writeBase() }: { token?: string; body?: unknown; timeoutMs?: number; base?: string } = {},
): Promise<T> {
  const request = async (): Promise<T> => {
    const response = await fetch(`${base}${path}`, {
      method,
      headers: { 'Content-Type': 'application/json', ...(token ? { Authorization: `Bearer ${token}` } : {}) },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(timeoutMs),
    });
    const text = await response.text();
    if (!response.ok) throw new ApiCallError(response.status, `${method} ${path} answered ${response.status}: ${text.slice(0, 500)}`);
    return (text ? JSON.parse(text) : null) as T;
  };
  const production = process.env.JOBS_PROD_BASE?.trim().replace(/\/$/, '');
  return method !== 'GET' && base === production ? productionWrite(request) : request();
}

async function tokenFor(handle: string): Promise<string> {
  const id = await curatorId(handle);
  if (!id) throw new ApiCallError(400, `${handle} is not a curator account on this database`);
  if (prodBase()) {
    return new SignJWT({ id })
      .setProtectedHeader({ alg: 'HS256', typ: 'JWT' })
      .setIssuedAt()
      .setExpirationTime('5h')
      .sign(new TextEncoder().encode(process.env.JOBS_PROD_SESSION_SECRET));
  }
  return signToken(id);
}

// The scrape runs on this machine even when the pin will be posted to
// production, so it needs a token the local app accepts.
async function localTokenFor(handle: string): Promise<string> {
  const id = await curatorId(handle);
  if (!id) throw new ApiCallError(400, `${handle} is not a curator account on this database`);
  return signToken(id);
}

export type PinJson = Record<string, any> & { id: number; title: string; user?: { id: number; userName: string } };

export function getPin(id: number): Promise<PinJson> {
  return call<PinJson>('GET', `/api/pins/${id}`);
}

// The app's whole scrape of a URL: headless Chrome, the page's own metadata,
// pictures and embeds, image top-up, screen extras, the extractor (or
// llmTasks when the key has no credit). Needs a signed-in user; the curator
// the pin would be posted as is the natural one.
export async function scrapeUrl(url: string, curator: string, note?: string) {
  return call<Record<string, any>>('POST', '/api/scrape', { token: await localTokenFor(curator), body: { url, note }, timeoutMs: 240000, base: apiBase() });
}

export async function createPin(curator: string, body: Record<string, unknown>): Promise<PinJson> {
  return call<PinJson>('POST', '/api/pins', { token: await tokenFor(curator), body });
}

export type PinPatch = Record<string, unknown> & {
  addReferences?: Record<string, unknown>[];
  addMedia?: Record<string, unknown>[];
  removeMediumIds?: number[];
};

// A pin's whole body with the patch applied, for PUT: the route re-saves
// media, merchants and references wholesale, so anything not sent back is
// lost (docs/okf/scraping/strategy.md, "Which pins respond to which").
// Only the pin's own user tags go back, since award tags are derived.
export function mergePatch(pin: PinJson, patch: PinPatch): Record<string, unknown> {
  const { addReferences, addMedia, removeMediumIds, ...fields } = patch;
  const body: Record<string, unknown> = { ...pin, ...fields };
  if (!('tags' in fields) && Array.isArray(pin.tags)) {
    body.tags = pin.tags.filter((t: { source?: string }) => t.source !== 'auto').map((t: { name: string }) => t.name);
  }
  if (addReferences?.length) {
    const known = new Set((pin.references ?? []).map((r: { url: string }) => r.url));
    body.references = [...(pin.references ?? []), ...addReferences.filter((r) => !known.has(String(r.url)))];
  }
  let media = (body.media as Record<string, unknown>[] | undefined) ?? [];
  if (removeMediumIds?.length) media = media.filter((m) => !removeMediumIds.includes(Number(m.id)));
  if (addMedia?.length) media = [...media, ...addMedia];
  body.media = media;
  return body;
}

// Routine researched maintenance is authorized for every author (AGENTS.md).
// The native PUT preserves ownership; use admin when the curator list excludes it.
export async function updatePin(id: number, patch: PinPatch): Promise<PinJson> {
  const pin = await getPin(id);
  if (typeof patch.longFormSummary === 'string' && pinMarketRefs({ sourceUrl: pin.sourceUrl, references: pin.references }).length) {
    const wall = wallOfText(pin.longFormSummary, patch.longFormSummary);
    if (wall) throw new ApiCallError(400, `Pin ${id}: ${wall}`);
  }
  const author = pin.user?.userName;
  const token = isCurator(author) ? await tokenFor(author!) : await adminToken('routine pin maintenance');
  await call<PinJson>('PUT', `/api/pins/${id}`, { token, body: mergePatch(pin, patch) });
  const saved = await getPin(id);
  const owner = (p: PinJson) => p.user?.id ?? p.userId ?? p.user?.userName ?? null;
  if (owner(saved) !== owner(pin)) throw new Error(`Pin ${id}: author changed during maintenance; inspect the saved record`);
  return saved;
}

// Drops the cached pages of pins written by a route that does not expire them (direct SQL,
// the admin table API), on the host the run writes to. Admin endpoint, 1-200 ids.
export async function expirePins(ids: number[]): Promise<{ expired: number[] }> {
  return call<{ expired: number[] }>('POST', '/api/admin/pins/expire', { token: await adminToken('pin cache expiry'), body: { ids } });
}

// The two below replay local readings through their dedicated endpoints as
// the pin's author, without rewriting the rest of the pin. They do
// nothing unless the run writes to production, and a failure is logged by the
// caller, not fatal: the local copy stays and the next push can repeat it.

// A reading of an event's performers and tickets (PUT /api/pins/:id/event-info).
export async function pushEventInfo(pinId: number, reading: { fields: Record<string, unknown>; source: string; sourceUrl?: string | null }): Promise<boolean> {
  if (!prodBase()) return false;
  // `pinId` is the local id; production's can differ, so match by sourceUrl.
  const [local] = await db.query<{ sourceUrl: string | null }>(`SELECT "sourceUrl" FROM "Pin" WHERE "id" = $1 AND "utcDeletedDateTime" IS NULL`, [pinId]);
  if (!local?.sourceUrl) throw new Error(`Pin ${pinId}: missing sourceUrl for production event info`);
  const found = await call<{ rows: { id: number }[] }>('GET', `/api/admin/db/Pin?sourceUrl=${encodeURIComponent(local.sourceUrl)}&utcDeletedDateTime.null=true&limit=2`, { token: await adminToken('event info replay') });
  if (found.rows.length !== 1) throw new Error(`Pin ${pinId}: production sourceUrl is missing or ambiguous`);
  const id = found.rows[0].id;
  const pin = await getPin(id);
  if (!isCurator(pin.user?.userName)) return false;
  const path = `/api/pins/${id}/event-info`;
  const token = await tokenFor(pin.user!.userName);
  let body: Record<string, unknown> = { ...reading.fields, source: reading.source, sourceUrl: reading.sourceUrl ?? null };
  if (!hasEventInfo(reading.fields as unknown as EventInfoFields)) {
    // Nothing was stated: send production's own row back (204 when it has none),
    // so only its check time moves and an earlier reading is not blanked.
    const saved = await call<Record<string, unknown> | null>('GET', path, { token });
    if (saved) body = { ...saved, checkedAt: new Date().toISOString() };
  }
  await call('PUT', path, { token, body });
  return true;
}

// A pin's sales figures (PUT /api/pins/:id/sales, the productSales task) to
// production, found there by sourceUrl since ids differ; the readback must have
// the same number of rows.
export async function pushPinSales(pinId: number, figures: unknown[]): Promise<boolean> {
  if (!prodBase()) return false;
  const [local] = await db.query<{ sourceUrl: string | null }>(`SELECT "sourceUrl" FROM "Pin" WHERE "id" = $1 AND "utcDeletedDateTime" IS NULL`, [pinId]);
  if (!local?.sourceUrl) throw new Error(`Pin ${pinId}: missing sourceUrl for production sales`);
  const token = await adminToken('product sales figures');
  const found = await call<{ rows: { id: number }[] }>('GET', `/api/admin/db/Pin?sourceUrl=${encodeURIComponent(local.sourceUrl)}&utcDeletedDateTime.null=true&limit=2`, { token });
  if (found.rows.length !== 1) throw new Error(`Pin ${pinId}: production sourceUrl is missing or ambiguous`);
  const id = found.rows[0].id;
  const saved = await call<unknown[]>('PUT', `/api/pins/${id}/sales`, { token, body: { figures } });
  if (!Array.isArray(saved) || saved.length !== figures.length) throw new Error(`Pin ${id}: sales readback verification failed`);
  return true;
}

// A pin's outcome pictures, already stored in Azure, to production (matched by
// sourceUrl; ids differ). Production is read back and must hold every label.
export async function pushOutcomePhotos(pinId: number, saved: { label: string; person: string; kind?: string; imageUrl: string; imageSource?: string | null; authorName: string | null; authorUrl: string | null }[]): Promise<boolean> {
  if (!prodBase()) return false;
  // Storage differs per environment (a local emulator here), so production is
  // sent the original picture and stores its own copy; a picture already in
  // public storage with no recorded source is sent as it is.
  const photos = saved.map((p) => ({ label: p.label, person: p.person, kind: p.kind ?? 'person', authorName: p.authorName, authorUrl: p.authorUrl, ...(p.imageSource ? { imageSource: p.imageSource } : { imageUrl: p.imageUrl }) }));
  const [local] = await db.query<{ sourceUrl: string | null }>(`SELECT "sourceUrl" FROM "Pin" WHERE "id" = $1 AND "utcDeletedDateTime" IS NULL`, [pinId]);
  if (!local?.sourceUrl) throw new Error(`Pin ${pinId}: missing sourceUrl for production outcome photos`);
  const token = await adminToken('market outcome pictures');
  const found = await call<{ rows: { id: number }[] }>('GET', `/api/admin/db/Pin?sourceUrl=${encodeURIComponent(local.sourceUrl)}&utcDeletedDateTime.null=true&limit=2`, { token });
  if (found.rows.length !== 1) throw new Error(`Pin ${pinId}: production sourceUrl is missing or ambiguous`);
  const id = found.rows[0].id;
  // The endpoint takes 30 rows at a time (the last response lists them all).
  let back: { label: string }[] = [];
  for (let i = 0; i < photos.length; i += 30) back = (await call<{ label: string }[]>('PUT', `/api/pins/${id}/outcome-photos`, { token, body: { photos: photos.slice(i, i + 30) } })) ?? [];
  const have = new Set(back.map((r) => r.label));
  if (!photos.every((p) => have.has(p.label))) throw new Error(`Pin ${id}: outcome photo readback verification failed`);
  return true;
}

// A pin's tone score uses the lightweight score endpoint, never a full pin
// PUT (which also starts search, media, source-wiki and other save work).
// The server checks ownership and the hash again at the time of the write.
export async function pushSentiment(pinId: number, sentiment: number, product: string | undefined, scored: SentimentText): Promise<boolean> {
  if (!prodBase()) return false;
  // `pinId` is the local id; production's can differ, so match by sourceUrl and then by the scored text.
  const [local] = await db.query<{ sourceUrl: string | null }>(`SELECT "sourceUrl" FROM "Pin" WHERE "id" = $1 AND "utcDeletedDateTime" IS NULL`, [pinId]);
  if (!local?.sourceUrl) return false;
  const found = await call<{ rows: { id: number }[] }>('GET', `/api/admin/db/Pin?sourceUrl=${encodeURIComponent(local.sourceUrl)}&utcDeletedDateTime.null=true&limit=10`, { token: await adminToken('sentiment replay') });
  let pin: PinJson | undefined;
  for (const row of found.rows) {
    const candidate = await getPin(row.id);
    if (sentimentHash({ title: candidate.title, description: candidate.description ?? null }) === sentimentHash(scored)) {
      pin = candidate;
      break;
    }
  }
  if (!pin) return false;
  const result = await call<{ saved: number; refused: { id: number; reason: string }[] }>('PUT', '/api/pins/sentiments', {
    token: isCurator(pin.user?.userName) ? await tokenFor(pin.user!.userName) : await adminToken('routine sentiment maintenance'),
    body: [{ id: pin.id, sentiment, textHash: sentimentHash(scored), ...(product !== undefined ? { product } : {}) }],
  });
  return result.saved === 1;
}


// Replay enrichment by source identity, since production ids can differ.
// Admin maintenance preserves ownership, including non-curator authors.
export async function pushModelPerf(pinId: number, endpoint: 'llm-performance' | 'video-performance' | 'performance' | 'competitors' | 'factory' | 'market-impact' | 'model-training', body: Record<string, unknown> | unknown[]): Promise<boolean> {
  if (!prodBase()) return false;
  const [local] = await db.query<{ sourceUrl: string | null }>(`SELECT "sourceUrl" FROM "Pin" WHERE "id" = $1 AND "utcDeletedDateTime" IS NULL`, [pinId]);
  if (!local?.sourceUrl) throw new Error(`Pin ${pinId}: missing sourceUrl for production enrichment`);
  const token = await adminToken('model and product enrichment');
  const found = await call<{ rows: { id: number }[] }>('GET', `/api/admin/db/Pin?sourceUrl=${encodeURIComponent(local.sourceUrl)}&utcDeletedDateTime.null=true&limit=2`, { token });
  if (found.rows.length !== 1) throw new Error(`Pin ${pinId}: production sourceUrl is missing or ambiguous`);
  const id = found.rows[0].id;
  const before = await getPin(id);
  const path = `/api/pins/${id}/${endpoint}`;
  let payload = body;
  // Pin ids differ between environments: the chip's pin is found on production by its source, else the tile is plain text.
  if (endpoint === 'model-training' && !Array.isArray(body) && body.hardwarePinId != null) {
    const [chip] = await db.query<{ sourceUrl: string | null }>(`SELECT "sourceUrl" FROM "Pin" WHERE "id" = $1 AND "utcDeletedDateTime" IS NULL`, [Number(body.hardwarePinId)]);
    const chipRows = chip?.sourceUrl ? (await call<{ rows: { id: number }[] }>('GET', `/api/admin/db/Pin?sourceUrl=${encodeURIComponent(chip.sourceUrl)}&utcDeletedDateTime.null=true&limit=2`, { token })).rows : [];
    payload = { ...body, hardwarePinId: chipRows.length === 1 ? chipRows[0].id : null };
  }
  if (endpoint === 'performance' && !Array.isArray(body)) {
    const current = await call<{ charts: unknown[]; tables: unknown[] } | null>('GET', path, { token });
    payload = { charts: current?.charts ?? [], tables: current?.tables ?? [], ...body };
  }
  await call('PUT', path, { token, body: payload });
  const saved = await call<Record<string, unknown> | unknown[]>('GET', path, { token });
  // Responses may add timestamps, review sentiments and linked pin objects.
  const contains = (actual: unknown, expected: unknown): boolean => {
    if (Array.isArray(expected)) return Array.isArray(actual) && actual.length === expected.length && expected.every((item, i) => contains(actual[i], item));
    if (expected && typeof expected === 'object') return !!actual && typeof actual === 'object' && Object.entries(expected).every(([key, value]) => contains((actual as Record<string, unknown>)[key], value));
    return actual === expected;
  };
  // Competitor GET returns nested linked pins rather than competitorPinId.
  // The training GET reports the chip as hardwarePin {id, title}, not hardwarePinId.
  const expected = endpoint === 'model-training' && !Array.isArray(payload) ? (({ hardwarePinId, ...rest }) => ({ ...rest, hardwarePin: hardwarePinId == null ? null : { id: hardwarePinId } }))(payload as Record<string, unknown>) : payload;
  if (endpoint !== 'competitors' && !contains(saved, expected)) throw new Error(`Pin ${id}: ${endpoint} readback verification failed`);
  const after = await getPin(id);
  if (after.user?.userName !== before.user?.userName) throw new Error(`Pin ${id}: author changed during enrichment`);
  return true;
}

// A product's why-it-is-good line, matched to the production pin by source
// identity (ids can differ). Admin maintenance; nothing happens unless the run
// writes to production.
export async function pushProductBlurb(pinId: number, row: { blurb: string; sourceUrl: string | null; rating: { score: number; max: number; source: string; url?: string | null } | null }): Promise<boolean> {
  if (!prodBase()) return false;
  const [local] = await db.query<{ sourceUrl: string | null }>(`SELECT "sourceUrl" FROM "Pin" WHERE "id" = $1 AND "utcDeletedDateTime" IS NULL`, [pinId]);
  if (!local?.sourceUrl) throw new Error(`Pin ${pinId}: missing sourceUrl for production blurb`);
  const token = await adminToken('product blurb maintenance');
  const found = await call<{ rows: { id: number }[] }>('GET', `/api/admin/db/Pin?sourceUrl=${encodeURIComponent(local.sourceUrl)}&utcDeletedDateTime.null=true&limit=2`, { token });
  if (found.rows.length !== 1) throw new Error(`Pin ${pinId}: production sourceUrl is missing or ambiguous`);
  const r = row.rating;
  await call('POST', '/api/admin/db/ProductBlurb?upsert=1', {
    token,
    body: { pinId: found.rows[0].id, blurb: row.blurb, sourceUrl: row.sourceUrl, ratingScore: r?.score ?? null, ratingMax: r?.max ?? null, ratingSource: r?.source ?? null, ratingUrl: r?.url ?? null },
  });
  return true;
}

// One horoscope reading (a transits key or a sun sign) for a UTC day. Keys are
// computed from local users' charts; production readers with other aspects
// still need their own keys from production's horoscopes_needed.
export async function pushHoroscope(table: 'TransitHoroscope' | 'DailyHoroscope', row: Record<string, unknown>): Promise<boolean> {
  if (!prodBase()) return false;
  await call('POST', `/api/admin/db/${table}?upsert=1`, { token: await adminToken('horoscope maintenance'), body: row });
  return true;
}

// Production's own users, birth charts and saved readings for the horoscopes
// task (read only): its users' charts differ from this database's, so the keys
// to write come from here. Null unless the run writes to production.
export async function prodHoroscopeSource(days: string[]) {
  if (!prodBase()) return null;
  const token = await adminToken('horoscope key computation');
  const all = async <T>(table: string, query = ''): Promise<T[]> => {
    const rows: T[] = [];
    for (let offset = 0; ; offset += 1000) {
      const page = await call<{ rows: T[] }>('GET', `/api/admin/db/${table}?limit=1000&offset=${offset}${query}`, { token });
      rows.push(...page.rows);
      if (page.rows.length < 1000) return rows;
    }
  };
  const users = (await all<{ id: number; birthday: string | null }>('User', '&birthday.null=false&utcDeletedDateTime.null=true')).filter((u) => u.birthday).map((u) => ({ id: u.id, birthday: String(u.birthday).slice(0, 10) }));
  const births = new Map((await all<Record<string, any>>('UserBirth')).map((r) => [Number(r.userId), {
    time: r.birthTime ? String(r.birthTime).slice(0, 5) : null,
    latitude: r.birthLatitude ?? null,
    longitude: r.birthLongitude ?? null,
    placeName: r.birthPlaceName ?? null,
    timeZone: r.birthTimeZone ?? null,
  }]));
  const first = days[0];
  const last = days[days.length - 1];
  const inDays = `&day.gte=${first}&day.lte=${last}`;
  const day = (v: unknown) => String(v).slice(0, 10);
  const haveT = (await all<{ transits: string; day: string }>('TransitHoroscope', inDays)).map((r) => ({ transits: r.transits, day: day(r.day) }));
  const haveS = (await all<{ sign: string; day: string }>('DailyHoroscope', inDays)).map((r) => ({ sign: r.sign, day: day(r.day) }));
  return { users, births, haveT, haveS };
}

// Only the sponsored translation endpoints: these are admin operations,
// signed as the existing admin on the job database (same IDs as production).
export async function sponsoredTranslationRequest(method: 'GET' | 'POST', path: string, body?: unknown) {
  if (!/^\/api\/admin\/sponsored-ads\/(?:translations(?:\?[^#]*)?|[1-9]\d*\/translations)$/.test(path)) throw new Error('Not a sponsored translation endpoint');
  const [admin] = await db.query<{ id: number }>(`SELECT "id" FROM "User" WHERE "role" = 'admin' ORDER BY "id" LIMIT 1`);
  if (!admin) throw new Error('No admin account available for ad translations');
  const token = prodBase()
    ? await new SignJWT({ id: admin.id }).setProtectedHeader({ alg: 'HS256', typ: 'JWT' }).setIssuedAt().setExpirationTime('5h').sign(new TextEncoder().encode(process.env.JOBS_PROD_SESSION_SECRET))
    : await signToken(admin.id);
  return call<Record<string, any>>(method, path, { token, body });
}


async function adminToken(why: string): Promise<string> {
  const [admin] = await db.query<{ id: number }>(`SELECT "id" FROM "User" WHERE "role" = 'admin' ORDER BY "id" LIMIT 1`);
  if (!admin) throw new Error(`No admin account available for ${why}`);
  return prodBase()
    ? await new SignJWT({ id: admin.id }).setProtectedHeader({ alg: 'HS256', typ: 'JWT' }).setIssuedAt().setExpirationTime('5h').sign(new TextEncoder().encode(process.env.JOBS_PROD_SESSION_SECRET))
    : await signToken(admin.id);
}

// Review maintenance uses the native pin endpoints, as admin, without changing
// the original author. Local research ids must be resolved by sourceUrl before
// calling this against production.
export async function reviewResearchRequest<T>(method: 'GET' | 'PUT' | 'POST', path: string, body?: unknown, production = false): Promise<T> {
  const review = /^\/api\/pins\/\d+\/(?:taste|car-performance|gas-car-performance|aircraft-performance|llm-performance|video-performance|hotel|dining|critic-reviews)$/.test(path);
  const evidence = /^\/api\/pins\/\d+\/references$/.test(path) || path === '/api/admin/source-wikis';
  const links = /^\/api\/admin\/db\/(?:Source|PinSource)(?:\?[^#]*)?$/.test(path);
  if (!((review && method !== 'POST') || (evidence && method === 'POST') || (links && method !== 'PUT'))) throw new Error('Not a pin review or review evidence endpoint');
  const [admin] = await db.query<{ id: number }>(`SELECT "id" FROM "User" WHERE "role" = 'admin' ORDER BY "id" LIMIT 1`);
  if (!admin) throw new Error('No admin account available for review research');
  const base = production ? prodBase() : apiBase();
  if (!base) throw new Error('Production is not configured');
  const token = production
    ? await new SignJWT({ id: admin.id }).setProtectedHeader({ alg: 'HS256', typ: 'JWT' }).setIssuedAt().setExpirationTime('5h').sign(new TextEncoder().encode(process.env.JOBS_PROD_SESSION_SECRET))
    : await signToken(admin.id);
  return call<T>(method, path, { token, body, base });
}

// An industry forecast row, or a replacement of its survey lines, on
// production's admin endpoint (the industryForecasts task). Nothing happens
// unless the run writes to production.
export async function industryForecastRequest(body: Record<string, unknown>): Promise<boolean> {
  if (!prodBase()) return false;
  await call('PUT', '/api/admin/industry-forecasts', { token: await adminToken('industry forecasts'), body });
  return true;
}

// Sends campaign finance (a batch of people with their cycles, named by
// bioguide id) to production's admin endpoint (the personCampaigns task).
export async function personCampaignsRequest(people: unknown[]) {
  return call<{ saved: number; missing: string[] }>('POST', '/api/admin/person-campaigns', { token: await adminToken('person campaigns'), body: { people } });
}

// Sends disclosed stock trades to production's admin endpoint, signed as the
// existing admin (the personTrades task). Only that one endpoint.
export async function personTradesRequest(filings: unknown[]) {
  const [admin] = await db.query<{ id: number }>(`SELECT "id" FROM "User" WHERE "role" = 'admin' ORDER BY "id" LIMIT 1`);
  if (!admin) throw new Error('No admin account available for person trades');
  const token = prodBase()
    ? await new SignJWT({ id: admin.id }).setProtectedHeader({ alg: 'HS256', typ: 'JWT' }).setIssuedAt().setExpirationTime('5h').sign(new TextEncoder().encode(process.env.JOBS_PROD_SESSION_SECRET))
    : await signToken(admin.id);
  return call<{ added: number; missing: string[] }>('POST', '/api/admin/person-trades', { token, body: { filings } });
}

// Has production check its readers' own tickers and send their alerts (the
// tickerAlerts task). Nothing unless the run writes to production.
export async function tickerAlertsRequest() {
  if (!prodBase()) return null;
  return call<{ symbols: number; unchecked: string[]; sent: number }>('POST', '/api/admin/ticker-alerts', { token: await adminToken('ticker alerts') });
}

// The week's top bullish and bearish stock to production (the stockOutlook task).
export async function stockOutlookRequest(picks: unknown[]) {
  if (!prodBase()) return null;
  return call<{ saved: number }>('POST', '/api/admin/stock-outlook', { token: await adminToken('stock outlook'), body: { picks } });
}

// The week's per-ticker forecast moves to production (the stockOutlook task).
export async function stockWeekForecastRequest(forecasts: unknown[]) {
  if (!prodBase()) return null;
  return call<{ saved: number }>('POST', '/api/admin/stock-week-forecast', { token: await adminToken('stock outlook'), body: { forecasts } });
}

// The Google search-interest lines the run read, to production's StockSearchInterest (the stockOutlook
// task); the Searches column serves them instead of calling Google. Null unless the run writes there.
export async function stockSearchInterestRequest(series: Record<string, number[]>) {
  if (!prodBase()) return null;
  return call<{ saved: number }>('POST', '/api/admin/stock-search-interest', { token: await adminToken('stock outlook'), body: { series } });
}

// The stockOutlook evidence as production reads it (its pins are the newest;
// the local database lags). Null unless the run writes to production.
export async function stockOutlookEvidenceRequest() {
  if (!prodBase()) return null;
  return call<Record<string, unknown> & { stocks: unknown[]; current: unknown[] }>('GET', '/api/admin/stock-outlook', { token: await adminToken('stock outlook') });
}

// Premium trader positions to production's admin endpoint (the traderPositions
// task). Production pushes them to its own premium subscribers.
export async function traderPositionsRequest(positions: unknown[]) {
  if (!prodBase()) return null;
  return call<{ added: number[]; skipped: number }>('POST', '/api/admin/traders', { token: await adminToken('trader positions'), body: { positions } });
}

// A game pin's Steam apps on production (PUT /api/pins/:id/players, the
// steamPlayers task), by production's own pin id.
export async function putPinPlayers(pinId: number, apps: { appId: number; kind: string }[]): Promise<void> {
  if (!prodBase()) return;
  await call('PUT', `/api/pins/${pinId}/players`, { token: await adminToken('Steam player charts'), body: { apps } });
}

// The tag backfill for goods pins (productLifecycle.ts) and the Steam chart
// candidates (steamPlayers.ts): reads of the tables they need and writes of
// PinTag rows through the admin DB API, signed as the existing admin. Nothing
// else.
export async function adminDbRequest<T = Record<string, any>>(method: 'GET' | 'POST' | 'DELETE', path: string, body?: unknown): Promise<T> {
  if (!/^\/api\/admin\/db\/(?:Pin|PinTag|PinReference|PinSteamApp|Merchant)(?:\?[^#]*)?$/.test(path)) throw new Error('Not an admin table path this helper reads');
  if (method !== 'GET' && !path.startsWith('/api/admin/db/PinTag')) throw new Error('Only PinTag rows may be written');
  const [admin] = await db.query<{ id: number }>(`SELECT "id" FROM "User" WHERE "role" = 'admin' ORDER BY "id" LIMIT 1`);
  if (!admin) throw new Error('No admin account available');
  const token = await new SignJWT({ id: admin.id }).setProtectedHeader({ alg: 'HS256', typ: 'JWT' }).setIssuedAt().setExpirationTime('5h').sign(new TextEncoder().encode(process.env.JOBS_PROD_SESSION_SECRET));
  return call<T>(method, path, { token, body, base: prodBase()! });
}

// A scraped review's sentiment (PinReview.sentiment) on production: the row's
// reviews are read there, the score goes on the review with this url when it
// has none, and the column is patched through the admin table API, so nothing
// else in the rubric is replaced. Nothing unless the run writes to production;
// the job database shares production's pin ids.
export async function pushReviewSentiment(table: ReviewTable, pinId: number, scores: { url: string; sentiment: number }[]): Promise<boolean> {
  const base = prodBase();
  if (!base || !(REVIEW_TABLES as readonly string[]).includes(table)) return false;
  const [admin] = await db.query<{ id: number }>(`SELECT "id" FROM "User" WHERE "role" = 'admin' ORDER BY "id" LIMIT 1`);
  if (!admin) throw new Error('No admin account available');
  const token = await new SignJWT({ id: admin.id }).setProtectedHeader({ alg: 'HS256', typ: 'JWT' }).setIssuedAt().setExpirationTime('5h').sign(new TextEncoder().encode(process.env.JOBS_PROD_SESSION_SECRET));
  const there = await call<{ rows: { reviews: PinReview[] | string }[] }>('GET', `/api/admin/db/${table}?pinId=${pinId}&limit=1`, { token, base });
  const row = there.rows?.[0];
  if (!row) return false;
  const reviews: PinReview[] = typeof row.reviews === 'string' ? JSON.parse(row.reviews) : row.reviews;
  const byUrl = new Map(scores.map((s) => [s.url, s.sentiment]));
  let changed = 0;
  for (const review of reviews) {
    const value = byUrl.get(review.url);
    if (review.sentiment == null && value != null) {
      review.sentiment = value;
      changed++;
    }
  }
  if (!changed) return false;
  await call('PATCH', `/api/admin/db/${table}?pinId=${pinId}`, { token, base, body: { reviews } });
  return true;
}

// A storm pin's track (PinFlightPath): a pin update leaves the path alone, so
// the storm_tracks task writes it itself, as admin on production through the
// admin table API (an upsert on the pin's one row), or into the local table.
export async function saveFlightPathRow(pinId: number, path: { label: string; sourceUrl: string; estimated: boolean; points: [number, number][] }): Promise<void> {
  const base = prodBase();
  if (!base) {
    const { saveFlightPath } = await import('../services/pinFlightPath');
    await saveFlightPath(pinId, path);
    return;
  }
  // The table's key is its own id, so the pin's row is patched by pinId, or inserted when it has none yet.
  const token = await adminToken('storm tracks');
  const row = { label: path.label, sourceUrl: path.sourceUrl, estimated: path.estimated, points: path.points };
  const patched = await call<{ rows?: unknown[] }>('PATCH', `/api/admin/db/PinFlightPath?pinId=${pinId}`, { token, base, body: row });
  if (!patched.rows?.length) await call('POST', '/api/admin/db/PinFlightPath', { token, base, body: [{ pinId, ...row }] });
}

// The "Possible duplicates" pairs (PinDuplicate) where the run writes, for the
// duplicates task (./duplicateCleanup.ts): read and judged through the admin
// table API, decided through the pin's own route, which feeds and rethreads.
export type DuplicateRow = { pinId: number; otherPinId: number; reason: string; score: number | null; status: string; verdict: string | null; verdictReasoning: string | null };

export async function duplicateRows(query: string): Promise<{ rows: DuplicateRow[]; total: number }> {
  return call<{ rows: DuplicateRow[]; total: number }>('GET', `/api/admin/db/PinDuplicate?${query}`, { token: await adminToken('duplicate cleanup') });
}

export async function markDuplicate(pinId: number, otherPinId: number, verdict: string, reasoning: string): Promise<void> {
  await call('PATCH', `/api/admin/db/PinDuplicate?pinId=${pinId}&otherPinId=${otherPinId}`, {
    token: await adminToken('duplicate cleanup'),
    body: { verdict, verdictReasoning: reasoning.slice(0, 2000), utcVerifiedDateTime: new Date().toISOString() },
  });
}

// Which of these pins are deleted, in one read.
export async function deletedPinIds(ids: number[]): Promise<number[]> {
  if (!ids.length) return [];
  const found = await call<{ rows: { id: number }[] }>('GET', `/api/admin/db/Pin?id.in=${ids.join(',')}&utcDeletedDateTime.null=false&limit=${ids.length}`, { token: await adminToken('duplicate cleanup') });
  return found.rows.map((row) => row.id);
}

// Marks every unjudged suggested pair holding one of these pins 'unsure', so it
// is not offered again. The pairs stay: a pin brought back keeps them.
export async function setAsideDuplicates(ids: number[], reasoning: string): Promise<number> {
  const token = await adminToken('duplicate cleanup');
  let count = 0;
  for (const column of ['pinId', 'otherPinId']) {
    const done = await call<{ rows: unknown[] }>('PATCH', `/api/admin/db/PinDuplicate?${column}.in=${ids.join(',')}&status=suggested&verdict.null=true`, {
      token,
      body: { verdict: 'unsure', verdictReasoning: reasoning, utcVerifiedDateTime: new Date().toISOString() },
    });
    count += done.rows.length;
  }
  return count;
}

export async function decideDuplicatePair(pinId: number, otherPinId: number, status: 'confirmed' | 'rejected'): Promise<void> {
  await call('PUT', `/api/pins/${pinId}/duplicates/${otherPinId}`, { token: await adminToken('duplicate cleanup'), body: { status } });
}

// --- Chronopin predictions (forecast_candidates, save_pin_forecast) ---------
// Both work on production's own pins and ids when the run writes there: the
// local database lags it, so pins made or re-dated on production were never
// listed (2026-11-28).

const MARKET_HOSTS = ['polymarket.com', 'kalshi.com'];
const isMarketSource = (url: unknown) => MARKET_HOSTS.some((host) => String(url ?? '').toLowerCase().includes(host));
const DAY_MS = 86_400_000;

// Every row an admin table filter picks, a page at a time.
async function adminRows<T>(table: string, query: string, token: string): Promise<T[]> {
  const rows: T[] = [];
  for (;;) {
    const page = await call<{ rows: T[]; total: number }>('GET', `/api/admin/db/${table}?${query}&limit=500&offset=${rows.length}`, { token });
    rows.push(...page.rows);
    if (!page.rows.length || rows.length >= page.total) return rows;
  }
}

type MarketPinRow = { id: number; title: string; description: string | null; utcStartDateTime: string; sourceUrl: string | null };

// Production's open predicted market pins with no call, or one older than
// `staleDays`: unreviewed first, then soonest (as model/pinForecast.ts picks).
export async function prodForecastCandidates(limit: number, staleDays: number, skip: number[], now = Date.now()) {
  const token = await adminToken('market prediction candidates');
  const open = `dateConfidence=estimated&utcStartDateTime.gt=${encodeURIComponent(new Date(now - DAY_MS).toISOString())}&utcDeletedDateTime.null=true&order=id`;
  const pins = new Map<number, MarketPinRow>();
  for (const host of MARKET_HOSTS) {
    for (const pin of await adminRows<MarketPinRow>('Pin', `${open}&sourceUrl.ilike=${encodeURIComponent(`%${host}%`)}`, token)) pins.set(pin.id, pin);
  }
  const checked = new Map<number, string>();
  const ids = [...pins.keys()];
  for (let i = 0; i < ids.length; i += 200) {
    const rows = await adminRows<{ pinId: number; checkedAt: string }>('PinForecast', `pinId.in=${ids.slice(i, i + 200).join(',')}&order=pinId`, token);
    for (const row of rows) checked.set(row.pinId, row.checkedAt);
  }
  const start = (p: MarketPinRow) => Date.parse(p.utcStartDateTime);
  const due = [...pins.values()]
    .filter((p) => !skip.includes(p.id) && (!checked.has(p.id) || Date.parse(checked.get(p.id)!) < now - staleDays * DAY_MS))
    .sort((a, b) => Number(checked.has(a.id)) - Number(checked.has(b.id)) || start(a) - start(b) || a.id - b.id);
  return {
    candidates: due.slice(0, limit).map((p) => ({
      id: p.id,
      title: p.title,
      description: p.description,
      start: new Date(p.utcStartDateTime).toISOString(),
      sourceUrl: p.sourceUrl,
      checkedAt: checked.get(p.id) ?? null,
    })),
    remaining: Math.max(0, due.length - limit),
  };
}

type Forecast = Omit<PinForecastJson, 'checkedAt'>;

// Saves a call on a production pin by its production id and reads it back. A
// pin that is not a market's is refused (a local id can name another pin
// here), and every evidence pin must exist on production.
export async function saveProdForecast(pinId: number, forecast: Forecast) {
  const pin = await getPin(pinId);
  if (!isMarketSource(pin.sourceUrl)) throw new Error(`Pin ${pinId} on production is not a Polymarket or Kalshi pin: use the id forecast_candidates lists (local ids can differ)`);
  const evidencePins: PinJson[] = [];
  for (const { pinId: id } of forecast.evidence) {
    evidencePins.push(await getPin(id).catch((err) => {
      if (err instanceof ApiCallError && err.status === 404) throw new Error(`Evidence pin ${id} is not on production`);
      throw err;
    }));
  }
  const path = `/api/pins/${pinId}/forecast`;
  await call('PUT', path, { token: await adminToken('market prediction'), body: forecast });
  const saved = await call<PinForecastJson | null>('GET', path);
  const same = saved
    && (['outcome', 'reasoning', 'probability', 'marketProbability'] as const).every((key) => saved[key] === forecast[key])
    && saved.evidence.length === forecast.evidence.length
    && saved.outcomes.length === forecast.outcomes.length
    // A server without a field drops it quietly, which would put a row on the wrong panel.
    && forecast.outcomes.every((row, i) => saved.outcomes[i].market === row.market);
  if (!saved || !same) throw new Error(`Pin ${pinId}: forecast readback verification failed`);
  return { pin, saved, evidencePins };
}

// The same call as this machine's database would hold it: the pin and each
// evidence pin found by sourceUrl (the same id first), evidence with no single
// local match left out. Null when the pin itself has none.
export async function localForecastCopy(pin: PinJson, evidencePins: PinJson[], forecast: Forecast): Promise<{ pinId: number; forecast: Forecast } | null> {
  const localId = async (source: PinJson): Promise<number | null> => {
    if (!source.sourceUrl) return null;
    const rows = await db.query<{ id: number }>(
      `SELECT "id" FROM "Pin" WHERE "sourceUrl" = $1 AND "utcDeletedDateTime" IS NULL ORDER BY ("id" = $2) DESC LIMIT 2`,
      [source.sourceUrl, source.id],
    );
    return rows[0] && (rows[0].id === source.id || rows.length === 1) ? rows[0].id : null;
  };
  const pinId = await localId(pin);
  if (pinId == null) return null;
  const evidence: Forecast['evidence'] = [];
  for (const item of forecast.evidence) {
    const source = evidencePins.find((p) => p.id === item.pinId);
    const id = source ? await localId(source) : null;
    if (id != null) evidence.push({ ...item, pinId: id });
  }
  return { pinId, forecast: { ...forecast, evidence } };
}


// Read before merging and after publishing so a local run preserves production history.
export async function retailForecastRow(slug: string) {
  if (!prodBase() || !/^pc-retail-(cpu|ram|ssd|rtx|radeon)$/.test(slug)) throw new Error('Invalid retail price target');
  const response = await call<{rows: {slug: string; snapshot: import('@/lib/industryForecast').ForecastLine[]}[]}>(
    'GET', '/api/admin/db/IndustryForecast?slug=' + slug, { token: await adminToken('component prices'), timeoutMs: 20000 },
  );
  if (response.rows.some(r => r.slug !== slug)) throw new Error('Unexpected retail forecast response');
  return response.rows[0];
}
