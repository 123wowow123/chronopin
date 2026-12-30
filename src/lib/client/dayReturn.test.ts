import { afterEach, expect, it, vi } from 'vitest';
import { backToTimeline, leaveTimelineForDay, settleDayTrip } from './dayReturn';
import { takeTimelineSpot } from './returnSpot';

function openDay(withCard = true) {
  const storage = new Map<string, string>();
  vi.stubGlobal('sessionStorage', {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => storage.set(key, value),
    removeItem: (key: string) => storage.delete(key),
  });
  const location = new URL('https://example.com/?posted=all');
  vi.stubGlobal('location', location);
  vi.stubGlobal('window', { location, innerHeight: 900 });
  const card = {
    id: 'pin-22069',
    dataset: {},
    closest: () => null,
    getBoundingClientRect: () => ({ top: -196, bottom: 430, height: 626 }),
  };
  vi.stubGlobal('document', {
    querySelectorAll: (selector: string) => selector === 'header' || !withCard ? [] : [card],
  });
  const day = '/search?q=date%3A2027-01-06';
  leaveTimelineForDay(day);
  location.href = new URL(day, location).href;
  return { back: vi.fn(), push: vi.fn() };
}

afterEach(() => {
  settleDayTrip();
  vi.unstubAllGlobals();
});

it('uses browser history while the timeline is still mounted', () => {
  const router = openDay();
  backToTimeline(router);
  expect(router.back).toHaveBeenCalledOnce();
  expect(router.push).not.toHaveBeenCalled();
});

it('after reload leaves scrolling to the timeline and restores the saved offset once', async () => {
  const router = openDay();
  // A reload keeps session storage but loses the in-memory trip.
  vi.resetModules();
  const reloaded = await import('./dayReturn');
  reloaded.backToTimeline(router);
  expect(router.back).not.toHaveBeenCalled();
  expect(router.push).toHaveBeenCalledExactlyOnceWith('/?posted=all&pin=22069', { scroll: false });
  expect(takeTimelineSpot(22069)).toBe(-196);
  expect(takeTimelineSpot(22069)).toBeNull();
});

it('after reload keeps default scrolling if no card was in view', async () => {
  const router = openDay(false);
  vi.resetModules();
  const reloaded = await import('./dayReturn');
  reloaded.backToTimeline(router);
  expect(router.back).not.toHaveBeenCalled();
  expect(router.push).toHaveBeenCalledExactlyOnceWith('/?posted=all');
});

it('falls back to the timeline when the trip no longer matches', () => {
  const router = openDay();
  location.search = '?q=another';
  backToTimeline(router);
  expect(router.back).not.toHaveBeenCalled();
  expect(router.push).toHaveBeenCalledExactlyOnceWith('/');
});
