import { describe, expect, it } from 'vitest';
import { cleanWeekForecast, mondayOf, weekActual } from './stockWeekForecast';

const bars = [
  { day: '2026-12-04', close: 100, volume: 1 },
  { day: '2026-12-07', close: 102, volume: 1 },
  { day: '2026-12-08', close: 104, volume: 1 },
];

describe('stockWeekForecast', () => {
  it('finds the Monday', () => {
    expect(mondayOf('2026-12-10')).toBe('2026-12-07');
    expect(mondayOf('2026-12-06')).toBe('2026-11-30');
  });
  it('measures the move since the close before the week', () => {
    expect(weekActual(bars, '2026-12-07')).toBeCloseTo(0.04);
    expect(weekActual(bars, '2026-12-14')).toBeNull();
    expect(weekActual(bars.slice(1), '2026-12-07')).toBeNull();
  });
  it('cleans a forecast', () => {
    const reason = 'Earnings on Dec 9 and a heavy-volume breakout.';
    expect(cleanWeekForecast({ symbol: 'nvda', weekOf: '2026-12-07', predictedPct: 2.456, reason })).toEqual({ symbol: 'NVDA', weekOf: '2026-12-07', predictedPct: 2.46, reason });
    expect('error' in cleanWeekForecast({ symbol: 'NVDA', weekOf: '2026-12-08', predictedPct: 2, reason })).toBe(true);
    expect('error' in cleanWeekForecast({ symbol: 'NVDA', weekOf: '2026-12-07', predictedPct: 2, reason: 'short' })).toBe(true);
  });
});
