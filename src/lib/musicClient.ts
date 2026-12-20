import type { MediumJson } from './types';
import { ORIGIN_BY_CODE } from './musicOrigins';

// Pure client-safe types, metadata, and grouping helpers for /music and the
// global music player. Kept free of musicCatalog.ts (3.24 MB) so client
// bundles never download the full static catalog.

export type Continent =
  | 'North America'
  | 'Latin America'
  | 'Europe'
  | 'Africa'
  | 'Asia'
  | 'Oceania';

export interface CountryMeta {
  name: string;
  code: string;
  flag: string;
  chartName: string;
  chartAuthority: string;
  longitude: number;
}

// Continents ordered West to East by approximate median longitude
export const CONTINENTS: readonly Continent[] = [
  'North America',
  'Latin America',
  'Europe',
  'Africa',
  'Asia',
  'Oceania',
] as const;

export const CONTINENT_SLUGS: Record<Continent, string> = {
  'North America': 'north-america',
  'Latin America': 'latin-america',
  Europe: 'europe',
  Africa: 'africa',
  Asia: 'asia',
  Oceania: 'oceania',
};

// Countries within each continent ordered West to East by national center longitude
export const COUNTRIES_BY_CONTINENT: Record<Continent, readonly CountryMeta[]> = {
  'North America': [
    {
      name: 'Mexico',
      code: 'MX',
      flag: '🇲🇽',
      chartName: 'Monitor Latino Mexico Top 100',
      chartAuthority: 'Monitor Latino / AMPROFON',
      longitude: -102.55,
    },
    {
      name: 'United States',
      code: 'US',
      flag: '🇺🇸',
      chartName: 'Billboard Hot 100',
      chartAuthority: 'Billboard / Luminate',
      longitude: -98.58,
    },
    {
      name: 'Canada',
      code: 'CA',
      flag: '🇨🇦',
      chartName: 'Billboard Canadian Hot 100',
      chartAuthority: 'Music Canada / Billboard',
      longitude: -96.35,
    },
  ],
  'Latin America': [
    {
      name: 'Colombia',
      code: 'CO',
      flag: '🇨🇴',
      chartName: 'Monitor Latino Colombia',
      chartAuthority: 'Monitor Latino',
      longitude: -74.29,
    },
    {
      name: 'Argentina',
      code: 'AR',
      flag: '🇦🇷',
      chartName: 'Billboard Argentina Hot 100',
      chartAuthority: 'Billboard Argentina / CAPIF',
      longitude: -63.61,
    },
    {
      name: 'Brazil',
      code: 'BR',
      flag: '🇧🇷',
      chartName: 'Crowley / Pro-Música Brasil Top 100',
      chartAuthority: 'Pro-Música Brasil / Crowley Broadcast',
      longitude: -51.92,
    },
  ],
  Europe: [
    {
      name: 'Spain',
      code: 'ES',
      flag: '🇪🇸',
      chartName: 'PROMUSICAE Top 100 Canciones',
      chartAuthority: 'PROMUSICAE / AGEDI',
      longitude: -3.74,
    },
    {
      name: 'United Kingdom',
      code: 'GB',
      flag: '🇬🇧',
      chartName: 'Official Charts UK Singles',
      chartAuthority: 'Official Charts Company',
      longitude: -1.55,
    },
    {
      name: 'France',
      code: 'FR',
      flag: '🇫🇷',
      chartName: 'SNEP Top 200 Singles',
      chartAuthority: 'SNEP',
      longitude: 2.21,
    },
    {
      name: 'Germany',
      code: 'DE',
      flag: '🇩🇪',
      chartName: 'GfK Top 100 Singles',
      chartAuthority: 'GfK Entertainment / BVMI',
      longitude: 10.45,
    },
    {
      name: 'Italy',
      code: 'IT',
      flag: '🇮🇹',
      chartName: 'FIMI Top of the Music',
      chartAuthority: 'FIMI / GfK Italia',
      longitude: 12.56,
    },
    {
      name: 'Sweden',
      code: 'SE',
      flag: '🇸🇪',
      chartName: 'Sverigetopplistan Årslistor',
      chartAuthority: 'GLF / Ifpi Sverige',
      longitude: 18.06,
    },
  ],
  Africa: [
    {
      name: 'Nigeria',
      code: 'NG',
      flag: '🇳🇬',
      chartName: 'TurnTable Official Nigeria Top 100',
      chartAuthority: 'TurnTable Charts',
      longitude: 8.67,
    },
    {
      name: 'South Africa',
      code: 'ZA',
      flag: '🇿🇦',
      chartName: 'The Official South African Charts (TOSAC)',
      chartAuthority: 'Recording Industry of South Africa (RiSA)',
      longitude: 25.08,
    },
  ],
  Asia: [
    {
      name: 'Singapore',
      code: 'SG',
      flag: '🇸🇬',
      chartName: 'The Official Singapore Chart (RIAS Top Streaming)',
      chartAuthority: 'Recording Industry Association Singapore (RIAS)',
      longitude: 103.82,
    },
    {
      name: 'China',
      code: 'CN',
      flag: '🇨🇳',
      chartName: 'TME Tencent Music Uni Chart',
      chartAuthority: 'Tencent Music Entertainment',
      longitude: 104.19,
    },
    {
      name: 'Taiwan',
      code: 'TW',
      flag: '🇹🇼',
      chartName: 'KKBOX Annual Top 100 Singles',
      chartAuthority: 'KKBOX',
      longitude: 120.96,
    },
    {
      name: 'South Korea',
      code: 'KR',
      flag: '🇰🇷',
      chartName: 'Circle Digital Chart (Melon Year-End)',
      chartAuthority: 'Korea Music Content Association (KMCA)',
      longitude: 127.76,
    },
    {
      name: 'Japan',
      code: 'JP',
      flag: '🇯🇵',
      chartName: 'Billboard Japan Hot 100 (Oricon Annual)',
      chartAuthority: 'Billboard Japan / Oricon',
      longitude: 139.69,
    },
  ],
  Oceania: [
    {
      name: 'Australia',
      code: 'AU',
      flag: '🇦🇺',
      chartName: 'ARIA Top 100 Singles',
      chartAuthority: 'Australian Recording Industry Association',
      longitude: 133.77,
    },
    {
      name: 'New Zealand',
      code: 'NZ',
      flag: '🇳🇿',
      chartName: 'Recorded Music NZ Official Top 40',
      chartAuthority: 'Recorded Music NZ',
      longitude: 174.88,
    },
  ],
};

export interface MusicRankingEntry {
  media?: MediumJson[];
  id: string;
  year: number;
  rank: number;
  title: string;
  artist: string;
  chartName: string;
  chartAuthority: string;
  continent: Continent;
  country: string;
  countryCode: string;
  countryFlag: string;
  sourceUrl: string;
  releaseDate: string;
  genres: string[];
  artworkUrl: string;
  audioUrl?: string;
  youtubeId?: string;
  youtubeUrl?: string;
  streamsOrUnits?: string;
  weeksAtNumberOne?: number;
  summary: string;
  pinId?: number;
  /** Surviving pin title when the card links to a consolidated multi-year chart pin instead of a single-song pin. */
  pinTitle?: string;
  /** Where the music was produced (primary artist's origin); the chart fields above are where it charted. */
  originCountry?: string;
  originCountryCode?: string;
  originFlag?: string;
  originContinent?: Continent;
  /** City / region of origin when known. */
  originArea?: string;
  /** The album (or single/EP) this recording is released on. */
  album?: MusicAlbum;
  /** Published weekly-chart run of the song (peak, weeks charted, weeks at #1). */
  songStats?: MusicSongStats;
  /** Other chart entries for this same song (other countries or years); the landing page shows one card with every year's label. */
  alsoCharted?: MusicAlsoCharted[];
}

export interface MusicAlsoCharted {
  id: string;
  pinId?: number;
  year: number;
  rank: number;
  country: string;
  countryCode: string;
  countryFlag: string;
  chartName: string;
}

export interface MusicSongStats {
  peak?: number | null;
  weeksOnChart?: number | null;
  weeksAtNumberOne?: number | null;
  chart?: string;
  sourceUrl?: string;
  asOf?: string;
}

export interface MusicAlbumCertification {
  body: string;
  level: string;
  region?: string;
  date?: string | null;
}

export interface MusicAlbumStats {
  certifications: MusicAlbumCertification[];
  /** Sourced sales figure with its unit type and market. */
  units?: string | null;
  peak?: { chart: string; position: number } | null;
  sourceUrl?: string;
}

export interface MusicAlbumTrack {
  n: number;
  title: string;
  /** 30-second preview clip. */
  previewUrl: string;
  durationMs?: number;
  /** Who performs this track when it differs from the entry's artist (a contest's entries). */
  artist?: string;
}

export interface MusicAlbum {
  title: string;
  kind: 'album' | 'single' | 'ep';
  url?: string;
  artworkUrl?: string;
  releaseDate?: string;
  trackCount?: number;
  stats?: MusicAlbumStats;
  tracks: MusicAlbumTrack[];
}

export interface CountryGroup {
  country: string;
  countryCode: string;
  countryFlag: string;
  chartName: string;
  chartNames: string[];
  chartAuthority: string;
  longitude: number;
  rankings: MusicRankingEntry[];
}

export interface ContinentGroup {
  name: Continent;
  slug: string;
  countries: CountryGroup[];
}

export const YEARS_AVAILABLE = [2026, 2025, 2024, 2023, 2022, 2021, 2020, 2019, 2018, 2017] as const;

// Where the music was produced. Falls back to the chart's country until an origin is known.
export function originOf(item: MusicRankingEntry): { continent: Continent; name: string; code: string; flag: string } {
  return {
    continent: item.originContinent ?? item.continent,
    name: item.originCountry ?? item.country,
    code: item.originCountryCode ?? item.countryCode,
    flag: item.originFlag ?? item.countryFlag,
  };
}

// Helper to filter and group music rankings hierarchically by the continent and country the
// music was produced in (west to east), not by the chart it appeared on.
const songKey = (r: MusicRankingEntry) => {
  const norm = (v: string) =>
    v.toLowerCase().normalize('NFKD').replace(/\(.*?\)|\[.*?\]/g, ' ').replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
  const lead = r.artist.split(/\s+(?:&|ft\.?|feat\.?|featuring|x|and|with|×)\s+|,\s*/i)[0];
  return `${norm(r.title)}|${norm(lead)}`;
};

// One song is one card however many charts or years ranked it: the latest year (then the chart in the
// artist's own country, then the best rank) leads, and the other entries hang off it as `alsoCharted`.
function mergeSameSong(list: MusicRankingEntry[]): MusicRankingEntry[] {
  const groups = new Map<string, MusicRankingEntry[]>();
  for (const r of list) groups.set(songKey(r), [...(groups.get(songKey(r)) ?? []), r]);
  const out: { at: number; entry: MusicRankingEntry }[] = [];
  for (const items of groups.values()) {
    if (items.length === 1) {
      out.push({ at: list.indexOf(items[0]), entry: items[0] });
      continue;
    }
    const home = (r: MusicRankingEntry) => (r.countryCode === originOf(r).code ? 0 : 1);
    const [lead, ...rest] = [...items].sort((a, b) => b.year - a.year || home(a) - home(b) || a.rank - b.rank);
    const alsoCharted = rest.map((r) => ({
      id: r.id,
      pinId: r.pinId,
      year: r.year,
      rank: r.rank,
      country: r.country,
      countryCode: r.countryCode,
      countryFlag: r.countryFlag,
      chartName: r.chartName,
    }));
    out.push({ at: list.indexOf(lead), entry: { ...lead, alsoCharted } });
  }
  return out.sort((a, b) => a.at - b.at).map((o) => o.entry);
}

export function filterAndGroupMusicRankings(
  rankings: MusicRankingEntry[],
  options: {
    year?: number | 'all';
    continent?: string;
    country?: string;
    query?: string;
  } = {},
): ContinentGroup[] {
  const { year = 'all', continent = 'all', country = 'all', query = '' } = options;
  const q = query.trim().toLowerCase();

  const filtered = rankings.filter((item) => {
    const origin = originOf(item);
    if (year !== 'all' && item.year !== Number(year)) return false;
    if (continent !== 'all' && origin.continent !== continent) return false;
    if (country !== 'all' && origin.name !== country) return false;
    if (q) {
      const hay = [
        item.title,
        item.artist,
        origin.name,
        item.originArea ?? '',
        item.country,
        item.chartName,
        item.album?.title ?? '',
        ...item.genres,
      ];
      if (!hay.some((h) => h.toLowerCase().includes(q))) return false;
    }
    return true;
  });

  const continentMap = new Map<Continent, Map<string, MusicRankingEntry[]>>();
  for (const c of CONTINENTS) continentMap.set(c, new Map());
  for (const item of filtered) {
    const { continent: c, name } = originOf(item);
    const countryMap = continentMap.get(c) ?? new Map<string, MusicRankingEntry[]>();
    continentMap.set(c, countryMap);
    countryMap.set(name, [...(countryMap.get(name) ?? []), item]);
  }

  const groups: ContinentGroup[] = [];
  for (const c of CONTINENTS) {
    const countryMap = continentMap.get(c);
    if (!countryMap || countryMap.size === 0) continue;

    const countryGroups: CountryGroup[] = [];
    for (const [name, rawList] of countryMap) {
      rawList.sort((a, b) => b.year - a.year || a.rank - b.rank);
      const list = mergeSameSong(rawList);
      const o = originOf(list[0]);
      const longitude =
        ORIGIN_BY_CODE[o.code]?.longitude ??
        COUNTRIES_BY_CONTINENT[c].find((m) => m.code === o.code)?.longitude ??
        0;
      const charts = [...new Set(list.map((r) => r.chartName))];
      const authorities = [...new Set(list.map((r) => r.chartAuthority))];
      countryGroups.push({
        country: name,
        countryCode: o.code,
        countryFlag: o.flag,
        chartName: charts.join(' · '),
        chartNames: charts,
        chartAuthority: authorities.join(' · '),
        longitude,
        rankings: list,
      });
    }
    countryGroups.sort((a, b) => a.longitude - b.longitude);

    groups.push({ name: c, slug: CONTINENT_SLUGS[c], countries: countryGroups });
  }

  return groups;
}

export function getAvailableYears(rankings: MusicRankingEntry[]): number[] {
  const years = new Set<number>();
  for (const r of rankings) {
    years.add(r.year);
  }
  return Array.from(years).sort((a, b) => b - a);
}
