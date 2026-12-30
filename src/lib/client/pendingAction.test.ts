import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { hasPendingRelatedPinAction, savePendingAction } from './pendingAction';

beforeEach(() => {
  const storage = new Map<string, string>();
  vi.stubGlobal('sessionStorage', {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => storage.set(key, value),
    removeItem: (key: string) => storage.delete(key),
  });
  vi.stubGlobal('window', { location: new URL('https://example.com/pin/10/test') });
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

it.each(['watch', 'like', 'review'] as const)('loads related pins for a pending %s without consuming the action', (kind) => {
  savePendingAction({ kind, id: 20 });
  expect(hasPendingRelatedPinAction(10)).toBe(true);
  expect(sessionStorage.getItem('pendingAction')).not.toBeNull();
  window.location.pathname = '/pin/11/other';
  expect(hasPendingRelatedPinAction(11)).toBe(false);
});

it('keeps the section lazy for the current pin, other actions, and expired clicks', () => {
  vi.useFakeTimers();
  expect(hasPendingRelatedPinAction(10)).toBe(false);
  savePendingAction({ kind: 'watch', id: 10 });
  expect(hasPendingRelatedPinAction(10)).toBe(false);
  savePendingAction({ kind: 'followCompany', id: 20 });
  expect(hasPendingRelatedPinAction(10)).toBe(false);
  savePendingAction({ kind: 'watch', id: 20 });
  vi.advanceTimersByTime(15 * 60_000);
  expect(hasPendingRelatedPinAction(10)).toBe(false);
});
