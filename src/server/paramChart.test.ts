import { describe, expect, it } from 'vitest';
import { paramTrend, showParams } from '@/lib/paramChart';
import { buildParamChart, parseCalibration } from './paramChart';

const models = parseCalibration({
  calibration_points: [{ model: 'qwen3-32b', params_B: 32, vendor: 'alibaba' }],
  proprietary_estimates: [
    { model: 'gpt-5-think', thinking: true, estimated_B: 2000, pi_lo: 600, pi_hi: 6300 },
    { model: 'gpt-5', estimated_B: 1800, pi_lo: 560, pi_hi: 5700 },
    { model: 'gpt-5-mini', estimated_B: 94 },
  ],
});
const dates = new Map([['gpt 5', '2025-08-07'], ['gpt 5 mini', '2025-08-07']]);

describe('parameter chart', () => {
  it('keeps one entry per model, the plain run over the thinking one', () => {
    expect(models.map((m) => [m.key, m.params, m.open])).toEqual([['qwen3 32b', 32, true], ['gpt 5', 1800, false], ['gpt 5 mini', 94, false]]);
  });

  it('pins the named model and leaves off undated ones', () => {
    const chart = buildParamChart(models, dates, 'GPT-5 mini Released', [], 1, '2025-08-07');
    expect(chart.pinned).toBe('gpt 5 mini');
    expect(chart.also).toBeUndefined();
    expect(chart.points.map((p) => p.key)).toEqual(['gpt 5', 'gpt 5 mini']);
  });

  it('draws the field with nothing pinned for a model the study lacks', () => {
    expect(buildParamChart(models, dates, 'GPT-6 Released').pinned).toBeNull();
  });

  it('fits an exponential trend', () => {
    const t = paramTrend([{ date: '2025-01-01', params: 10 }, { date: '2025-01-11', params: 100 }, { date: '2025-01-21', params: 1000 }])!;
    expect([t.from, t.to, Math.round(t.start), Math.round(t.end)]).toEqual(['2025-01-01', '2025-01-21', 10, 1000]);
    expect(t.spread).toBeCloseTo(1);
    expect(paramTrend([{ date: '2025-01-01', params: 10 }])).toBeNull();
  });

  it('writes sizes short', () => {
    expect([0.27, 8, 540, 1600].map(showParams)).toEqual(['270M', '8B', '540B', '1.6T']);
  });
});
