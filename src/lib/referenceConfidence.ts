import type { PinJson, PinReferenceJson } from './types';

// A reference counts half as much for every HALF_LIFE_DAYS it is older than
// the pin's newest reference. Measured from the newest reference rather than
// today, so a pin's confidence only changes when its references do.
export const HALF_LIFE_DAYS = 180;

// The home timeline leaves out pins scored below this. Pins with no score at
// all still show.
export const TIMELINE_MIN_CONFIDENCE = 70;

const DAY_MS = 24 * 60 * 60 * 1000;

// How far a pin's own source supports it, read from the date confidence its
// source was rated with. A source with no rating is listed but not scored.
export const SOURCE_CONFIDENCE: Record<string, number> = {
  confirmed: 90,
  scheduled: 75,
  estimated: 50,
  delayed: 40,
  unknown: 25,
  cancelled: 40,
};

// The most a pin can score whatever its references say, by its date confidence:
// an estimated, delayed, unknown or cancelled date is never high confidence, however well
// its references are rated, and falls under TIMELINE_MIN_CONFIDENCE. Mirrored
// in "pinConfidence" (0276).
export const DATE_CONFIDENCE_CAP: Record<string, number> = {
  estimated: 65,
  delayed: 55,
  unknown: 40,
  cancelled: 40,
};

// Below this a pin's score reads as low, and at or above HIGH_CONFIDENCE as
// high: the bars its badge changes colour at (confidenceClass in
// PinConfidence.tsx, whose amber and red both read as low), and LOW_CONFIDENCE
// is the bar a date is flagged "Low confidence" at (LOW_DATE_CONFIDENCE).
export const LOW_CONFIDENCE = 50;
export const HIGH_CONFIDENCE = 75;

// The bands a score falls in, low first, as the confidence: search term takes
// them (confidence:low, beside a source's own confidence:estimated): clicking
// a score badge searches for the pins scored like it. Ordered, so a band's
// place here is also its bucket in SQL (searchClauses).
export const CONFIDENCE_BANDS = [
  { band: 'low', from: 0, to: LOW_CONFIDENCE - 1 },
  { band: 'medium', from: LOW_CONFIDENCE, to: HIGH_CONFIDENCE - 1 },
  { band: 'high', from: HIGH_CONFIDENCE, to: 100 },
] as const;

export type ConfidenceBand = (typeof CONFIDENCE_BANDS)[number]['band'];

// The bars between the bands ([50, 75]), which SQL's width_bucket reads a
// score's band off in one pass.
export const CONFIDENCE_BARS: number[] = CONFIDENCE_BANDS.slice(1).map((band) => band.from);

// Which band a score falls in; undefined for a pin with no score, which no
// band matches.
export function confidenceBand(confidence: number | null | undefined): ConfidenceBand | undefined {
  const score = Number(confidence);
  if (confidence == null || !Number.isFinite(score)) {
    return undefined;
  }
  return (CONFIDENCE_BANDS.find((band) => score <= band.to) ?? CONFIDENCE_BANDS[CONFIDENCE_BANDS.length - 1]).band;
}

export const isConfidenceBand = (value: string): value is ConfidenceBand => CONFIDENCE_BANDS.some((band) => band.band === value);

// A band's range, for the pill's "Show all pins from 50% to 74%" title.
export const confidenceBandRange = (band: ConfidenceBand) => CONFIDENCE_BANDS.find((b) => b.band === band) ?? CONFIDENCE_BANDS[0];

// A reference, or the pin's source standing in as one.
export type Evidence = Omit<PinReferenceJson, 'confidence'> & { confidence?: number; isSource?: boolean; scoreCap?: number };

type Weighable = Pick<Evidence, 'confidence' | 'publishedDate' | 'utcCreatedDateTime' | 'scoreCap'>;

// Everything backing a pin: its source first (dated when the pin was posted),
// then its references. A reference that repeats the source stands in for it.
export function pinEvidence(
  pin: Pick<PinJson, 'sourceUrl' | 'dateConfidence' | 'utcCreatedDateTime' | 'references'>,
): Evidence[] {
  // Every item carries the pin's date-confidence cap, which pinConfidence applies.
  const scoreCap = DATE_CONFIDENCE_CAP[(pin.dateConfidence || '').toLowerCase()];
  const capped = (items: Evidence[]): Evidence[] => (scoreCap === undefined ? items : items.map((item) => ({ ...item, scoreCap })));
  const references: Evidence[] = pin.references || [];
  const sourceUrl = pin.sourceUrl?.trim();
  if (!sourceUrl) {
    return capped(references);
  }
  // A reference that repeats the source is the source, listed first.
  const repeated = references.find((r) => r.url === sourceUrl);
  if (repeated) {
    return capped([{ ...repeated, isSource: true }, ...references.filter((r) => r !== repeated)]);
  }
  const source: Evidence = {
    url: sourceUrl,
    isSource: true,
    confidence: SOURCE_CONFIDENCE[(pin.dateConfidence || '').toLowerCase()],
    utcCreatedDateTime: pin.utcCreatedDateTime,
  };
  return capped([source, ...references]);
}

// When the reference was published, or failing that when it was added.
export function referenceTime(reference: Pick<Weighable, 'publishedDate' | 'utcCreatedDateTime'>): number | undefined {
  const value = reference.publishedDate || reference.utcCreatedDateTime;
  const time = value ? new Date(value).getTime() : NaN;
  return isNaN(time) ? undefined : time;
}

// Each scored reference with its recency weight and its share (0-1) of the
// overall confidence. Undated references weigh as much as the newest.
export function weighReferences<T extends Weighable>(references: T[] | undefined) {
  const scored = (references || []).filter((r) => r.confidence != null && Number.isFinite(Number(r.confidence)));
  const times = scored.map(referenceTime);
  const known = times.filter((t): t is number => t !== undefined);
  const newest = known.length ? Math.max(...known) : 0;
  const weights = times.map((time) => Math.pow(0.5, (time === undefined ? 0 : (newest - time) / DAY_MS) / HALF_LIFE_DAYS));
  const total = weights.reduce((sum, w) => sum + w, 0);
  return scored.map((reference, i) => ({ reference, time: times[i], weight: weights[i], share: weights[i] / total }));
}

// The overall confidence (0-100): the references' confidence averaged,
// weighted toward the most recent. Undefined when no reference has a confidence.
// The SQL function "pinConfidence" (0009) repeats this and pinEvidence for the
// timeline query - change both together.
export function pinConfidence<T extends Weighable>(references: T[] | undefined): number | undefined {
  const weighed = weighReferences(references);
  if (!weighed.length) {
    return undefined;
  }
  const average = Math.round(weighed.reduce((sum, { reference, share }) => sum + Number(reference.confidence) * share, 0));
  const caps = (references || []).map((r) => r.scoreCap).filter((cap): cap is number => cap !== undefined);
  return caps.length ? Math.min(average, ...caps) : average;
}
