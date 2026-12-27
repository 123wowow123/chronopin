// The data behind the parameter chart on AI model pins: the IKP study's public
// calibration.json, read on view with an hour's cache and never stored (the
// PinSeries rule, ../lib/series). It names no release dates, so each model is
// dated by Epoch's ECI file, then OpenRouter's listing, then the pin that
// announced it; a model none of them dates is left off.

import { modelKey } from '@/lib/modelChart';
import { modelRelease } from '@/lib/modelSeries';
import type { ParamChartData, ParamPoint } from '@/lib/paramChart';
import { pinPath } from '@/lib/seo';
import { hasRun, pinFor, wordsOf, type ModelPinIndex } from './modelChart';
import log from './util/log';

const URL_ = 'https://01.me/research/ikp/data/calibration.json';
const TIMEOUT_MS = 20000;
const TTL_MS = 60 * 60 * 1000;
const ERROR_TTL_MS = 5 * 60 * 1000;
const UA = 'ChronoPin/1.0 (https://chronopin.com) parameter chart fetch';

export type SizedModel = Omit<ParamPoint, 'date' | 'thread' | 'pinId' | 'href'>;

type Row = { model?: string; vendor?: string; thinking?: boolean; params_B?: number; estimated_B?: number; pi_lo?: number; pi_hi?: number };
type Calibration = { calibration_points?: Row[]; proprietary_estimates?: Row[] };

// One entry per model: a "-think" run is the same weights, so the plain run's
// figure is used and the thinking one only when there is no other.
export function parseCalibration(body: Calibration): SizedModel[] {
  const out = new Map<string, { thinking: boolean; model: SizedModel }>();
  const rows = [
    ...(body.calibration_points ?? []).map((row) => ({ row, open: true })),
    ...(body.proprietary_estimates ?? []).map((row) => ({ row, open: false })),
  ];
  if (!rows.length) throw new Error('IKP calibration fields changed');
  for (const { row, open } of rows) {
    const name = (row.model ?? '').replace(/-think(ing)?$/, '');
    const params = Number(open ? row.params_B : row.estimated_B);
    const key = modelKey(name);
    if (!key || !(params > 0)) continue;
    const thinking = Boolean(row.thinking);
    const seen = out.get(key);
    if (seen && (thinking || !seen.thinking)) continue;
    const low = !open && Number(row.pi_lo) > 0 ? Number(row.pi_lo) : null;
    const high = !open && Number(row.pi_hi) > 0 ? Number(row.pi_hi) : null;
    out.set(key, { thinking, model: { key, name, organization: row.vendor ?? null, params, low, high, open } });
  }
  return [...out.values()].map((entry) => entry.model);
}

let cache: { expires: number; promise: Promise<SizedModel[] | null> } | null = null;

export function cachedModelSizes(): Promise<SizedModel[] | null> {
  if (cache && cache.expires > Date.now()) return cache.promise;
  const entry = {
    expires: Date.now() + TTL_MS,
    promise: fetch(URL_, { headers: { 'User-Agent': UA, Accept: 'application/json' }, signal: AbortSignal.timeout(TIMEOUT_MS) })
      .then(async (response) => {
        if (!response.ok) throw new Error(`01.me ${response.status}`);
        return parseCalibration((await response.json()) as Calibration);
      })
      .catch((err) => {
        entry.expires = Date.now() + ERROR_TTL_MS;
        log.error('paramChart', (err as Error)?.message);
        return null;
      }),
  };
  cache = entry;
  return entry.promise;
}

// The chart for a model pin. The study lags new releases, so the pin's model is
// often absent: the field is still drawn, with `pinned` null.
export function buildParamChart(
  models: SizedModel[],
  dates: Map<string, string>,
  title: string,
  pins: ModelPinIndex = [],
  currentPinId?: number,
  currentDate?: string,
  // Readable names by key; the study only has ids ("claude-opus-4.6").
  names: Map<string, string> = new Map(),
): ParamChartData {
  // The models the title names; a name that is only part of a longer named one
  // ("gpt 5" in "gpt 5 mini") is not a second model.
  const words = wordsOf(title);
  const named = models.filter((m) => hasRun(words, wordsOf(m.key)));
  const own = named
    .filter((m) => !named.some((o) => o !== m && wordsOf(o.key).length > wordsOf(m.key).length && hasRun(wordsOf(o.key), wordsOf(m.key))))
    .sort((a, b) => b.params - a.params);
  const pinnedKey = own[0]?.key ?? null;
  const ownKeys = new Set(own.map((m) => m.key));
  const line = modelRelease(title)?.line;
  const keys = models.map((m) => wordsOf(m.key));
  const points: ParamPoint[] = [];
  for (const study of models) {
    const m = { ...study, name: names.get(study.key) ?? study.name };
    const mine = ownKeys.has(m.key);
    const pin = m.key !== pinnedKey ? pinFor(pins, m.key, keys) : undefined;
    const date = dates.get(m.key) ?? (mine ? currentDate : pin?.date);
    if (!date) continue;
    const thread = line != null && (mine || (pin != null && modelRelease(pin.title)?.line === line));
    if (m.key === pinnedKey) points.push({ ...m, date, thread, pinId: currentPinId });
    else points.push(pin ? { ...m, date, thread, pinId: pin.id, href: pinPath(pin) } : { ...m, date, thread });
  }
  points.sort((a, b) => (a.date < b.date ? -1 : a.date > b.date ? 1 : 0));
  const pinned = points.some((p) => p.key === pinnedKey) ? pinnedKey : null;
  const also = own.slice(1).map((m) => m.key).filter((key) => points.some((p) => p.key === key));
  return also.length ? { points, pinned, also } : { points, pinned };
}
