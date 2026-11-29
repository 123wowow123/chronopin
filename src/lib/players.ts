// A game pin's Steam player counts (PinSteamApp + SteamPlayerDay, 0274): the
// shape the API answers with.

export const STEAM_APP_KINDS = ['game', 'demo'] as const;
export type SteamAppKind = (typeof STEAM_APP_KINDS)[number];

export type SteamPlayerDayJson = {
  // A UTC day, "2026-11-28".
  day: string;
  // The highest and the mean of that day's hourly readings.
  peak: number;
  average: number;
  samples: number;
};

export type PinPlayersJson = {
  appId: number;
  kind: SteamAppKind;
  sourceUrl: string;
  // Valve's count right now, or null when it did not answer.
  current: number | null;
  // Oldest first; empty until the first reading.
  days: SteamPlayerDayJson[];
};

export async function loadPinPlayers(pinId: number): Promise<PinPlayersJson[] | null> {
  try {
    const response = await fetch(`/api/pins/${pinId}/players`);
    if (response.status !== 200) return null;
    return (await response.json()) as PinPlayersJson[];
  } catch {
    return null;
  }
}
