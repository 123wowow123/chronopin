import { describe, expect, it } from 'vitest';
import { filingBatches } from './personTradesImport';

describe('filingBatches', () => {
  const filing = (id: string, n: number) => ({ id, trades: Array.from({ length: n }, (_, i) => i) });

  it('groups filings and splits one over the trade cap into parts of its own', () => {
    const out = filingBatches([filing('a', 1), filing('big', 3005), filing('b', 2)]);
    expect(out.map((b) => b.map((f) => [f.id, f.trades.length]))).toEqual([
      [['a', 1], ['b', 2]],
      [['big', 2000]],
      [['big', 1005]],
    ]);
  });
});
