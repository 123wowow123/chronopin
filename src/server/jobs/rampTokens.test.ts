import { describe, expect, it } from 'vitest';
import { dataVersionOf, usageLines } from './rampTokens';

const row = (period_end: string, model_maker: string, metric_value: number) => ({ period_end, metric_key: 'token_volume', model_maker, metric_value });

describe('rampTokens', () => {
  it('keeps feed values that are already in trillions', () => {
    const lines = usageLines([row('2026-11-15', 'anthropic', 164), row('2026-11-15', 'openai', 104)], 'token_volume', 1, 2);
    expect(lines[0].points[0].value).toBe(268);
  });

  it('ignores per-model rows so makers are not double-counted', () => {
    const lines = usageLines([{ ...row('2026-11-15', 'openai', 100), dimension_type: 'maker' }, { ...row('2026-11-15', 'openai', 60), dimension_type: 'model' }], 'token_volume', 1, 2);
    expect(lines[0].points[0].value).toBe(100);
  });

  it('reads the data version from the page', () => {
    expect(dataVersionOf('x{\\"dataVersion\\":\\"abc123XY\\"}')).toBe('abc123XY');
  });
});
