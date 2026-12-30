import { afterEach, expect, it, vi } from 'vitest';
import { useDayHash } from './dayHash';
import { _resetNavigationProgressForTesting, finishNavigationProgress, startNavigationProgress } from './navigationProgress';

vi.mock('react', () => ({
  useRef: (current: unknown) => ({ current }),
  useEffect: (effect: () => void) => effect(),
}));

afterEach(() => {
  _resetNavigationProgressForTesting();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it('does not replace a pending View all navigation with the day of the last scroll', () => {
  vi.useFakeTimers();
  const replaceState = vi.fn();
  const onDay = vi.fn();
  const day = '2027-01-06';
  vi.stubGlobal('window', Object.assign(new EventTarget(), {
    location: new URL('https://example.com/?posted=all'),
    history: { replaceState },
  }));
  vi.stubGlobal('document', {
    querySelectorAll: () => [{ dataset: { day }, getBoundingClientRect: () => ({ top: 0 }) }],
  });
  vi.stubGlobal('getComputedStyle', () => ({ scrollMarginTop: '60px' }));
  useDayHash({ ready: () => true, onDay, onJump: vi.fn() });

  window.dispatchEvent(new Event('wheel'));
  window.dispatchEvent(new Event('scroll'));
  vi.advanceTimersByTime(450);
  startNavigationProgress();
  vi.advanceTimersByTime(50);
  expect(replaceState).not.toHaveBeenCalled();
  expect(onDay).not.toHaveBeenCalled();

  // If the reader stays on the timeline, a later scroll still updates the URL.
  finishNavigationProgress();
  window.dispatchEvent(new Event('scroll'));
  vi.advanceTimersByTime(500);
  expect(replaceState).toHaveBeenCalledExactlyOnceWith(null, '', '/?posted=all#2027-01-06');
  expect(onDay).toHaveBeenCalledExactlyOnceWith(day);
});
