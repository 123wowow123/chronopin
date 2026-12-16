// Gives game pins their Steam player chart (PinSteamApp, 0274) from the Steam
// pages they already link: the news job's steamPlayers task (new pins), and
// `npm run players:backfill` (all of them).
//
// A released game charts itself; an unreleased one charts itself (from
// release) and its demo; a linked demo charts the demo. DLC, soundtracks and
// delisted apps are left out. A pin's own Steam button (Merchant) is trusted,
// since its name was matched when it was saved; a Steam link found only in the
// source or a reference counts when the pin's title says the game's name.

import * as db from '../db';
import { saveSteamApps, type SteamApp } from '../model/pinPlayers';
import { normalizeTitle } from '../scrape/screen';
import { expirePinPage } from '../services/cache';
import { sampleSteamApps } from '../services/steamPlayerSampling';
import { steamAppId } from '../steamListing';
import { adminDbRequest, prodBase, putPinPlayers } from './pinApi';

const STORE_PAUSE_MS = 1600;
const GAME_TAG = 'Gaming';
// How far back the job looks, so a chart taken off an older pin stays off.
export const NEW_PIN_DAYS = 14;

export type Candidate = { pinId: number; title: string; merchants: string[] | null; links: string[] | null };
export type PlannedApp = SteamApp & { name: string };
export type PlannedPin = { pinId: number; title: string; apps: PlannedApp[] };
export type ReviewItem = { pinId: number; title: string; appId: number; why: string };
export type Plan = { pins: PlannedPin[]; review: ReviewItem[] };

export type StoreApp = { name: string; type: string; comingSoon: boolean; demo: number | null } | null;
// What the store says an app is; null for one it does not list. Throws when it
// does not answer.
export type StoreLookup = (appId: number) => Promise<StoreApp>;

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

// A paced reader of appdetails that retries a throttled or failed request, and
// never records one as "not listed". `cache` keeps answers across plans.
export function storeLookup({ cache = {}, attempts = 3, onAnswer }: { cache?: Record<string, StoreApp>; attempts?: number; onAnswer?: (cache: Record<string, StoreApp>) => void } = {}): StoreLookup {
  return async (appId) => {
    if (appId in cache) return cache[appId];
    for (let attempt = 1; ; attempt++) {
      await sleep(STORE_PAUSE_MS);
      const res = await fetch(`https://store.steampowered.com/api/appdetails?appids=${appId}&cc=us&l=en`, { signal: AbortSignal.timeout(15_000) }).catch(() => null);
      if (res?.ok) {
        const entry = (await res.json())?.[appId];
        const data = entry?.success ? entry.data : null;
        cache[appId] = data
          ? { name: String(data.name), type: String(data.type), comingSoon: data.release_date?.coming_soon === true, demo: Number(data.demos?.[0]?.appid) || null }
          : null;
        onAnswer?.(cache);
        return cache[appId];
      }
      if (attempt >= attempts) throw new Error(`Steam did not answer for app ${appId} (${res?.status ?? 'no response'})`);
      await sleep(attempt * 60_000);
    }
  };
}

// Whether the pin's title says the game's name, as whole words.
// Trademark signs go first: normalizing would turn "™" into the letters "tm".
const names = (title: string, name: string) => {
  const wanted = normalizeTitle(name.replace(/[™®©]/g, ''));
  return !!wanted && ` ${normalizeTitle(title, { keepThe: true })} `.includes(` ${wanted} `);
};

// What each candidate would chart, and what a person should look at.
export async function planSteamApps(rows: Candidate[], lookup: StoreLookup, onProgress?: (done: number, of: number) => void): Promise<Plan> {
  const pins: PlannedPin[] = [];
  const review: ReviewItem[] = [];
  for (const [i, row] of rows.entries()) {
    const ids = (urls: string[] | null) => (urls ?? []).map(steamAppId).filter((id): id is number => !!id);
    const own = ids(row.merchants);
    const apps = new Map<number, PlannedApp>();
    for (const appId of new Set(own.length ? own : ids(row.links))) {
      const note = (why: string) => review.push({ pinId: row.pinId, title: row.title, appId, why });
      const app = await lookup(appId);
      if (!app) {
        note('not listed in the store');
        continue;
      }
      if (app.type !== 'game' && app.type !== 'demo') {
        note(`${app.type} "${app.name}"`);
        continue;
      }
      const named = names(row.title, app.name.replace(/\s+demo$/i, ''));
      if (!own.length && !named) {
        note(`only a reference links "${app.name}", which the title does not name`);
        continue;
      }
      if (own.length && !named) note(`kept: the Steam button's "${app.name}" is not in the title`);
      apps.set(appId, { appId, kind: app.type === 'demo' ? 'demo' : 'game', name: app.name });
      if (app.type === 'game' && app.comingSoon && app.demo) apps.set(app.demo, { appId: app.demo, kind: 'demo', name: `${app.name} demo` });
    }
    if (apps.size) pins.push({ pinId: row.pinId, title: row.title, apps: [...apps.values()].slice(0, 5) });
    onProgress?.(i + 1, rows.length);
  }
  return { pins, review };
}

// Live Gaming pins that chart nothing and link a Steam page, optionally only
// those posted in the last `days`. Also run over SSH by the backfill script,
// so it is a whole statement with its one number written in.
export function candidatesSql(days: number | null = null): string {
  const recent = days === null ? '' : `AND p."utcCreatedDateTime" >= now() - make_interval(days => ${Math.trunc(days)})`;
  return `
  SELECT * FROM (
    SELECT p."id" AS "pinId", p."title",
      ARRAY(SELECT m."url" FROM "Merchant" m WHERE m."pinId" = p."id" AND m."url" ILIKE '%store.steampowered.com/%') AS "merchants",
      ARRAY(SELECT u FROM (
        SELECT p."sourceUrl" AS u UNION ALL SELECT r."url" FROM "PinReference" r WHERE r."pinId" = p."id"
      ) x WHERE u ILIKE '%store.steampowered.com/%') AS "links"
    FROM "Pin" p
    WHERE p."utcDeletedDateTime" IS NULL ${recent}
      AND NOT EXISTS (SELECT 1 FROM "PinSteamApp" s WHERE s."pinId" = p."id")
      -- The cache holds a row per picture, so asked, not joined.
      AND EXISTS (SELECT 1 FROM "PinBaseCache" c WHERE c."id" = p."id" AND '${GAME_TAG}' = ANY(c."categories"))
  ) c
  WHERE cardinality(c."merchants") > 0 OR cardinality(c."links") > 0
  ORDER BY c."pinId"`;
}

type Row = Record<string, any>;

async function allRows(table: string, query: string): Promise<Row[]> {
  const rows: Row[] = [];
  for (let offset = 0; ; offset += 1000) {
    const page = await adminDbRequest<{ rows: Row[] }>('GET', `/api/admin/db/${table}?${query}&limit=1000&offset=${offset}`);
    rows.push(...page.rows);
    if (page.rows.length < 1000) return rows;
  }
}

// The same candidates on production, read through the admin table API.
async function prodCandidates(days: number): Promise<Candidate[]> {
  const since = new Date(Date.now() - days * 86_400_000).toISOString();
  const pins = await allRows('Pin', `utcCreatedDateTime.gte=${encodeURIComponent(since)}&utcDeletedDateTime.null=true`);
  const found: Candidate[] = [];
  const steam = encodeURIComponent('%store.steampowered.com/%');
  for (let i = 0; i < pins.length; i += 200) {
    const chunk = pins.slice(i, i + 200);
    const inChunk = `pinId.in=${chunk.map((p) => p.id).join(',')}`;
    const games = new Set((await allRows('PinTag', `${inChunk}&name=${GAME_TAG}`)).map((t) => t.pinId));
    if (!games.size) continue;
    const charted = new Set((await allRows('PinSteamApp', inChunk)).map((a) => a.pinId));
    const merchants = await allRows('Merchant', `${inChunk}&url.ilike=${steam}`);
    const references = await allRows('PinReference', `${inChunk}&url.ilike=${steam}`);
    for (const pin of chunk) {
      if (!games.has(pin.id) || charted.has(pin.id)) continue;
      const urls = (rows: Row[]) => rows.filter((r) => r.pinId === pin.id).map((r) => String(r.url));
      const links = [...(pin.sourceUrl?.includes('store.steampowered.com/') ? [String(pin.sourceUrl)] : []), ...urls(references)];
      const own = urls(merchants);
      if (own.length || links.length) found.push({ pinId: pin.id, title: String(pin.title), merchants: own, links });
    }
  }
  return found;
}

export type SteamSyncSide = { checked: number; attached: PlannedPin[]; review: ReviewItem[]; failed: string[] };

// One pin at a time, so one the store or the app refuses does not stop the rest.
async function syncSide(rows: Candidate[], lookup: StoreLookup, attach: (pin: PlannedPin) => Promise<void>): Promise<SteamSyncSide> {
  const side: SteamSyncSide = { checked: rows.length, attached: [], review: [], failed: [] };
  for (const row of rows) {
    try {
      const { pins, review } = await planSteamApps([row], lookup);
      side.review.push(...review);
      for (const pin of pins) {
        await attach(pin);
        side.attached.push(pin);
      }
    } catch (err) {
      side.failed.push(`${row.pinId}: ${(err as Error).message}`);
    }
  }
  return side;
}

const bare = (apps: PlannedApp[]): SteamApp[] => apps.map(({ appId, kind }) => ({ appId, kind }));

// Attaches charts to the pins posted in the last `days` that link Steam and
// chart nothing: on this database and, when the run writes there, on
// production (ids differ, so each side is read for itself).
export async function syncSteamPlayers(days = NEW_PIN_DAYS, lookup: StoreLookup = storeLookup({ attempts: 2 })): Promise<{ local: SteamSyncSide; production: SteamSyncSide | null }> {
  const local = await syncSide(await db.query<Candidate>(candidatesSql(days)), lookup, async (pin) => {
    await saveSteamApps(pin.pinId, bare(pin.apps));
    await sampleSteamApps(bare(pin.apps));
    expirePinPage(pin.pinId);
  });
  const production = prodBase() ? await syncSide(await prodCandidates(days), lookup, (pin) => putPinPlayers(pin.pinId, bare(pin.apps))) : null;
  return { local, production };
}
