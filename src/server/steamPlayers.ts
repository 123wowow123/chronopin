// How many people are playing a Steam app right now (Valve's Web API, no key),
// and whether a game is out yet. Nothing here throws: a failed read is null.

import { siteUrl } from '@/lib/appConfig';
import log from './util/log';

const PLAYERS = 'https://api.steampowered.com/ISteamUserStats/GetNumberOfCurrentPlayers/v1/';
const DETAILS = 'https://store.steampowered.com/api/appdetails';
const TIMEOUT_MS = 8000;
const USER_AGENT = `ChronopinBot/1.0 (+${siteUrl})`;
// A page view reuses a count this fresh; the sampler always reads anew.
const CURRENT_TTL_MS = 5 * 60_000;
const RELEASE_TTL_MS = 60 * 60_000;

type Cached<T> = Map<number, { value: T; expires: number }>;
const g = globalThis as unknown as { __chronopinSteamCurrent?: Cached<number | null>; __chronopinSteamReleased?: Cached<boolean> };

async function getJson(url: string): Promise<any> {
  try {
    const res = await fetch(url, { headers: { 'User-Agent': USER_AGENT }, signal: AbortSignal.timeout(TIMEOUT_MS), cache: 'no-store' });
    return res.ok ? await res.json() : undefined;
  } catch (err) {
    log.warn('Steam player lookup failed:', (err as Error).message);
    return undefined;
  }
}

export async function readPlayerCount(appId: number): Promise<number | null> {
  const body = await getJson(`${PLAYERS}?appid=${appId}`);
  const count = body?.response?.result === 1 ? body.response.player_count : null;
  return Number.isInteger(count) && count >= 0 ? count : null;
}

export async function currentPlayers(appId: number): Promise<number | null> {
  const cache = (g.__chronopinSteamCurrent ??= new Map());
  const hit = cache.get(appId);
  if (hit && hit.expires > Date.now()) return hit.value;
  const value = await readPlayerCount(appId);
  cache.set(appId, { value, expires: Date.now() + CURRENT_TTL_MS });
  return value;
}

// False while the store says "coming soon" - an unreleased game still reports
// a handful of testers, which is not its player count - and when the store
// does not answer.
export async function isReleased(appId: number): Promise<boolean> {
  const cache = (g.__chronopinSteamReleased ??= new Map());
  const hit = cache.get(appId);
  if (hit && hit.expires > Date.now()) return hit.value;
  const body = await getJson(`${DETAILS}?appids=${appId}&filters=release_date&l=en`);
  const entry = body?.[appId];
  // An unanswered question is not cached, so the next run asks again.
  if (!entry?.success) return false;
  const value = entry.data?.release_date?.coming_soon === false;
  cache.set(appId, { value, expires: Date.now() + RELEASE_TTL_MS });
  return value;
}
