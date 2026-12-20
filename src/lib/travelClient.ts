// Pure client-safe types, formatting, and sorting helpers for the Travel &
// Resorts guide (kept separate from the 138 KB server resort dictionaries in
// src/lib/travel.ts so client bundles stay lean).

import { distanceKm, type Place } from './distance';
import type { PinHotelJson } from './pinHotel';
import type { PinJson } from './types';

export const MIN_INDEXED_RESORTS = 8;
export const RESORTS_SHELF_SIZE = 24;

export type MonthStatus = 'prime' | 'good' | 'fair' | 'avoid';

export type MonthWeather = {
  month: number; // 1 - 12
  label: string; // 'Jan', 'Feb', etc.
  status: MonthStatus;
  tempC: number;
  rainfall: 'Low' | 'Moderate' | 'High';
  highlight?: string;
};

export type BestTimeToGo = {
  recommendedMonths: number[]; // 1 - 12
  bestSeason: string;
  peakSeason: string;
  shoulderSeason: string;
  lowSeason: string;
  tempRange: string;
  weatherSummary: string;
  whyGo: string;
  climateZone: string;
  months: MonthWeather[];
};

export type PricePerNight = {
  amount: number;
  maxAmount?: number;
  currency: string;
  formatted: string;
  isRange?: boolean;
};

export type ActivityCategory =
  | 'Culture'
  | 'Wellness'
  | 'Adventure'
  | 'Water'
  | 'Nature'
  | 'Dining'
  | 'Snow'
  | 'Kids';

export type ResortActivity = {
  title: string;
  category: ActivityCategory;
  season?: string;
  description: string;
  kidsFriendly?: boolean;
};

export type TravelResortPin = PinJson & {
  hotel: PinHotelJson;
  rubricScore: number;
  acclaimLabel?: string;
  destination: string;
  bestTimeToGo: BestTimeToGo;
  pricePerNight?: PricePerNight;
  topActivities?: ResortActivity[];
};

export type TravelShelf = {
  id: string;
  name: string;
  label: string;
  tagline: string;
  pins: TravelResortPin[];
};

export const MONTH_NAMES = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'] as const;

export const TRAVEL_SEASONS = [
  { id: 'all', label: 'All Year', months: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] },
  { id: 'spring', label: 'Spring (Mar – May)', months: [3, 4, 5] },
  { id: 'summer', label: 'Summer (Jun – Aug)', months: [6, 7, 8] },
  { id: 'autumn', label: 'Autumn (Sep – Nov)', months: [9, 10, 11] },
  { id: 'winter', label: 'Winter (Dec – Feb)', months: [12, 1, 2] },
] as const;

export function formatMonthRange(months: number[], intl?: string, yearRound = 'Year-round'): string {
  if (!months.length) return yearRound;
  const names: readonly string[] = intl
    ? MONTH_NAMES.map((_, i) => new Intl.DateTimeFormat(intl, { month: 'short', timeZone: 'UTC' }).format(Date.UTC(2024, i, 1)))
    : MONTH_NAMES;
  const sorted = [...new Set(months)].sort((a, b) => a - b);
  if (sorted.length === 1) return names[sorted[0] - 1];

  const groups: number[][] = [];
  let cur: number[] = [sorted[0]];
  for (let i = 1; i < sorted.length; i++) {
    if (sorted[i] === sorted[i - 1] + 1) {
      cur.push(sorted[i]);
    } else {
      groups.push(cur);
      cur = [sorted[i]];
    }
  }
  groups.push(cur);

  return groups
    .map((g) => (g.length > 1 ? `${names[g[0] - 1]} – ${names[g[g.length - 1] - 1]}` : names[g[0] - 1]))
    .join(' & ');
}

export function formatPricePerNight(
  minOrAmount?: number | null,
  maxAmount?: number | null,
  currency: string = 'USD',
): PricePerNight | undefined {
  if (minOrAmount == null || !Number.isFinite(minOrAmount) || minOrAmount <= 0) return undefined;
  const symbol = currency === 'EUR' ? '€' : currency === 'GBP' ? '£' : currency === 'JPY' ? '¥' : '$';

  if (typeof maxAmount === 'number' && Number.isFinite(maxAmount) && maxAmount > minOrAmount) {
    return {
      amount: minOrAmount,
      maxAmount,
      currency,
      formatted: `${symbol}${minOrAmount.toLocaleString()} – ${symbol}${maxAmount.toLocaleString()}`,
      isRange: true,
    };
  }

  return {
    amount: minOrAmount,
    currency,
    formatted: `${symbol}${minOrAmount.toLocaleString()}`,
    isRange: false,
  };
}

// Client-safe fallback when `resort.pricePerNight` was not precomputed on the server.
export function fallbackPricePerNight(
  pinPrice?: number | null,
  pinCurrency?: string | null,
  pinMaxPrice?: number | null,
): PricePerNight | undefined {
  const isNightlyPrice = typeof pinPrice === 'number' && pinPrice > 0 && pinPrice <= 10000;
  const min = isNightlyPrice ? pinPrice : undefined;
  const max = typeof pinMaxPrice === 'number' && pinMaxPrice > 0 && pinMaxPrice <= 25000 ? pinMaxPrice : undefined;
  const currency = pinCurrency ?? 'USD';
  return min !== undefined ? formatPricePerNight(min, max, currency) : undefined;
}

export type TravelSort =
  | 'rating-desc'
  | 'rating-asc'
  | 'price-asc'
  | 'price-desc'
  | 'distance-asc'
  | 'distance-desc'
  | 'score';

export function getResortEffectiveNightlyRate(resort: TravelResortPin): number {
  return (
    resort.pricePerNight?.amount ??
    fallbackPricePerNight(
      resort.priceLowerBound ?? resort.price,
      resort.priceCurrency,
      resort.priceUpperBound,
    )?.amount ??
    999999
  );
}

export function sortTravelResorts(
  resorts: TravelResortPin[],
  sortOrder: TravelSort = 'rating-desc',
  activeSeasonMonths?: readonly number[] | null,
  origin?: Place,
): TravelResortPin[] {
  return [...resorts].sort((a, b) => {
    if (activeSeasonMonths && activeSeasonMonths.length > 0) {
      const aPrime = a.bestTimeToGo.recommendedMonths.some((m) => activeSeasonMonths.includes(m)) ? 1 : 0;
      const bPrime = b.bestTimeToGo.recommendedMonths.some((m) => activeSeasonMonths.includes(m)) ? 1 : 0;
      if (aPrime !== bPrime) return bPrime - aPrime;
    }

    if (sortOrder === 'distance-asc' || sortOrder === 'distance-desc') {
      const valid = (p: TravelResortPin) =>
        p.latitude !== null &&
        p.longitude !== null &&
        typeof p.latitude === 'number' &&
        typeof p.longitude === 'number' &&
        Number.isFinite(p.latitude) &&
        Number.isFinite(p.longitude);
      const hasA = Boolean(origin && valid(a));
      const hasB = Boolean(origin && valid(b));
      if (hasA !== hasB) return hasA ? -1 : 1;
      if (hasA && hasB) {
        const distA = distanceKm(origin!, { latitude: a.latitude!, longitude: a.longitude! });
        const distB = distanceKm(origin!, { latitude: b.latitude!, longitude: b.longitude! });
        if (distA !== distB) return sortOrder === 'distance-asc' ? distA - distB : distB - distA;
      }
      if (b.rubricScore !== a.rubricScore) return b.rubricScore - a.rubricScore;
      return (a.productName ?? a.title).localeCompare(b.productName ?? b.title);
    }

    const aPrice = getResortEffectiveNightlyRate(a);
    const bPrice = getResortEffectiveNightlyRate(b);

    if (sortOrder === 'price-asc') {
      if (aPrice !== bPrice) return aPrice - bPrice;
      if (b.rubricScore !== a.rubricScore) return b.rubricScore - a.rubricScore;
      return (a.productName ?? a.title).localeCompare(b.productName ?? b.title);
    }

    if (sortOrder === 'price-desc') {
      if (aPrice !== bPrice) return bPrice - aPrice;
      if (b.rubricScore !== a.rubricScore) return b.rubricScore - a.rubricScore;
      return (a.productName ?? a.title).localeCompare(b.productName ?? b.title);
    }

    if (sortOrder === 'rating-asc') {
      if (a.rubricScore !== b.rubricScore) return a.rubricScore - b.rubricScore;
      if (aPrice !== bPrice) return aPrice - bPrice;
      return (a.productName ?? a.title).localeCompare(b.productName ?? b.title);
    }

    if (b.rubricScore !== a.rubricScore) return b.rubricScore - a.rubricScore;
    if (aPrice !== bPrice) return aPrice - bPrice;
    return (a.productName ?? a.title).localeCompare(b.productName ?? b.title);
  });
}
