// How far a pin's start has slipped: from the day the event was first
// promised for (Pin.originalStartDate) to where its start stands now. Both are
// read as UTC days, as all-day pins are stored; a timed pin's few hours either
// way do not matter to a delay counted in months.

import { compareDayKeys, dayKeyIn, dayKeyParts, daysBetween } from './format';
import { INTL_LOCALES, type Locale } from './i18n/config';
import type { PinChange } from './pinUpdates';
import type { PinJson } from './types';

export type PinDelay = {
  // The day first promised, and the day the start stands at now.
  from: string;
  to: string;
  days: number;
  // "3 weeks", "8 months", "2.5 years".
  label: string;
  // The delay: bound its badge searches for, "at least this late"
  // (">=8months"): the label's unit, rounded down so the pin itself stays in
  // the results (the label rounds weeks and half years to the nearest).
  search: string;
};

// A whole number of the unit, or years to the half: "1 year", "2.5 years";
// "2,5 años" and "2.5年" in other languages.
function span(count: number, unit: 'day' | 'week' | 'month' | 'year', locale: Locale): string {
  if (locale === 'en') return `${count} ${count === 1 ? unit : `${unit}s`}`;
  return new Intl.NumberFormat(INTL_LOCALES[locale], { style: 'unit', unit, unitDisplay: 'long', maximumFractionDigits: 1 }).format(count);
}

export function delayLabel(fromKey: string, toKey: string, locale: Locale = 'en'): string {
  const days = daysBetween(fromKey, toKey);
  if (days < 14) {
    return span(days, 'day', locale);
  }
  const [fy, fm] = dayKeyParts(fromKey);
  const [ty, tm] = dayKeyParts(toKey);
  const months = (ty - fy) * 12 + (tm - fm);
  if (months < 2) {
    return span(Math.round(days / 7), 'week', locale);
  }
  if (months < 18) {
    return span(months, 'month', locale);
  }
  return span(Math.round(months / 6) / 2, 'year', locale);
}

// The search bound for a delay, in the unit its label uses and the way the
// delay: term reads it (searchQuery.ts delayBounds).
export function delaySearch(fromKey: string, toKey: string): string {
  const days = daysBetween(fromKey, toKey);
  const [fy, fm] = dayKeyParts(fromKey);
  const [ty, tm] = dayKeyParts(toKey);
  const months = (ty - fy) * 12 + (tm - fm);
  const bound = (count: number, unit: string) => `>=${count}${unit}${count === 1 ? '' : 's'}`;
  if (days < 14) return bound(days, 'day');
  if (months < 2) return bound(Math.floor(days / 7), 'week');
  if (months < 18) return bound(months, 'month');
  return bound(Math.floor(months / 6) / 2, 'year');
}

// Null when the pin has no original date, or its start is not after it (a
// pin brought forward, or one whose delay was since made up), and for a
// cancelled pin, which is not late for anything.
export function pinDelay(pin: Pick<PinJson, 'originalStartDate' | 'utcStartDateTime' | 'dateConfidence'>, locale: Locale = 'en'): PinDelay | null {
  if (!pin.originalStartDate || !pin.utcStartDateTime || pin.dateConfidence === 'cancelled') {
    return null;
  }
  const now = dayKeyIn(pin.utcStartDateTime, 'UTC');
  if (compareDayKeys(pin.originalStartDate, now) >= 0) {
    return null;
  }
  return { from: pin.originalStartDate, to: now, days: daysBetween(pin.originalStartDate, now), label: delayLabel(pin.originalStartDate, now, locale), search: delaySearch(pin.originalStartDate, now) };
}

// The dates a delayed pin has left behind, oldest first: the day first
// promised, then each later start the update log (PinUpdate) shows being pushed
// back again. The countdown bar breaks at each. A start that was only ever
// brought forward is not a slip, and one before the first promise or from the
// current start on is not part of this delay.
export function missedDates(pin: Pick<PinJson, 'originalStartDate' | 'utcStartDateTime'>, updates: { changes: PinChange[] }[]): string[] {
  const delay = pinDelay(pin);
  if (!delay) {
    return [];
  }
  const pushed = updates
    .flatMap((u) => u.changes)
    .filter((c) => c.field === 'start' && c.before && c.after && Date.parse(c.after) > Date.parse(c.before))
    .map((c) => dayKeyIn(c.before!, 'UTC'))
    .filter((day) => compareDayKeys(day, delay.from) > 0 && compareDayKeys(day, delay.to) < 0);
  return [delay.from, ...[...new Set(pushed)].sort(compareDayKeys)];
}

const DELAY_REASONING_MAX = 2000;

// Why a pin body's delay fields cannot be saved, checked before the write as
// the references' are.
export function delayProblem(pin: Record<string, unknown>): string | undefined {
  const { originalStartDate: from, delayReasoning: why } = pin;
  if (from != null && from !== '' && (typeof from !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(from) || Number.isNaN(Date.parse(from)))) {
    return 'originalStartDate must be YYYY-MM-DD.';
  }
  if (why != null && (typeof why !== 'string' || why.length > DELAY_REASONING_MAX)) {
    return `delayReasoning must be at most ${DELAY_REASONING_MAX} characters.`;
  }
  return undefined;
}
