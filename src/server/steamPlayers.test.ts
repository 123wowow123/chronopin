import { afterEach, describe, expect, it, vi } from 'vitest';
import { steamAppsProblem } from './model/pinPlayers';
import { isReleased, readPlayerCount } from './steamPlayers';

const answer = (body: unknown, ok = true) => vi.stubGlobal('fetch', vi.fn(async () => ({ ok, json: async () => body })));

afterEach(() => vi.unstubAllGlobals());

describe('readPlayerCount', () => {
  it('reads Valve’s count, zero included', async () => {
    answer({ response: { player_count: 727, result: 1 } });
    expect(await readPlayerCount(4425970)).toBe(727);
    answer({ response: { player_count: 0, result: 1 } });
    expect(await readPlayerCount(4425970)).toBe(0);
  });

  it('is null for an unknown app or a failed read', async () => {
    answer({ response: { result: 42 } });
    expect(await readPlayerCount(1)).toBeNull();
    answer({}, false);
    expect(await readPlayerCount(1)).toBeNull();
  });
});

describe('isReleased', () => {
  const store = (id: number, coming_soon: boolean) => ({ [id]: { success: true, data: { release_date: { coming_soon } } } });

  it('follows the store’s coming-soon flag', async () => {
    answer(store(101, true));
    expect(await isReleased(101)).toBe(false);
    answer(store(102, false));
    expect(await isReleased(102)).toBe(true);
  });

  it('asks again after an unanswered question', async () => {
    answer({}, false);
    expect(await isReleased(103)).toBe(false);
    answer(store(103, false));
    expect(await isReleased(103)).toBe(true);
  });
});

describe('steamAppsProblem', () => {
  it('takes a game and a demo, once each', () => {
    expect(steamAppsProblem({ apps: [{ appId: 3669200, kind: 'game' }, { appId: 4425970, kind: 'demo' }, { appId: 4425970, kind: 'demo' }] })).toEqual([
      { appId: 3669200, kind: 'game' },
      { appId: 4425970, kind: 'demo' },
    ]);
  });

  it('says what is wrong', () => {
    expect(steamAppsProblem({})).toMatch(/list of/);
    expect(steamAppsProblem({ apps: [{ appId: '3669200', kind: 'game' }] })).toMatch(/app id/);
    expect(steamAppsProblem({ apps: [{ appId: 3669200, kind: 'beta' }] })).toMatch(/kind/);
  });
});
