import { describe, expect, it } from 'vitest';
import { cleanOutlook, outlookProblem } from './stockOutlook';

const ok = { side: 'bullish', symbol: 'nvda', weekOf: '2026-12-07', rationale: 'Record data-center demand and three supplier pins this week all point up.', evidence: [{ pinId: 5, title: 'A' }, { pinId: 5, title: 'dup' }] };

describe('cleanOutlook', () => {
  it('normalizes the symbol and drops repeated pins', () => {
    expect(cleanOutlook(ok)).toMatchObject({ symbol: 'NVDA', evidence: [{ pinId: 5, title: 'A' }] });
  });
  it('needs a side, reasoning and evidence', () => {
    expect(cleanOutlook({ ...ok, side: 'flat' })).toHaveProperty('error');
    expect(cleanOutlook({ ...ok, rationale: 'short' })).toHaveProperty('error');
    expect(cleanOutlook({ ...ok, evidence: [] })).toHaveProperty('error');
  });
});

describe('outlookProblem', () => {
  it('rejects the same stock on both sides', () => {
    const a = cleanOutlook(ok) as never;
    const b = cleanOutlook({ ...ok, side: 'bearish' }) as never;
    expect(outlookProblem([a, b])).not.toBeNull();
  });
});

describe('cleanOutlook length', () => {
  it('rejects a long rationale instead of cutting it', () => {
    expect(cleanOutlook({ ...ok, rationale: 'x'.repeat(601) })).toHaveProperty('error');
  });
});
