import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { authHrefHere, loginForPinAction, takeTimelineSpot } from './returnSpot';

beforeEach(() => {
  const location = new URL('https://example.com/?pin=1&posted=all&last_pin_id=1&from_date_time=old');
  const storage = new Map<string, string>();
  vi.stubGlobal('location', location);
  vi.stubGlobal('window', { location, innerHeight: 800 });
  vi.stubGlobal('sessionStorage', {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => storage.set(key, value),
    removeItem: (key: string) => storage.delete(key),
  });
  const cards = [1, 2].map((id) => ({
    id: 'pin-' + id,
    dataset: {},
    closest: () => null,
    getBoundingClientRect: () => ({ top: id * 100, bottom: id * 100 + 400, height: 400 }),
  }));
  vi.stubGlobal('document', {
    querySelectorAll: (selector: string) => {
      if (selector === 'header') return [];
      if (selector.startsWith('#pin-')) return cards.filter((card) => '#' + card.id === selector);
      return cards;
    },
  });
});

afterEach(() => { vi.unstubAllGlobals(); });

function redirect(href: string) {
  return new URL(href, location.href).searchParams.get('redirect');
}

it('restores a selected pin and its offset, preserving filters and removing page cursors', () => {
  expect(redirect(loginForPinAction(2))).toBe('/?pin=2&posted=all');
  expect(takeTimelineSpot(2)).toBe(200);
  expect(takeTimelineSpot(2)).toBeNull();
});

it('still restores the top card when logging in from navigation', () => {
  expect(redirect(authHrefHere())).toBe('/?pin=1&posted=all');
  expect(takeTimelineSpot(1)).toBe(100);
});

it('keeps search and pin pages at their original URLs for card actions', () => {
  for (const path of ['/search?q=apple', '/pin/7/story']) {
    location.href = new URL(path, location.href).href;
    expect(redirect(loginForPinAction(2))).toBe(path);
  }
});
