import { afterEach, describe, expect, it, vi } from 'vitest';
import { cachedLocalizedMapPins, cachedMapPins, mapPins, type MapQuery } from './mapPins';
import snapshot from '@/server/data/sanDiegoRestaurants.preview.json';

const { search, queryForMap, queryForMapByIds, forPins, dbQuery } = vi.hoisted(() => ({
  search: vi.fn(),
  queryForMap: vi.fn(),
  queryForMapByIds: vi.fn(),
  forPins: vi.fn(),
  dbQuery: vi.fn(),
}));
vi.mock('./search', () => ({ searchPinIds: search }));
vi.mock('../model/pins', () => ({ default: { queryForMap, queryForMapByIds } }));
vi.mock('./timeline', () => ({ timelineMinConfidence: vi.fn() }));
vi.mock('../db', () => ({ query: dbQuery }));
vi.mock('../model/pinTranslation', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../model/pinTranslation')>();
  return {
    ...actual,
    default: { ...actual.default, forPins },
  };
});

const query: MapQuery = { from: null, to: null, createdSince: null, q: 'pin:6427,6431', onlyWatched: false, userId: null, timeZone: 'America/Los_Angeles' };
afterEach(() => { vi.unstubAllEnvs(); vi.clearAllMocks(); });

describe('restaurant map previews', () => {
  it('filters the restaurant layer and includes all local restaurant previews', async () => {
    vi.stubEnv('NODE_ENV', 'development');
    queryForMap.mockImplementation(async () => []);
    const pins = await mapPins({ ...query, q: '', restaurantsOnly: true });
    expect(queryForMap).toHaveBeenCalledWith(expect.objectContaining({ restaurantsOnly: true }));
    expect(pins).toHaveLength(18);
    expect(pins.every((pin) => pin.categories?.includes('Food') && pin.latitude != null && pin.longitude != null)).toBe(true);
    expect(await mapPins({ ...query, q: '', restaurantsOnly: true, onlyWatched: true, userId: 1 })).toEqual([]);
    vi.stubEnv('NODE_ENV', 'production');
    expect(await mapPins({ ...query, q: '', restaurantsOnly: true })).toEqual([]);
  });

  it('narrows restaurant searches to restaurant pins in SQL', async () => {
    vi.stubEnv('NODE_ENV', 'production');
    search.mockResolvedValue([snapshot[0].id, snapshot[1].id]);
    queryForMapByIds.mockResolvedValue([{ ...snapshot[0], sourceUrl: null }]);
    const pins = await mapPins({ ...query, restaurantsOnly: true });
    expect(queryForMapByIds).toHaveBeenCalledWith([snapshot[0].id, snapshot[1].id], expect.objectContaining({ restaurantsOnly: true }));
    expect(pins.map((pin) => pin.id)).toEqual([snapshot[0].id]);
  });

  it('supplies coordinates for requested restaurant IDs missing locally', async () => {
    vi.stubEnv('NODE_ENV', 'development');
    search.mockResolvedValue([]);
    queryForMapByIds.mockResolvedValue([]);
    const pins = await mapPins(query);
    expect(pins.map((pin) => pin.id)).toEqual([6427, 6431]);
    expect(pins.every((pin) => pin.latitude != null && pin.longitude != null)).toBe(true);
  });

  it('keeps stored pins and does not duplicate them', async () => {
    vi.stubEnv('NODE_ENV', 'development');
    search.mockResolvedValue([snapshot[0].id]);
    queryForMapByIds.mockResolvedValue([{ ...snapshot[0], title: 'Stored title', sourceUrl: null }]);
    const pins = await mapPins(query);
    expect(pins).toHaveLength(2);
    expect(pins.find((pin) => pin.id === 6427)?.title).toBe('Stored title');
  });

  it('includes established top restaurant pins in the local map', async () => {
    vi.stubEnv('NODE_ENV', 'development');
    search.mockResolvedValue([]);
    queryForMapByIds.mockResolvedValue([]);
    const pins = await mapPins({ ...query, q: 'pin:6439,6444' });
    expect(pins.map((pin) => pin.id)).toEqual([6439, 6444]);
    expect(pins.every((pin) => pin.latitude != null && pin.longitude != null)).toBe(true);
  });

  it('respects time and posted-date filters for previews', async () => {
    vi.stubEnv('NODE_ENV', 'development');
    search.mockResolvedValue([]);
    queryForMapByIds.mockResolvedValue([]);
    expect(await mapPins({ ...query, to: new Date('2026-10-01') })).toEqual([]);
    expect(await mapPins({ ...query, createdSince: new Date('2026-10-07') })).toEqual([]);
  });

  it('does not supplement watched searches, searches with other filters, or production', async () => {
    vi.stubEnv('NODE_ENV', 'development');
    search.mockResolvedValue([]);
    queryForMapByIds.mockResolvedValue([]);
    expect(await mapPins({ ...query, onlyWatched: true, userId: 1 })).toEqual([]);
    expect(await mapPins({ ...query, q: 'pin:6427 tag:Italian' })).toEqual([]);
    vi.stubEnv('NODE_ENV', 'production');
    expect(await mapPins(query)).toEqual([]);
  });

  it('does not mutate cached English map pins when serving localized map pins', async () => {
    vi.stubEnv('NODE_ENV', 'production');
    vi.stubEnv('SESSION_SECRET', 'unit-test-production-session-secret-0123456789');
    const { sourceHash } = await import('../model/pinTranslation');
    const pinRow = {
      id: 9001,
      title: 'English Rocket Launch',
      description: null,
      longFormSummary: null,
      dateConfidenceReasoning: null,
      delayReasoning: null,
    };
    const hash = sourceHash(pinRow);
    search.mockResolvedValue([9001]);
    queryForMapByIds.mockResolvedValue([{ id: 9001, title: 'English Rocket Launch', latitude: 28.5, longitude: -80.6, sourceUrl: null }]);
    dbQuery.mockResolvedValue([pinRow]);
    forPins.mockImplementation(async (_ids: number[], locale: string) =>
      new Map([[9001, { pinId: 9001, locale, title: locale === 'zh' ? '中文火箭发射' : 'Lanzamiento de cohete', sourceHash: hash }]]),
    );

    const localeQuery: MapQuery = { ...query, q: 'pin:9001' };
    const enBefore = await cachedMapPins(localeQuery);
    expect(enBefore[0].title).toBe('English Rocket Launch');

    const zh = await cachedLocalizedMapPins(localeQuery, 'zh');
    expect(zh[0].title).toBe('中文火箭发射');
    expect(zh[0].originalTitle).toBe('English Rocket Launch');

    const enAfter = await cachedLocalizedMapPins(localeQuery, 'en');
    expect(enAfter[0].title).toBe('English Rocket Launch');
    expect(enAfter[0].originalTitle).toBeUndefined();

    const es = await cachedLocalizedMapPins(localeQuery, 'es');
    expect(es[0].title).toBe('Lanzamiento de cohete');
    expect(es[0].originalTitle).toBe('English Rocket Launch');
  });
});
