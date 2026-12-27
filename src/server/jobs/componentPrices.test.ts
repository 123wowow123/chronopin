import { expect, it } from 'vitest';
import { parseHistory, parseProduct, mergePrices } from './componentPrices';
import { dueSlot } from '@/lib/dailyJobs';
import { priceSchedule } from './componentPriceRun';

const now = Date.parse('2027-01-04T12:00:00Z');
const table = (name: string, price = '$1,049.99') =>
  `<table aria-labelledby="history"><tr><th>Model</th><th>Dec 1</th><th>Jan 3, 2027</th><th>Change</th></tr>
  <tr><td><a>${name}</a></td><td>$899</td><td>${price}</td><td>20%</td></tr></table>`;

it('claims a Pacific midnight slot even when the LLM driver is disabled', () => {
  expect(dueSlot(priceSchedule, new Date('2027-01-04T08:01:00Z'))?.key).toContain('2027-01-04T00:00');
  expect(dueSlot(priceSchedule, new Date(now))).toBeNull();
});
it('parses exact cohorts, currency and year rollover', () => {
  expect(parseHistory('ram', table('32GB DDR5'), now)[0]).toEqual({
    label: 'DDR5 · 32 GB', points: [{x:'2026-12-01',value:899},{x:'2027-01-03',value:1049.99}],
  });
  expect(parseHistory('ssd', table('2TB NVMe'), now)[0].label).toBe('NVMe · 2 TB');
  expect(parseHistory('radeon', table('Radeon RX 9070 XT'), now)[0].label).toBe('RX 9070 XT');
  expect(parseHistory('ram', table('32GB DDR5 laptop'), now)).toEqual([]);
  expect(parseHistory('cpu', table('Core i9-14900K', '$0'), now)).toEqual([]);
  expect(() => parseHistory('cpu', table('Core i9-14900K'), now + 7 * 86400000)).toThrow();
});
it('preserves missing lines and merges corrections without duplicating days', () => {
  const old = parseHistory('rtx', table('RTX 5090'), now);
  const other = parseHistory('rtx', table('RTX 5080'), now);
  const fresh = parseHistory('rtx', table('RTX 5090', '$999'), now);
  expect(mergePrices(old, other, fresh, fresh)).toEqual([...other, ...fresh]);
});
it('rejects a different GPU variant on a product fallback', () => {
  const html = '<meta name="description" content="RTX 5070 price today (Jan 3, 2027): from $850 at Store">';
  expect(parseProduct('RTX 5070',html,now).value).toBe(850);
  expect(() => parseProduct('RTX 5070 Ti',html,now)).toThrow();
});
