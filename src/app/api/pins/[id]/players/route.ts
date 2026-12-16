import type { NextRequest } from 'next/server';
import type { PinPlayersJson } from '@/lib/players';
import { isAdmin, requireUser } from '@/server/auth';
import * as db from '@/server/db';
import { HttpError, intParam, json, noContent, readJson, route } from '@/server/http';
import { deleteSteamApps, saveSteamApps, steamAppsForPin, steamAppsProblem, steamDays } from '@/server/model/pinPlayers';
import { expirePinPage } from '@/server/services/cache';
import { sampleSteamApps } from '@/server/services/steamPlayerSampling';
import { currentPlayers, isReleased } from '@/server/steamPlayers';
import { steamUrl } from '@/server/steamListing';

type Ctx = RouteContext<'/api/pins/[id]/players'>;

async function authorOrAdmin(request: NextRequest, pinId: number) {
  const user = await requireUser(request);
  const [pin] = await db.query<{ userId: number | null }>(
    `SELECT "userId" FROM "Pin" WHERE "id" = $1 AND "utcDeletedDateTime" IS NULL`,
    [pinId],
  );
  if (!pin) throw new HttpError(404, 'Not Found');
  if (!isAdmin(user) && Number(pin.userId) !== Number(user.id)) throw new HttpError(403, 'Forbidden');
}

// Each app's sampled days and Valve's count right now. An unreleased game with
// no readings is left out.
async function playersForPin(pinId: number): Promise<PinPlayersJson[]> {
  const apps = await steamAppsForPin(pinId);
  const out = await Promise.all(
    apps.map(async ({ appId, kind }): Promise<PinPlayersJson | null> => {
      const days = await steamDays(appId);
      if (kind === 'game' && !days.length && !(await isReleased(appId))) return null;
      const current = await currentPlayers(appId);
      if (current === null && !days.length) return null;
      return { appId, kind, sourceUrl: steamUrl(appId), current, days };
    }),
  );
  return out.filter((app) => app !== null);
}

// The pin's Steam player counts (src/lib/players.ts), or 204 when none.
export const GET = route(async (_request: NextRequest, ctx: Ctx) => {
  const rows = await playersForPin(intParam((await ctx.params).id));
  return rows.length ? json(rows, 200, { 'Cache-Control': 'public, max-age=300' }) : noContent();
});

// Replaces the Steam apps the pin charts: body
// { apps: [{ appId, kind: 'game'|'demo' }] }. Takes a first reading at once.
export const PUT = route(async (request: NextRequest, ctx: Ctx) => {
  const pinId = intParam((await ctx.params).id);
  await authorOrAdmin(request, pinId);
  const checked = steamAppsProblem(await readJson(request));
  if (typeof checked === 'string') throw new HttpError(400, checked);
  await saveSteamApps(pinId, checked);
  await sampleSteamApps(checked);
  expirePinPage(pinId);
  return json({ apps: checked, players: await playersForPin(pinId) });
});

// Stops charting; the sampled days are kept.
export const DELETE = route(async (request: NextRequest, ctx: Ctx) => {
  const pinId = intParam((await ctx.params).id);
  await authorOrAdmin(request, pinId);
  await deleteSteamApps(pinId);
  expirePinPage(pinId);
  return noContent();
});
