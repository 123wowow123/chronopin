// Gives existing game pins their Steam player chart (PinSteamApp, 0274) from
// the Steam pages they already link. The rules are the news job's
// (src/server/jobs/steamPlayers.ts), which only looks at new pins.
//
//   npm run players:backfill -- --plan plan.json             plan from this database
//   npm run players:backfill -- --prod --plan plan.json      plan from production (read-only, over SSH)
//   npm run players:backfill -- --apply plan.json --base http://localhost:3000 --token .scrape/admin-local.token
//
// Planning covers every pin that charts nothing, so a chart taken off comes
// back. Read the plan's "review" list before applying. Apply goes through
// PUT /api/pins/:id/players and skips pins that already chart something.

import '../env';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
import * as db from '@/server/db';
import { candidatesSql, planSteamApps, storeLookup, type Candidate, type StoreApp } from '@/server/jobs/steamPlayers';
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

async function candidates(): Promise<Candidate[]> {
  if (!flags.prod) return db.query<Candidate>(candidatesSql());
  const sql = `\\pset tuples_only on\n\\pset format unaligned\nSET LOCAL transaction_read_only = on;\nSELECT coalesce(json_agg(t), '[]') FROM (${candidatesSql()}) t;\n`;
  const out = execFileSync('sh', ['scripts/prod-sql.sh'], { input: sql, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  return JSON.parse(out.slice(out.indexOf('['), out.lastIndexOf(']') + 1));
}

async function plan(file: string) {
  const cache: Record<string, StoreApp> = flags.cache && existsSync(flags.cache) ? JSON.parse(readFileSync(flags.cache, 'utf8')) : {};
  const lookup = storeLookup({ cache, attempts: 6, onAnswer: (all) => flags.cache && writeFileSync(flags.cache, JSON.stringify(all)) });
  const rows = await candidates();
  console.log(`${rows.length} Gaming pins link to Steam and chart nothing`);
  const result = await planSteamApps(rows, lookup, (done, of) => done % 25 === 0 && console.log(`  ${done}/${of}`));
  writeFileSync(file, JSON.stringify(result, null, 2));
  const ids = new Set(result.pins.flatMap((p) => p.apps.map((a) => a.appId)));
  console.log(`${result.pins.length} pins, ${ids.size} apps, ${result.review.length} to review -> ${file}`);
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
