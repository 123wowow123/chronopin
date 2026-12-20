// Pure client-safe restaurant menu types and formatters (kept separate from
// src/lib/restaurantMenus.ts, which statically imports the 1.6 MB legacy
// restaurantMenus.json fallback, and src/lib/restaurantReviewRatings.ts, which
// holds the 91 KB verbatim review-quote dictionary).

import { isDrinkCategory } from './menuCategories';

export type RestaurantPhoto = {
  src: string;
  alt: string;
  credit: string;
  sourceUrl: string;
  originalUrl: string;
  checkedAt: string;
};

export type RestaurantReview = {
  score: number;
  count: number;
  provider: string;
  sourceUrl: string;
  checkedAt: string;
};

export type RestaurantSpecial = {
  kind: 'lunch' | 'other';
  title: string;
  description: string;
  schedule?: string;
  conditions?: string[];
  sourceUrl: string;
  validFrom?: string;
  validThrough?: string;
  availability?: {
    windows: { days: number[]; start: string; end: string }[];
    excludedDates?: string[];
    excludesHolidays?: boolean;
    holidayCalendarThrough?: string;
  };
  discounted?: boolean;
  limitedTime?: boolean;
  menuLabel?: string;
  excludedMenuItems?: string[];
};

export type RestaurantMenuProfile = {
  pinSourceUrl: string;
  name: string;
  checkedAt: string;
  menus: RestaurantMenu[];
  specials: RestaurantSpecial[];
  lunchNote?: { text: string; sourceUrl: string };
  review?: RestaurantReview;
  photo?: RestaurantPhoto;
  photos?: RestaurantPhoto[];
  location?: { latitude: number; longitude: number; sourceUrl: string; checkedAt: string };
};

export type RestaurantMenu = {
  label: string;
  url: string;
  currency?: string;
  note?: string;
  coverage?: 'published' | 'sample' | 'link';
  documentUrl?: string;
  pages?: { src: string; width: number; height: number; label?: string }[];
  items: RestaurantMenuItem[];
};

export type RestaurantDishImage = {
  src: string;
  caption: string;
  credit: string;
  sourceUrl: string;
  width?: number;
  height?: number;
};

export type RestaurantDishReview = {
  provider: string;
  title: string;
  sourceUrl: string;
  quote: string;
  publishedDate: string | null;
  checkedAt: string;
  inferredRating?: number | null;
};

export type RestaurantMenuItem = {
  name: string;
  category?: string;
  iconic?: boolean;
  price?: number;
  priceLabel?: string;
  note?: string;
  image?: RestaurantDishImage;
  images?: RestaurantDishImage[];
  reviews?: RestaurantDishReview[];
};

export function restaurantMenuCategories(items: { category?: string }[]): string[] {
  const categories = [...new Set(items.map((item) => item.category || 'Menu'))];
  const food = categories.filter((category) => !isDrinkCategory(category));
  const drinks = categories.filter(isDrinkCategory);
  const firstFood = food.findIndex((category) => /^food\b/i.test(category));
  if (firstFood > 0) food.unshift(...food.splice(firstFood, 1));
  return [...food, ...drinks];
}

export function restaurantMenuAmount(value: number, currency = 'USD'): string {
  return new Intl.NumberFormat('en-US', {
    style: 'currency',
    currency,
    minimumFractionDigits: Number.isInteger(value) ? 0 : undefined,
  }).format(value);
}

export function restaurantSourceKey(value: string): string {
  try {
    const url = new URL(value);
    return `${url.hostname.replace(/^www\./, '')}${url.pathname.replace(/\/$/, '')}${url.search}${url.hash}`;
  } catch {
    return value;
  }
}

export function restaurantMenuState(profile: RestaurantMenuProfile, today: string) {
  const age = (Date.parse(`${today}T00:00:00Z`) - Date.parse(`${profile.checkedAt}T00:00:00Z`)) / 86_400_000;
  const rescrapeCandidate = !Number.isFinite(age) || age < 0 || age > 30;
  return {
    rescrapeCandidate,
    specials: profile.specials.filter(
      (special) =>
        (!special.validFrom || special.validFrom <= today) &&
        (!special.validThrough || special.validThrough >= today),
    ),
  };
}

export function restaurantDishImages(item: Pick<RestaurantMenuItem, 'image' | 'images'>): RestaurantDishImage[] {
  return [
    ...new Map(
      [...(item.image ? [item.image] : []), ...(item.images ?? [])].map((image) => [image.src, image]),
    ).values(),
  ];
}

// A menu item note can carry a saved snapshot such as "★ 5.0 average of 5 Yelp
// reviews that mention it (read December 12, 2026)".
const NOTE_RATING = /★\s*(\d(?:\.\d)?)\s+average of (\d+) ([A-Za-z]+) reviews? that mention(?:s)? it(?: \(read ([^)]+)\))?\.?/;
export type MenuNoteRating = { rating: number; count: number; provider: string; readDate?: string };
export function menuNoteRating(note: string | undefined): { rating: MenuNoteRating | null; text: string } {
  const match = note ? NOTE_RATING.exec(note) : null;
  if (!note || !match) return { rating: null, text: note ?? '' };
  const rating = Number(match[1]);
  if (!(rating >= 0 && rating <= 5)) return { rating: null, text: note };
  return {
    rating: { rating, count: Number(match[2]), provider: match[3], readDate: match[4] },
    text: note.replace(match[0], '').replace(/\s{2,}/g, ' ').trim(),
  };
}
