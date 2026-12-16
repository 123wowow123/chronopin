// Cost against quality for AI video models: LMArena's text-to-video Elo
// (keyless Hugging Face leaderboard dataset, cached 1h) joined to published
// per-second API prices (src/server/data/videoModelPrices.json, 720p standard
// tier where offered). Returns the same ModelChartData shape as text models
// with `kind: 'video'` so PinModelChart renders both.

import { markFrontier, modelKey, type ModelChartData, type ModelPoint, type UnpricedModel, type UnscoredModel } from '@/lib/modelChart';
import { modelRelease } from '@/lib/modelSeries';
import { pinPath } from '@/lib/seo';
import videoPrices from './data/videoModelPrices.json';
import { hasRun, pinFor, type ModelPinIndex, type ModelUniverse } from './modelChart';
import log from './util/log';

const VIDEO_ARENA_URL =
  'https://datasets-server.huggingface.co/rows?dataset=lmarena-ai/leaderboard-dataset&config=text_to_video&split=latest&offset=0&length=100';
const TIMEOUT_MS = 20000;
const TTL_MS = 60 * 60 * 1000;
const ERROR_TTL_MS = 5 * 60 * 1000;
const UA = 'ChronoPin/1.0 (https://chronopin.com) video model chart fetch';

type ArenaRow = {
  model_name?: string;
  organization?: string | null;
  rating?: number;
  category?: string;
  leaderboard_publish_date?: string | null;
};

type VideoPriceEntry = {
  key: string;
  aliases?: string[];
  name: string;
  organization: string | null;
  price: number;
  year: number;
  note?: string;
};

const PRICE_ENTRIES = videoPrices as VideoPriceEntry[];

// Normalize video model names across LMArena and Chronopin titles:
// "Dreamina Seedance 2.5 (720p)" -> "seedance 2.5"
// "kling-4.0-20261103" -> "kling 4.0"
// "Veo 3.1 (Audio, 1080p)" -> "veo 3.1"
// "Wan 2.2 A14B" -> "wan 2.2"
export function videoModelKey(raw: string): string {
  let s = modelKey(raw);
  s = s.replace(/^dreamina\s+/, '');
  s = s.replace(/\s+(?:a\d+b|v?\d+b|standard|preview|video)$/g, '');
  // Keep "grok imagine video" distinct from bare "grok imagine" only when versioned:
  // "grok imagine video 1.5" stays as-is; "grok imagine video" (no version) stays "grok imagine video".
  if (s === 'grok imagine') s = 'grok imagine video';
  return s.trim();
}

function wordsOf(text: string): string[] {
  return text
    .toLowerCase()
    .replace(/[‐‑‒–]/g, '-')
    .replace(/[^a-z0-9.]+/g, ' ')
    .replace(/\.+(?=\s|$)/g, '')
    .trim()
    .split(/\s+/)
    .filter(Boolean);
}

// Build alias lookup from any normalized key/alias -> canonical VideoPriceEntry.
const PRICE_BY_KEY = new Map<string, VideoPriceEntry>();
for (const entry of PRICE_ENTRIES) {
  PRICE_BY_KEY.set(entry.key, entry);
  for (const alias of entry.aliases ?? []) {
    PRICE_BY_KEY.set(alias, entry);
  }
}

export function buildVideoUniverse(rows: ArenaRow[]): ModelUniverse {
  let publishedOn: string | null = null;
  const arenaByKey = new Map<string, { name: string; organization: string | null; elo: number }>();

  for (const row of rows) {
    if (row.category && row.category !== 'overall') continue;
    if (!row.model_name || typeof row.rating !== 'number' || !Number.isFinite(row.rating)) continue;
    if (!publishedOn && row.leaderboard_publish_date) publishedOn = row.leaderboard_publish_date.slice(0, 10);

    const rawKey = videoModelKey(row.model_name);
    const matchedPrice = PRICE_BY_KEY.get(rawKey);
    const key = matchedPrice ? matchedPrice.key : rawKey;
    const elo = Math.round(row.rating);
    const prev = arenaByKey.get(key);
    if (!prev || elo > prev.elo) {
      arenaByKey.set(key, {
        name: matchedPrice ? matchedPrice.name : row.model_name,
        organization: matchedPrice?.organization ?? row.organization ?? null,
        elo,
      });
    }
  }

  const points: ModelPoint[] = [];
  const unscored: UnscoredModel[] = [];
  const unpriced: UnpricedModel[] = [];
  const matchedKeys = new Set<string>();

  for (const entry of PRICE_ENTRIES) {
    const arena = arenaByKey.get(entry.key);
    if (arena) {
      matchedKeys.add(entry.key);
      points.push({
        key: entry.key,
        name: entry.name,
        organization: entry.organization ?? arena.organization,
        elo: arena.elo,
        price: entry.price,
        year: entry.year,
      });
    } else {
      unscored.push({
        key: entry.key,
        name: entry.name,
        organization: entry.organization,
        price: entry.price,
        year: entry.year,
      });
    }
  }

  for (const [key, arena] of arenaByKey) {
    if (!matchedKeys.has(key)) {
      unpriced.push({
        key,
        name: arena.name,
        elo: arena.elo,
        organization: arena.organization,
      });
    }
  }

  // Mark Pareto frontier per release year across all priced+scored video models.
  const byYear = new Map<number, ModelPoint[]>();
  for (const p of points) {
    const list = byYear.get(p.year) ?? [];
    list.push(p);
    byYear.set(p.year, list);
  }
  const marked: ModelPoint[] = [];
  for (const list of byYear.values()) {
    marked.push(...markFrontier(list));
  }

  return { points: marked, publishedOn, unscored, unpriced };
}

async function fetchVideoUniverse(): Promise<ModelUniverse | null> {
  try {
    const response = await fetch(VIDEO_ARENA_URL, {
      headers: { 'User-Agent': UA, Accept: 'application/json' },
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (!response.ok) throw new Error(`Hugging Face answered ${response.status}`);
    const data = (await response.json()) as { rows?: { row?: ArenaRow }[] };
    const rows = (data.rows ?? []).map((r) => r.row).filter((r): r is ArenaRow => !!r);
    if (!rows.length) return null;
    return buildVideoUniverse(rows);
  } catch (err) {
    log.error('videoModelChart', (err as Error)?.message);
    return null;
  }
}

let cache: { expires: number; promise: Promise<ModelUniverse | null> } | null = null;

export function cachedVideoModelUniverse(): Promise<ModelUniverse | null> {
  if (cache && cache.expires > Date.now()) return cache.promise;
  const promise = fetchVideoUniverse().then((u) => {
    if (!u && cache?.promise === promise) cache.expires = Date.now() + ERROR_TTL_MS;
    return u;
  });
  cache = { expires: Date.now() + TTL_MS, promise };
  return promise;
}

function titleMatchesEntry(titleWords: string[], key: string, aliases?: string[]): boolean {
  for (const candidate of [key, ...(aliases ?? [])]) {
    const run = wordsOf(candidate);
    if (run.length && hasRun(titleWords, run)) return true;
  }
  return false;
}

function pickBestMatch<T extends { key: string }>(
  titleWords: string[],
  items: T[],
  aliasesOf: (item: T) => string[] | undefined,
): T | null {
  const hits = items.filter((item) => titleMatchesEntry(titleWords, item.key, aliasesOf(item)));
  if (!hits.length) return null;
  // Longest key wins ("seedance 2.5 flash" over "seedance 2.5", "veo 3.1 fast" over "veo 3.1").
  hits.sort((a, b) => wordsOf(b.key).length - wordsOf(a.key).length);
  return hits[0];
}

export function buildPinVideoModelChart(
  universe: ModelUniverse,
  pins: ModelPinIndex,
  pin: { id: number; title: string; utcStartDateTime: string | Date },
): ModelChartData | null {
  if (!universe.points.length) return null;

  const titleWords = wordsOf(pin.title);
  const pinLine = modelRelease(pin.title)?.line ?? null;
  const keys = universe.points.map((p) => wordsOf(p.key));

  // Map each plotted video model to its Chronopin pin (if one exists) and mark same-thread dots.
  const enriched: ModelPoint[] = universe.points.map((p) => {
    const entry = PRICE_BY_KEY.get(p.key);
    let matched = pinFor(pins, p.key, keys);
    if (!matched && entry?.aliases?.length) {
      for (const alias of entry.aliases) {
        matched = pinFor(pins, alias, keys);
        if (matched) break;
      }
    }
    const line = modelRelease(p.name)?.line ?? modelRelease(p.key)?.line ?? null;
    const thread = !!(pinLine && line && pinLine === line);
    return {
      ...p,
      ...(matched ? { pinId: matched.id, href: pinPath({ id: matched.id, title: matched.title }) } : {}),
      ...(thread ? { thread: true } : {}),
    };
  });

  const years = [...new Set(enriched.map((p) => p.year))].sort((a, b) => b - a);
  const pinYear = new Date(pin.utcStartDateTime).getUTCFullYear() || years[0];

  // 1. Pinned model is both scored & priced
  const scoredMatch = pickBestMatch(titleWords, enriched, (p) => PRICE_BY_KEY.get(p.key)?.aliases);
  if (scoredMatch) {
    const points = enriched.map((p) =>
      p.key === scoredMatch.key ? { ...p, pinId: pin.id, href: pinPath({ id: pin.id, title: pin.title }), thread: false } : p,
    );
    return {
      kind: 'video',
      points,
      years,
      pinned: scoredMatch.key,
      pinnedYear: scoredMatch.year,
      publishedOn: universe.publishedOn,
    };
  }

  // 2. Pinned model has a published price but is awaiting LMArena video Elo
  const unscoredMatch = pickBestMatch(titleWords, universe.unscored, (u) => PRICE_BY_KEY.get(u.key)?.aliases);
  if (unscoredMatch) {
    return {
      kind: 'video',
      points: enriched,
      years,
      pinned: null,
      pinnedYear: unscoredMatch.year,
      publishedOn: universe.publishedOn,
      unscored: unscoredMatch,
    };
  }

  // 3. Pinned model has an LMArena video Elo but no published API price yet (e.g. Kling 4.0, Wan 2.7)
  const unpricedMatch = pickBestMatch(titleWords, universe.unpriced, () => undefined);
  if (unpricedMatch) {
    const allYears = years.includes(pinYear) ? years : [...years, pinYear].sort((a, b) => b - a);
    return {
      kind: 'video',
      points: enriched,
      years: allYears,
      pinned: null,
      pinnedYear: pinYear,
      publishedOn: universe.publishedOn,
      unpriced: { ...unpricedMatch, year: pinYear },
    };
  }

  // 4. Known video model pin with neither score nor published price yet (e.g. Wan 2.1)
  return {
    kind: 'video',
    points: enriched,
    years,
    pinned: null,
    pinnedYear: pinYear,
    publishedOn: universe.publishedOn,
    performanceUnpublished: true,
  };
}
