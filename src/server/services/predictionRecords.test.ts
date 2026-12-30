import { expect, it, vi } from 'vitest';
import { backfillHistoricalRecords } from './predictionRecords';

const { query, oddsFor } = vi.hoisted(() => ({ query: vi.fn(), oddsFor: vi.fn() }));
vi.mock('../db', () => ({ query }));
vi.mock('../model/pinView', () => ({ default: {} }));
vi.mock('../predictionMarkets', () => ({ oddsFor }));

it('counts a closed market without price history but does not record it', async () => {
  query.mockResolvedValueOnce([{ id: 1, sourceUrl: 'https://polymarket.us/event/midterms', references: [] }]).mockResolvedValueOnce([]);
  oddsFor.mockResolvedValueOnce({ closed: true, closeTime: '2026-11-03T00:00:00Z', outcomes: [{ label: 'Yes', probability: 1 }] });

  expect(await backfillHistoricalRecords()).toEqual({ pins: 1, markets: 1, recorded: 0, noHistory: 1, open: 0 });
  expect(query).toHaveBeenCalledTimes(2);
});
