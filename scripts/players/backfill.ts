// Gives existing game pins their Steam player chart (PinSteamApp, 0274) from
// the Steam pages they already link.
//
//   npm run players:backfill -- --plan plan.json             plan from this database
//   npm run players:backfill -- --prod --plan plan.json      plan from production (read-only, over SSH)
//   npm run players:backfill -- --apply plan.json --base http://localhost:3000 --token .scrape/admin-local.token
//
// Planning asks Steam what each linked app is. A released game charts itself;
// an unreleased one charts itself (from release) and its demo; a linked demo
// charts the demo. DLC, soundtracks and delisted apps are left out. A pin's
// own Steam button (Merchant) is trusted, since its name was matched when it
// was saved; a Steam link found only in the source or a reference counts when
// the pin's title says the game's name. Read the plan's "review" list before
// applying. Apply goes through PUT /api/pins/:id/players and skips pins that
// already chart something.

import '../env';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
import * as db from '@/server/db';
import { normalizeTitle } from '@/server/scrape/screen';
import { steamAppId } from '@/server/steamListing';
import type { SteamApp } from '@/server/model/pinPlayers';

const { values: flags } = parseArgs({
  options: {
    prod: { type: 'boolean', default: false },
    plan: { type: 'string' },
    apply: { type: 'string' },
    base: { type: 'string' },
    token: { type: 'string' },
    // Steam's answers, kept so a second plan does not ask again.
    cache: { type: 'string' },
  },
});

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const STORE_PAUSE_MS = 1600;

type Candidate = { pinId: number; title: string; merchants: string[] | null; links: string[] | null };

const CANDIDATES = `
  SELECT p."id" AS "pinId", p."title",
    ARRAY(SELECT m."url" FROM "Merchant" m WHERE m."pinId" = p."id" AND m."url" ILIKE '%store.steampowered.com/%') AS "merchants",
    ARRAY(SELECT u FROM (
      SELECT p."sourceUrl" AS u UNION ALL SELECT r."url" FROM "PinReference" r WHERE r."pinId" = p."id"
    ) x WHERE u ILIKE '%store.steampowered.com/%') AS "links"
  FROM "Pin" p
  WHERE p."utcDeletedDateTime" IS NULL
    -- The cache holds a row per picture, so asked, not joined.
    AND EXISTS (SELECT 1 FROM "PinBaseCache" c WHERE c."id" = p."id" AND 'Gaming' = ANY(c."categories"))
  ORDER BY p."id"`;

async function candidates(): Promise<Candidate[]> {
  if (!flags.prod) return db.query<Candidate>(CANDIDATES);
  const sql = `\\pset tuples_only on\n\\pset format unaligned\nSET LOCAL transaction_read_only = on;\nSELECT coalesce(json_agg(t), '[]') FROM (${CANDIDATES}) t;\n`;
  const out = execFileSync('sh', ['scripts/prod-sql.sh'], { input: sql, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  return JSON.parse(out.slice(out.indexOf('['), out.lastIndexOf(']') + 1));
}

type App = { name: string; type: string; comingSoon: boolean; demo: number | null } | null;

const cache: Record<string, App> = flags.cache && existsSync(flags.cache) ? JSON.parse(readFileSync(flags.cache, 'utf8')) : {};

// What the store says an app is; null for one it does not list. A throttled or
// failed request is retried, never recorded as "not listed".
async function lookup(appId: number): Promise<App> {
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
      if (flags.cache) writeFileSync(flags.cache, JSON.stringify(cache));
      return cache[appId];
    }
    if (attempt === 6) throw new Error(`Steam did not answer for app ${appId} (${res?.status ?? 'no response'})`);
    console.log(`app ${appId}: ${res?.status ?? 'no response'}, waiting`);
    await sleep(attempt * 60_000);
  }
}

// Whether the pin's title says the game's name, as whole words.
const names = (title: string, name: string) => {
  const wanted = normalizeTitle(name);
  return !!wanted && ` ${normalizeTitle(title, { keepThe: true })} `.includes(` ${wanted} `);
};

async function plan(file: string) {
  const rows = (await candidates()).filter((c) => c.merchants?.length || c.links?.length);
  console.log(`${rows.length} Gaming pins link to Steam`);
  const pins: { pinId: number; title: string; apps: (SteamApp & { name: string })[] }[] = [];
  const review: { pinId: number; title: string; appId: number; why: string }[] = [];
  for (const [i, row] of rows.entries()) {
    const own = (row.merchants ?? []).map(steamAppId).filter((id): id is number => !!id);
    const linked = (row.links ?? []).map(steamAppId).filter((id): id is number => !!id);
    const apps = new Map<number, SteamApp & { name: string }>();
    for (const appId of new Set(own.length ? own : linked)) {
      const app = await lookup(appId);
      const skip = (why: string) => review.push({ pinId: row.pinId, title: row.title, appId, why });
      if (!app) {
        skip('not listed in the store');
        continue;
      }
      if (app.type !== 'game' && app.type !== 'demo') {
        skip(`${app.type} "${app.name}"`);
        continue;
      }
      const named = names(row.title, app.name.replace(/\s+demo$/i, ''));
      if (!own.length && !named) {
        skip(`only a reference links "${app.name}", which the title does not name`);
        continue;
      }
      if (own.length && !named) skip(`kept: the Steam button's "${app.name}" is not in the title`);
      apps.set(appId, { appId, kind: app.type === 'demo' ? 'demo' : 'game', name: app.name });
      if (app.type === 'game' && app.comingSoon && app.demo) apps.set(app.demo, { appId: app.demo, kind: 'demo', name: `${app.name} demo` });
    }
    if (apps.size) pins.push({ pinId: row.pinId, title: row.title, apps: [...apps.values()].slice(0, 5) });
    if ((i + 1) % 25 === 0) console.log(`  ${i + 1}/${rows.length}`);
  }
  writeFileSync(file, JSON.stringify({ pins, review }, null, 2));
  const ids = new Set(pins.flatMap((p) => p.apps.map((a) => a.appId)));
  console.log(`${pins.length} pins, ${ids.size} apps, ${review.length} to review -> ${file}`);
}

async function apply(file: string) {
  const base = flags.base?.replace(/\/$/, '');
  if (!base || !flags.token) throw new Error('--apply needs --base and --token (a file holding an admin token)');
  const headers = { Authorization: `Bearer ${readFileSync(flags.token, 'utf8').trim()}`, 'Content-Type': 'application/json' };
  const { pins } = JSON.parse(readFileSync(file, 'utf8')) as { pins: { pinId: number; apps: SteamApp[] }[] };
  let saved = 0;
  let kept = 0;
  const failed: string[] = [];
  for (const pin of pins) {
    const url = `${base}/api/pins/${pin.pinId}/players`;
    // 204 is "nothing to show", which an unreleased game without a demo also
    // answers; saving it again is harmless.
    const current = await fetch(url, { signal: AbortSignal.timeout(60_000) });
    if (current.status === 200) {
      kept++;
      continue;
    }
    if (current.status !== 204) throw new Error(`GET ${url} answered ${current.status}`);
    await sleep(STORE_PAUSE_MS);
    const res = await fetch(url, { method: 'PUT', headers, body: JSON.stringify({ apps: pin.apps.map(({ appId, kind }) => ({ appId, kind })) }), signal: AbortSignal.timeout(60_000) });
    if (res.status === 401) throw new Error('401: the token has expired; refresh it and run again');
    if (res.ok) saved++;
    else failed.push(`${pin.pinId}: ${res.status}`);
    if ((saved + failed.length) % 25 === 0) console.log(`  ${saved} saved`);
  }
  console.log(`${saved} attached, ${kept} already charting, ${failed.length} failed${failed.length ? ` (${failed.join(', ')})` : ''}`);
}

async function run() {
  if (flags.apply) await apply(flags.apply);
  else if (flags.plan) await plan(flags.plan);
  else throw new Error('Pass --plan <file> or --apply <file>');
}

run()
  .catch((err) => {
    console.log('player backfill failed:', err.message);
    process.exitCode = 1;
  })
  .finally(() => db.closeConnection());
