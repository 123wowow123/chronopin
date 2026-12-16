// Hourly Steam player readings for the apps pins chart (0274). Runs in the
// server process in production (STEAM_PLAYER_SAMPLING=1 to turn it on
// elsewhere, 0 to turn it off). It looks every ten minutes and reads only the
// apps without a reading in the last 55, so a restart loses nothing and costs
// no extra readings.

import { dueSteamApps, recordSteamSample, type DueSteamApp } from '../model/pinPlayers';
import { isReleased, readPlayerCount } from '../steamPlayers';
import log from '../util/log';

const CHECK_MS = 10 * 60_000;
// Steam's store allows about 200 calls in five minutes.
const STORE_PAUSE_MS = 1600;

export async function sampleSteamApps(apps: DueSteamApp[]): Promise<number> {
  let read = 0;
  // One at a time: the list is short and Valve's endpoints are shared.
  let asked = false;
  for (const app of apps) {
    // Only a game with no reading yet needs the store asked whether it is out.
    if (app.kind === 'game' && !app.sampled) {
      if (asked) await new Promise((resolve) => setTimeout(resolve, STORE_PAUSE_MS));
      asked = true;
      if (!(await isReleased(app.appId))) continue;
    }
    const players = await readPlayerCount(app.appId);
    if (players === null) continue;
    await recordSteamSample(app.appId, players);
    read++;
  }
  return read;
}

const g = globalThis as unknown as { __chronopinSteamTimer?: ReturnType<typeof setInterval>; __chronopinSteamBusy?: boolean };

export function startSteamPlayerSampling() {
  const setting = process.env.STEAM_PLAYER_SAMPLING;
  const on = setting ? setting === '1' : process.env.NODE_ENV === 'production';
  if (!on || g.__chronopinSteamTimer) return;
  const tick = async () => {
    if (g.__chronopinSteamBusy) return;
    g.__chronopinSteamBusy = true;
    try {
      await sampleSteamApps(await dueSteamApps());
    } catch (err) {
      log.warn('Steam player sampling failed:', (err as Error).message);
    } finally {
      g.__chronopinSteamBusy = false;
    }
  };
  g.__chronopinSteamTimer = setInterval(() => void tick(), CHECK_MS);
  g.__chronopinSteamTimer.unref();
}
