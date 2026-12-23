import { describe, expect, it } from 'vitest';
import { forecastInTime, pickHit, pickMove } from './stockOutlook';

const bars = [
  { day: '2026-12-04', close: 100 },
  { day: '2026-12-07', close: 110 },
  { day: '2026-12-09', close: 120 },
  { day: '2026-12-11', close: 90 },
  { day: '2026-12-14', close: 200 },
];

describe('pickMove', () => {
  it('runs from the close before the week for a pick made ahead of it', () => {
    expect(pickMove(bars, '2026-12-07', '2026-12-06T21:43:00Z')).toBeCloseTo(-0.1);
  });
  it('does not credit a mid-week pick with the days already gone', () => {
    // 18:58 New York on the 9th: that day's close was known.
    expect(pickMove(bars, '2026-12-07', '2026-12-09T23:58:00Z')).toBeCloseTo(90 / 120 - 1);
    // 10:15 New York on the 9th: it was not.
    expect(pickMove(bars, '2026-12-07', '2026-12-09T15:15:00Z')).toBeCloseTo(90 / 110 - 1);
  });
  it('is null until a session closes after the pick', () => {
    expect(pickMove(bars.slice(0, 1), '2026-12-07', '2026-12-06T21:43:00Z')).toBeNull();
    expect(pickMove(bars, '2026-12-07', '2026-12-11T23:00:00Z')).toBeNull();
  });
});

describe('pickHit and forecastInTime', () => {
  it('judges by side', () => {
    expect(pickHit('bearish', -0.02)).toBe(true);
    expect(pickHit('bullish', -0.02)).toBe(false);
    expect(pickHit('bullish', null)).toBeNull();
  });
  it('rejects a forecast saved after the week closed', () => {
    expect(forecastInTime('2026-12-07', '2026-12-12T02:03:00Z')).toBe(false);
    expect(forecastInTime('2026-12-14', '2026-12-16T01:38:00Z')).toBe(true);
  });
});
