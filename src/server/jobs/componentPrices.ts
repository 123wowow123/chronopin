import { parseDocument, DomUtils } from 'htmlparser2';
import { feeds, feedKeys, retailSlug, productUrl, trendUrl, type Feed } from '@/lib/componentPrices';
import { forecastProblem, snapshotProblem, type ForecastLine, type ForecastPoint } from '@/lib/industryForecast';
import * as db from '../db';
import { saveIndustryForecast } from '../model/industryForecast';
import { industryForecastRequest, prodBase, retailForecastRow } from './pinApi';

const dayMs = 86400000;
function parseDay(raw: string, year: number) {
  const m = raw.match(/^([A-Z][a-z]{2}) (\d{1,2})$/);
  if (!m) throw new Error('Unknown date: ' + raw);
  const month = 'Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec'.split(' ').indexOf(m[1]);
  const d = new Date(Date.UTC(year, month, Number(m[2])));
  if (month < 0 || d.getUTCMonth() !== month) throw new Error('Invalid day: ' + raw);
  return d.toISOString().slice(0, 10);
}

function dated(raw: string, now: number) {
  const match = /^(.+), (\d{4})$/.exec(raw);
  if (!match) throw new Error('Missing observation year');
  const x = parseDay(match[1], Number(match[2]));
  const age = now - Date.parse(x);
  if (age < 0 || age > 5 * dayMs) throw new Error('Unexpected publication date ' + x);
  return x;
}

function dollars(raw: string) {
  if (!/^\$(?:\d+|\d{1,3}(?:,\d{3})+)(?:\.\d{1,2})?$/.test(raw)) return null;
  const value = Number(raw.slice(1).replaceAll(',', ''));
  return value > 0 && value < 100000 ? value : null;
}

function model(raw: string) {
  return raw.replace(/^Radeon /, '').replace(/^(\d+)(GB|TB) (DDR[45]|NVMe|SATA)$/, '$3 · $1 $2');
}

export function parseHistory(key: Feed, html: string, now = Date.now()): ForecastLine[] {
  const table = DomUtils.findOne(e => e.name === 'table' && e.attribs['aria-labelledby'] === 'history', parseDocument(html).children);
  if (!table) throw new Error('Price history table missing');
  const rows = DomUtils.getElementsByTagName('tr', table).map(row =>
    DomUtils.getChildren(row).filter(n => 'name' in n && ['th','td'].includes(n.name))
      .map(n => DomUtils.textContent(n).trim().replace(/\s+/g, ' ')));
  const header = rows.shift()?.slice(1, -1);
  if (!header?.length) throw new Error('Price history dates missing');
  const last = dated(header.at(-1)!, now);
  const year = Number(last.slice(0, 4));
  const days = header.slice(0, -1).map(d => {
    const x = parseDay(d, year);
    return x > last ? parseDay(d, year - 1) : x;
  }).concat(last);
  if (days.some((x, i) => i && x < days[i-1])) throw new Error('Dates out of order');
  return rows.flatMap(row => {
    const label = model(row[0] ?? '');
    if (!feeds[key].names.includes(label) || row.length !== days.length + 2) return [];
    const points = days.flatMap((x, i) => {
      const value = dollars(row[i + 1]);
      return value == null ? [] : [{ x, value }];
    });
    return points.at(-1)?.x === last ? [{ label, points }] : [];
  });
}

export function parseProduct(label: string, html: string, now = Date.now()): ForecastPoint {
  const meta = DomUtils.findOne(e => e.name === 'meta' && e.attribs.name === 'description', parseDocument(html).children);
  const m = meta?.attribs.content?.match(/^(.+?) price today \(([^)]+)\): (?:from )?(\$[\d,.]+) at /);
  const value = m && dollars(m[3]);
  if (!m || model(m[1]) !== label || !value) throw new Error('No matching dated price');
  return { x: dated(m[2], now), value };
}

async function read(url: string) {
  const response = await fetch(url, { cache: 'no-store', signal: AbortSignal.timeout(12000) });
  if (!response.ok) throw new Error('HTTP ' + response.status);
  return response.text();
}

export function mergePrices(...groups: ForecastLine[][]): ForecastLine[] {
  const byName = new Map<string, Map<string, number>>();
  for (const lines of groups) for (const {label, points} of lines) {
    const history = byName.get(label) ?? new Map<string, number>();
    for (const {x, value} of points) history.set(x, value);
    byName.set(label, history);
  }
  return [...byName].map(([label, history]) => ({
    label, points: [...history].sort(([a], [b]) => a.localeCompare(b)).map(([x, value]) => ({x, value})),
  })).sort((a,b) => a.label.localeCompare(b.label));
}

export async function collect(key: Feed) {
  const lines = parseHistory(key, await read(trendUrl(key)));
  const errors: string[] = [];
  for (const label of feeds[key].names) {
    if (lines.some(l => l.label === label)) continue;
    try {
      if (key === 'ram' || key === 'ssd') throw new Error('missing capacity');
      const point = parseProduct(label, await read(productUrl(key, label)));
      lines.push({label, points: [point]});
    } catch (e) {
      errors.push(label + ': ' + (e as Error).message);
    }
  }
  if (!lines.length) throw new Error('No valid prices');
  return {lines, errors};
}

function metadata(key: Feed, lines: ForecastLine[]) {
  const {host, title} = feeds[key];
  const median = key === 'ram' || key === 'ssd';
  const sources = [{label: host, url: trendUrl(key), date: null, quote: null}];
  for (const line of lines) {
    if (line.points.length === 1 && !median)
      sources.push({label: line.label, url: productUrl(key, line.label), date: null, quote: null});
  }
  const result = forecastProblem({
    slug: retailSlug(key), industry: 'PC components', tags: [title], prefix: '$',
    title: title + (median ? ' — US median in-stock prices' : ' — US lowest in-stock prices'),
    note: median ? 'Median US store price for new stock. Available models can change by day.' :
      'Lowest US store prices for new stock. Availability varies by date and retailer.',
    sources,
  });
  if (typeof result === 'string') throw new Error(result);
  return result;
}

export async function refreshComponentPrices(push = Boolean(prodBase())) {
  const saved: string[] = [], errors: string[] = [];
  for (const key of feedKeys) {
    const slug = retailSlug(key);
    try {
      const result = await collect(key);
      errors.push(...result.errors);
      const info = metadata(key, result.lines);
      const [existing] = await db.query<{snapshot: ForecastLine[]}>(
        'SELECT snapshot FROM "IndustryForecast" WHERE slug = $1', [slug]);
      const local = existing?.snapshot ?? [];
      const snapshot = mergePrices(local, result.lines);
      const issue = snapshotProblem(local, snapshot);
      if (issue) throw new Error(issue);
      if (JSON.stringify(mergePrices(local)) !== JSON.stringify(snapshot)) await saveIndustryForecast(info, snapshot);
      const through = result.lines.map(l => l.points.at(-1)!.x).sort()[0];
      saved.push(key + ' ' + result.lines.length + ' through ' + through);
      if (!push) continue;

      const remote = await retailForecastRow(slug);
      const previous = remote?.snapshot ?? [];
      const merged = mergePrices(local, previous, result.lines);
      const problem = snapshotProblem(previous, merged);
      if (problem) throw new Error(problem);
      // Only provision the source metadata once. The snapshot endpoint preserves
      // that metadata and invalidates cached forecasts on subsequent writes.
      if (!remote) await industryForecastRequest(info);
      if (JSON.stringify(mergePrices(previous)) !== JSON.stringify(merged)) {
        await industryForecastRequest({slug, snapshot: merged});
        const readback = await retailForecastRow(slug);
        if (!readback || JSON.stringify(mergePrices(readback.snapshot)) !== JSON.stringify(merged))
          throw new Error('Production readback did not match');
      }
    } catch (error) {
      errors.push(key + ': ' + (error as Error).message.slice(0, 200));
    }
  }
  return { saved, errors, productionVerified: push && errors.length === 0 };
}
