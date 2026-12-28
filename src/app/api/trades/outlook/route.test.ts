import { expect, it, vi } from 'vitest';
import { GET } from './route';

vi.mock('@/server/model/stockOutlook', () => ({
  getStockOutlook: async () => [{ symbol: 'NKE', weekOf: '2026-12-28' }],
}));
vi.mock('@/server/model/stockWeekForecast', () => ({
  weekForecasts: async (week: string, symbols: string[]) => week === '2026-12-28' && symbols.includes('NKE')
    ? [{ symbol: 'NKE', predictedPct: -2, latestPredictedPct: -0.5, updatedAt: '2026-12-28T15:33:53Z' }]
    : [],
}));
vi.mock('@/server/stocks', () => ({
  fetchDailyBars: async () => [
    { day: '2026-12-24', close: 100 },
    { day: '2026-12-28', close: 101 },
    { day: '2027-01-04', close: 110 },
  ],
}));

it('uses the saved outlook week for the original, revision and actual across a rollover', async () => {
  const { picks } = await (await GET()).json();
  expect(picks[0].week).toMatchObject({ predicted: -2, latestPredicted: -0.5, updatedAt: '2026-12-28T15:33:53Z' });
  expect(picks[0].week.actual).toBeCloseTo(0.01);
});
