// The Steam apps a pin charts and their sampled daily player counts
// (PinSteamApp + SteamPlayerDay, 0274).

import * as db from '../db';
import { STEAM_APP_KINDS, type SteamAppKind, type SteamPlayerDayJson } from '@/lib/players';

export type SteamApp = { appId: number; kind: SteamAppKind };

// Readings closer together than this are one reading: two app containers (the
// deploy's standby) may run the sampler at once.
export const MIN_SAMPLE_GAP_MINUTES = 55;
const DAYS_SHOWN = 365;
const MOST_APPS = 5;

// The apps, or a sentence saying what is wrong with them.
export function steamAppsProblem(body: Record<string, unknown>): SteamApp[] | string {
  const list = body.apps;
  if (!Array.isArray(list) || !list.length || list.length > MOST_APPS) return `apps is a list of 1 to ${MOST_APPS} Steam apps.`;
  const out = new Map<number, SteamApp>();
  for (const [i, raw] of list.entries()) {
    const a = (raw ?? {}) as Record<string, unknown>;
    const appId = a.appId;
    if (typeof appId !== 'number' || !Number.isInteger(appId) || appId <= 0 || appId > 2_147_483_647) return `apps[${i}].appId must be a Steam app id.`;
    if (!STEAM_APP_KINDS.includes(a.kind as SteamAppKind)) return `apps[${i}].kind must be one of ${STEAM_APP_KINDS.join(', ')}.`;
    out.set(appId, { appId, kind: a.kind as SteamAppKind });
  }
  return [...out.values()];
}

// The full game first, then the demo.
export async function steamAppsForPin(pinId: number): Promise<SteamApp[]> {
  return db.query<SteamApp>(
    `SELECT "appId", "kind" FROM "PinSteamApp" WHERE "pinId" = $1 ORDER BY ("kind" = 'demo'), "appId"`,
    [pinId],
  );
}

// Replaces the pin's apps, in one transaction. Sampled days are kept.
export async function saveSteamApps(pinId: number, apps: SteamApp[]): Promise<void> {
  await db.transaction(async (query) => {
    await query(`DELETE FROM "PinSteamApp" WHERE "pinId" = $1`, [pinId]);
    for (const app of apps) {
      await query(`INSERT INTO "PinSteamApp" ("pinId", "appId", "kind") VALUES ($1, $2, $3)`, [pinId, app.appId, app.kind]);
    }
  });
}

export async function deleteSteamApps(pinId: number): Promise<void> {
  await db.query(`DELETE FROM "PinSteamApp" WHERE "pinId" = $1`, [pinId]);
}

// An app to read; `sampled` once it has any reading, so it is known to be out.
export type DueSteamApp = SteamApp & { sampled?: boolean };

// Every app some live pin charts that has no reading in the last gap.
export async function dueSteamApps(): Promise<DueSteamApp[]> {
  return db.query<DueSteamApp>(
    `SELECT a."appId", CASE WHEN bool_or(a."kind" = 'demo') THEN 'demo' ELSE 'game' END AS "kind",
       EXISTS (SELECT 1 FROM "SteamPlayerDay" s WHERE s."appId" = a."appId") AS "sampled"
     FROM "PinSteamApp" a
     JOIN "Pin" p ON p."id" = a."pinId" AND p."utcDeletedDateTime" IS NULL
     WHERE NOT EXISTS (
       SELECT 1 FROM "SteamPlayerDay" d
       WHERE d."appId" = a."appId" AND d."lastSampledAt" > now() - make_interval(mins => $1::integer))
     GROUP BY a."appId"
     ORDER BY a."appId"`,
    [MIN_SAMPLE_GAP_MINUTES],
  );
}

// Adds one reading to its UTC day, unless the day already has one this recent.
export async function recordSteamSample(appId: number, players: number, at = new Date()): Promise<void> {
  await db.query(
    `INSERT INTO "SteamPlayerDay" AS d ("appId", "day", "peak", "total", "samples", "lastSampledAt")
     VALUES ($1, ($3::timestamptz AT TIME ZONE 'UTC')::date, $2::integer, $2::integer, 1, $3::timestamptz)
     ON CONFLICT ("appId", "day") DO UPDATE
       SET "peak" = GREATEST(d."peak", excluded."peak"),
           "total" = d."total" + excluded."total",
           "samples" = d."samples" + 1,
           "lastSampledAt" = excluded."lastSampledAt"
       WHERE d."lastSampledAt" <= excluded."lastSampledAt" - make_interval(mins => $4::integer)`,
    [appId, players, at.toISOString(), MIN_SAMPLE_GAP_MINUTES],
  );
}

// The app's newest days, oldest first.
export async function steamDays(appId: number): Promise<SteamPlayerDayJson[]> {
  const rows = await db.query<{ day: string; peak: number; total: string; samples: number }>(
    `SELECT to_char("day", 'YYYY-MM-DD') AS "day", "peak", "total", "samples"
     FROM "SteamPlayerDay" WHERE "appId" = $1 ORDER BY "day" DESC LIMIT $2`,
    [appId, DAYS_SHOWN],
  );
  return rows.reverse().map((row) => ({
    day: row.day,
    peak: row.peak,
    average: Math.round(Number(row.total) / row.samples),
    samples: row.samples,
  }));
}
