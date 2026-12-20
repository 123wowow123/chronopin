// Top music rankings around the world, grouped by continent and then by country,
// honoring ChronoPin's west-to-east ordering and backed by native Pin records.

export * from './musicClient';

import {
  filterAndGroupMusicRankings,
  type MusicRankingEntry,
} from './musicClient';
import { RAW_SEED_MUSIC_RANKINGS } from './musicCatalog';

// Prod pin ids from the 2026-10-16 music batch (.scrape/prod-batches/music-2026-10-16/posted-prod.json)
// and verified local database seeding records.
const MUSIC_PIN_IDS: Record<string, number> = {
  "us-2025-1": 16032,
  "us-2024-1": 16033,
  "us-2023-1": 16034,
  "us-2022-1": 16035,
  "us-2021-1": 16036,
  "us-2020-1": 16037,
  "ca-2025-1": 16038,
  "ca-2024-1": 16039,
  "mx-2025-1": 16040,
  "mx-2024-1": 16041,
  "co-2025-1": 16042,
  "co-2024-1": 16043,
  "ar-2025-1": 16044,
  "ar-2024-1": 16045,
  "br-2025-1": 16046,
  "br-2024-1": 16047,
  "es-2025-1": 16048,
  "es-2024-1": 16049,
  "gb-2025-1": 16050,
  "gb-2024-1": 16051,
  "gb-2023-1": 16052,
  "fr-2025-1": 16053,
  "fr-2024-1": 16054,
  "de-2025-1": 16055,
  "de-2024-1": 16056,
  "it-2025-1": 16057,
  "se-2025-1": 16058,
  "ng-2025-1": 16059,
  "ng-2024-1": 16060,
  "za-2025-1": 16061,
  "za-2024-1": 16062,
  "cn-2025-1": 16063,
  "cn-2024-1": 16064,
  "tw-2025-1": 16065,
  "kr-2025-1": 16067,
  "kr-2024-1": 16068,
  "jp-2025-1": 16070,
  "jp-2024-1": 16071,
  "au-2025-1": 16072,
  "au-2024-1": 16073,
  "nz-2025-1": 16074,
  "ar-2026-1": 16084,
  "br-2026-1": 16085,
  "fr-2026-1": 16087,
  "de-2026-1": 16088,
  "it-2026-1": 16089,
  "gb-2026-2": 16092,
  "ng-2026-1": 16093,
  "za-2026-1": 16094,
  "tw-2026-1": 16098,
  "ca-2025-2": 16100,
  "us-2025-2": 16101,
  "us-2025-3": 16102,
  "gb-2025-2": 16103,
  "jp-2025-2": 16104,
  "kr-2025-2": 16105,
  "us-2024-2": 16106,
  "us-2024-3": 16107,
  "it-2024-1": 16108,
  "se-2024-1": 16109,
  "gb-2024-2": 16110,
  "jp-2024-2": 16111,
  "kr-2024-2": 16112,
  "tw-2024-1": 16113,
  "nz-2024-1": 16114,
  "ca-2023-1": 16115,
  "mx-2023-1": 16116,
  "us-2023-2": 16117,
  "us-2023-3": 16118,
  "ar-2023-1": 16119,
  "br-2023-1": 16120,
  "co-2023-1": 16121,
  "fr-2023-1": 16122,
  "de-2023-1": 16123,
  "it-2023-1": 16124,
  "es-2023-1": 16125,
  "se-2023-1": 16126,
  "gb-2023-2": 16127,
  "ng-2023-1": 16128,
  "za-2023-1": 16129,
  "cn-2023-1": 16130,
  "jp-2023-1": 16131,
  "jp-2023-2": 16132,
  "kr-2023-1": 16133,
  "kr-2023-2": 16134,
  "tw-2023-1": 16135,
  "au-2023-1": 16137,
  "nz-2023-1": 16138,
  "ca-2022-1": 16139,
  "mx-2022-1": 16140,
  "us-2022-2": 16141,
  "us-2022-3": 16142,
  "ar-2022-1": 16143,
  "br-2022-1": 16144,
  "co-2022-1": 16145,
  "fr-2022-1": 16146,
  "de-2022-1": 16147,
  "it-2022-1": 16148,
  "es-2022-1": 16149,
  "se-2022-1": 16150,
  "gb-2022-1": 16151,
  "ng-2022-1": 16152,
  "za-2022-1": 16153,
  "cn-2022-1": 16154,
  "jp-2022-1": 16155,
  "jp-2022-2": 16156,
  "kr-2022-1": 16157,
  "kr-2022-2": 16158,
  "tw-2022-1": 16159,
  "au-2022-1": 16160,
  "nz-2022-1": 16161,
  "ca-2021-1": 16162,
  "mx-2021-1": 16163,
  "us-2021-2": 16164,
  "us-2021-3": 16165,
  "ar-2021-1": 16166,
  "br-2021-1": 16167,
  "co-2021-1": 16168,
  "fr-2021-1": 16169,
  "de-2021-1": 16170,
  "it-2021-1": 16171,
  "es-2021-1": 16172,
  "se-2021-1": 16173,
  "gb-2021-1": 16174,
  "gb-2021-2": 16175,
  "ng-2021-1": 16176,
  "za-2021-1": 16177,
  "cn-2021-1": 16178,
  "jp-2021-1": 16179,
  "jp-2021-2": 16180,
  "kr-2021-1": 16181,
  "kr-2021-2": 16182,
  "tw-2021-1": 16183,
  "au-2021-1": 16184,
  "nz-2021-1": 16185,
  "ca-2020-1": 16186,
  "mx-2020-1": 16187,
  "us-2020-2": 16188,
  "us-2020-3": 16189,
  "ar-2020-1": 16190,
  "br-2020-1": 16191,
  "co-2020-1": 16192,
  "fr-2020-1": 16193,
  "de-2020-1": 16194,
  "it-2020-1": 16195,
  "es-2020-1": 16196,
  "se-2020-1": 16197,
  "gb-2020-1": 16198,
  "gb-2020-2": 16199,
  "ng-2020-1": 16200,
  "za-2020-1": 16201,
  "cn-2020-1": 16202,
  "jp-2020-1": 16203,
  "jp-2020-2": 16204,
  "kr-2020-1": 16205,
  "kr-2020-2": 16206,
  "tw-2020-1": 16207,
  "au-2020-1": 16208,
  "nz-2020-1": 16209,
  "ca-2019-1": 16210,
  "mx-2019-1": 16211,
  "us-2019-1": 16212,
  "us-2019-2": 16213,
  "us-2019-3": 16214,
  "ar-2019-1": 16215,
  "br-2019-1": 16216,
  "co-2019-1": 16217,
  "fr-2019-1": 16218,
  "ca-2026-1": 16219,
  "gb-2026-1": 16220,
  "au-2026-1": 16221,
  "de-2019-1": 16222,
  "it-2019-1": 16223,
  "es-2019-1": 16224,
  "se-2019-1": 16225,
  "gb-2019-1": 16226,
  "cn-2019-1": 16228,
  "jp-2019-1": 16229,
  "tw-2019-1": 16230,
  "us-2018-2": 16232,
  "us-2018-3": 16233,
  "br-2018-1": 16234,
  "co-2018-1": 16235,
  "it-2018-1": 16236,
  "jp-2018-1": 16241,
  "kr-2018-1": 16242,
  "au-2018-1": 16244,
  "nz-2018-1": 16245,
  "ca-2017-1": 16246,
  "us-2017-1": 16247,
  "us-2017-2": 16248,
  "us-2017-3": 16249,
  "br-2017-1": 16251,
  "co-2017-1": 16252,
  "fr-2017-1": 16253,
  "de-2017-1": 16254,
  "it-2017-1": 16255,
  "es-2017-1": 16256,
  "se-2017-1": 16257,
  "gb-2017-1": 16258,
  "jp-2017-1": 16262,
  "kr-2017-1": 16263,
  "tw-2017-1": 16264,
  "au-2017-1": 16265,
  "nz-2017-1": 16266,
  "ca-2018-1": 16297,
  "us-2018-1": 16231,
  "gb-2018-1": 16237,
  "cn-2018-1": 16240,
  "tw-2018-1": 16243,
  "mx-2017-1": 16298,
  "za-2019-1": 16267,
  "kr-2019-1": 16268,
  "au-2019-1": 16269,
  "nz-2019-1": 16270,
  "mx-2018-1": 16271,
  "ar-2018-1": 16272,
  "fr-2018-1": 16273,
  "de-2018-1": 16274,
  "es-2018-1": 16275,
  "se-2018-1": 16276,
  "sg-2026-1": 16277,
  "sg-2025-1": 16278,
  "sg-2024-1": 16279,
  "sg-2023-1": 16280,
  "sg-2022-1": 16281,
  "sg-2021-1": 16282,
  "sg-2020-1": 16283,
  "sg-2019-1": 16284,
  "sg-2018-1": 16285,
};

export const SEED_MUSIC_RANKINGS: MusicRankingEntry[] = RAW_SEED_MUSIC_RANKINGS.map(
  (item) => ({
    ...item,
    pinId: item.pinId ?? MUSIC_PIN_IDS[item.id],
  }),
);

/**
 * Strips heavy per-album track arrays (~1.86 MB across 586 entries) while
 * retaining album title, kind, stats, certifications, and `trackCount` so
 * collapsed `<AlbumTracklist>` headers render identically and fetch tracks on open.
 */
export function stripMusicAlbumTracks(rankings: MusicRankingEntry[]): MusicRankingEntry[] {
  return rankings.map((entry) =>
    entry.album && entry.album.tracks.length > 0
      ? {
          ...entry,
          album: {
            ...entry.album,
            trackCount: entry.album.trackCount ?? entry.album.tracks.length,
            tracks: [],
          },
        }
      : entry,
  );
}

export function getMusicRankingEntry(idOrPinId: string | number): MusicRankingEntry | undefined {
  if (typeof idOrPinId === 'number') {
    return SEED_MUSIC_RANKINGS.find((r) => r.pinId === idOrPinId);
  }
  return SEED_MUSIC_RANKINGS.find((r) => r.id === idOrPinId || String(r.pinId) === idOrPinId);
}

export function getMusicRankingByTitleOrPin(id: number, title?: string, productName?: string | null): MusicRankingEntry | undefined {
  const byPinId = SEED_MUSIC_RANKINGS.find((r) => r.pinId === id);
  if (byPinId) return byPinId;

  if (productName) {
    const pLower = productName.toLowerCase().trim();
    const byProduct = SEED_MUSIC_RANKINGS.find((r) => r.title.toLowerCase().trim() === pLower);
    if (byProduct) return byProduct;
  }

  if (title) {
    // Exact title only: substring matching let one-letter songs ("X") hijack unrelated pins.
    const tLower = title.toLowerCase().trim();
    const byTitle = SEED_MUSIC_RANKINGS.find((r) => r.title.toLowerCase().trim() === tLower);
    if (byTitle) return byTitle;
  }

  return undefined;
}

// Flattens music rankings into the exact sequential order rendered on the landing page:
// West-to-East continents, West-to-East countries, and descending years.
export function getLandingPageOrderedRankings(
  rankings: MusicRankingEntry[] = SEED_MUSIC_RANKINGS,
  options?: {
    year?: number | 'all';
    continent?: string;
    country?: string;
    query?: string;
  },
): MusicRankingEntry[] {
  const groups = filterAndGroupMusicRankings(rankings, options);
  return groups.flatMap((cg) => cg.countries.flatMap((c) => c.rankings));
}

export function getAdjacentMusicRankings(
  idOrPinId: number | string,
  customRankings?: MusicRankingEntry[],
): {
  previous: MusicRankingEntry;
  next: MusicRankingEntry;
} | undefined {
  const list =
    customRankings && customRankings.length > 0
      ? customRankings
      : getLandingPageOrderedRankings(SEED_MUSIC_RANKINGS);

  const numId = typeof idOrPinId === 'number' ? idOrPinId : Number(idOrPinId);
  const idx = list.findIndex(
    (r) =>
      r.pinId === numId ||
      r.id === String(idOrPinId) ||
      r.alsoCharted?.some((a) => a.pinId === numId || a.id === String(idOrPinId)),
  );
  if (idx === -1) return undefined;
  const previous = list[(idx - 1 + list.length) % list.length];
  const next = list[(idx + 1) % list.length];
  return { previous, next };
}
