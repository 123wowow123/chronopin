import { describe, expect, it } from 'vitest';
import { isVideoModelTitle, modelRelease } from '@/lib/modelSeries';
import { buildPinVideoModelChart, buildVideoUniverse, videoModelKey } from './videoModelChart';
import type { ModelPinIndex } from './modelChart';

const SAMPLE_ROWS = [
  { model_name: 'Gemini Omni 1.2 Flash', organization: 'google', rating: 1540.6, category: 'overall', leaderboard_publish_date: '2026-11-30' },
  { model_name: 'kling-4.0-20261103', organization: 'kling', rating: 1505.4, category: 'overall', leaderboard_publish_date: '2026-11-30' },
  { model_name: 'Grok Imagine Video 1.5', organization: 'xai', rating: 1487.4, category: 'overall', leaderboard_publish_date: '2026-11-30' },
  { model_name: 'Dreamina Seedance 2.5 (720p)', organization: 'bytedance', rating: 1487.0, category: 'overall', leaderboard_publish_date: '2026-11-30' },
  { model_name: 'Wan 3.0', organization: 'alibaba', rating: 1476.4, category: 'overall', leaderboard_publish_date: '2026-11-30' },
  { model_name: 'Wan 2.7', organization: 'alibaba', rating: 1337.3, category: 'overall', leaderboard_publish_date: '2026-11-30' },
  { model_name: 'Veo 3.1 (Audio)', organization: 'google', rating: 1363.6, category: 'overall', leaderboard_publish_date: '2026-11-30' },
  { model_name: 'Veo 3.1 (Audio, 1080p)', organization: 'google', rating: 1362.3, category: 'overall', leaderboard_publish_date: '2026-11-30' },
  { model_name: 'Sora 2', organization: 'openai', rating: 1342.5, category: 'overall', leaderboard_publish_date: '2026-11-30' },
  { model_name: 'Wan 2.2 A14B', organization: 'alibaba', rating: 1131.9, category: 'overall', leaderboard_publish_date: '2026-11-30' },
];

const SAMPLE_PINS: ModelPinIndex = [
  { id: 22601, title: 'Wan 3.0 Released', words: ['wan', '3.0', 'released'] },
  { id: 22602, title: 'Wan 4.0 (HappyWan) Released', words: ['wan', '4.0', 'happywan', 'released'] },
  { id: 19684, title: 'Kling 4.0 Released', words: ['kling', '4.0', 'released'] },
  { id: 19636, title: 'Seedance 2.5 Released', words: ['seedance', '2.5', 'released'] },
  { id: 21578, title: 'Google Releases Gemini Omni 1.2 Flash Video Model', words: ['google', 'releases', 'gemini', 'omni', '1.2', 'flash', 'video', 'model'] },
];

describe('videoModelChart', () => {
  it('normalizes LMArena video model names', () => {
    expect(videoModelKey('Dreamina Seedance 2.5 (720p)')).toBe('seedance 2.5');
    expect(videoModelKey('kling-4.0-20261103')).toBe('kling 4.0');
    expect(videoModelKey('Veo 3.1 (Audio, 1080p)')).toBe('veo 3.1');
    expect(videoModelKey('Wan 2.2 A14B')).toBe('wan 2.2');
  });

  it('recognizes video model families in modelSeries', () => {
    expect(modelRelease('Wan 4.0 (HappyWan) Released')?.line).toBe('wan');
    expect(modelRelease('HappyWan Released')?.model).toBe('wan 4.0');
    expect(isVideoModelTitle('Wan 4.0 (HappyWan) Released')).toBe(true);
    expect(isVideoModelTitle('Kling 4.0 Released')).toBe(true);
    expect(isVideoModelTitle('Claude Opus 4.6 Released')).toBe(false);
  });

  it('joins LMArena video Elo with published prices and computes yearly frontiers', () => {
    const universe = buildVideoUniverse(SAMPLE_ROWS);
    expect(universe.publishedOn).toBe('2026-11-30');

    const omni = universe.points.find((p) => p.key === 'gemini omni 1.2 flash');
    const wan3 = universe.points.find((p) => p.key === 'wan 3.0');
    const veo31 = universe.points.find((p) => p.key === 'veo 3.1');
    expect(omni).toMatchObject({ elo: 1541, price: 0.07, year: 2026, frontier: true });
    expect(wan3).toMatchObject({ elo: 1476, price: 0.10, year: 2026, frontier: false });
    // Keeps highest Elo across Veo 3.1 variants
    expect(veo31?.elo).toBe(1364);

    // Newly released HappyWan (Wan 4.0) is priced but awaiting LMArena score
    expect(universe.unscored.find((u) => u.key === 'wan 4.0')).toMatchObject({ price: 0.10, year: 2026 });
    // Kling 4.0 and Wan 2.7 are scored but have no published API price
    expect(universe.unpriced.find((u) => u.key === 'kling 4.0')).toMatchObject({ elo: 1505 });
    expect(universe.unpriced.find((u) => u.key === 'wan 2.7')).toMatchObject({ elo: 1337 });
  });

  it('builds charts for scored, unscored, unpriced, and unpublished video pins', () => {
    const universe = buildVideoUniverse(SAMPLE_ROWS);

    // 1. Scored + priced: Wan 3.0
    const wan3 = buildPinVideoModelChart(universe, SAMPLE_PINS, {
      id: 22601,
      title: 'Wan 3.0 Released',
      utcStartDateTime: '2026-08-24T00:00:00.000Z',
    })!;
    expect(wan3.kind).toBe('video');
    expect(wan3.pinned).toBe('wan 3.0');
    expect(wan3.pinnedYear).toBe(2026);

    // 2. Priced, awaiting LMArena Elo: Wan 4.0 (HappyWan)
    const wan4 = buildPinVideoModelChart(universe, SAMPLE_PINS, {
      id: 22602,
      title: 'Wan 4.0 (HappyWan) Released',
      utcStartDateTime: '2026-12-07T00:00:00.000Z',
    })!;
    expect(wan4.kind).toBe('video');
    expect(wan4.pinned).toBeNull();
    expect(wan4.unscored).toMatchObject({ key: 'wan 4.0', price: 0.10 });
    // Wan 3.0 is marked as same-thread (red dot) on Wan 4.0's chart
    expect(wan4.points.find((p) => p.key === 'wan 3.0')?.thread).toBe(true);

    // 3. Scored, unpriced: Kling 4.0
    const kling4 = buildPinVideoModelChart(universe, SAMPLE_PINS, {
      id: 19684,
      title: 'Kling 4.0 Released',
      utcStartDateTime: '2026-10-15T00:00:00.000Z',
    })!;
    expect(kling4.kind).toBe('video');
    expect(kling4.pinned).toBeNull();
    expect(kling4.unpriced).toMatchObject({ key: 'kling 4.0', elo: 1505, year: 2026 });

    // 4. Neither scored nor priced: Wan 2.1
    const wan21 = buildPinVideoModelChart(universe, SAMPLE_PINS, {
      id: 22596,
      title: 'Wan 2.1 Released',
      utcStartDateTime: '2025-02-25T00:00:00.000Z',
    })!;
    expect(wan21.kind).toBe('video');
    expect(wan21.performanceUnpublished).toBe(true);
  });
});
