import { describe, expect, it } from 'vitest';
import { candidatesSql, planSteamApps, type StoreApp } from './steamPlayers';

const store: Record<number, StoreApp> = {
  1: { name: 'Guildrun', type: 'game', comingSoon: true, demo: 2 },
  3: { name: 'Apex Legends™', type: 'game', comingSoon: false, demo: 4 },
  5: { name: 'Outriders Worldslayer', type: 'dlc', comingSoon: false, demo: null },
  6: null,
};
const lookup = async (id: number) => store[id] ?? null;
const link = (id: number) => `https://store.steampowered.com/app/${id}/x/`;
const pin = (title: string, merchants: string[] = [], links: string[] = []) => ({ pinId: 10, title, merchants, links });

describe('planSteamApps', () => {
  it('charts an unreleased game with its demo, a released one alone', async () => {
    const soon = await planSteamApps([pin('Guildrun is set to launch', [link(1)])], lookup);
    expect(soon.pins[0].apps.map((a) => [a.appId, a.kind])).toEqual([[1, 'game'], [2, 'demo']]);
    const out = await planSteamApps([pin('Apex Legends launches', [link(3)])], lookup);
    expect(out.pins[0].apps.map((a) => a.appId)).toEqual([3]);
    expect(out.review).toEqual([]);
  });

  it('trusts the Steam button over the title, and says so', async () => {
    const plan = await planSteamApps([pin('A battle royale launches', [link(3)])], lookup);
    expect(plan.pins).toHaveLength(1);
    expect(plan.review[0].why).toMatch(/^kept/);
  });

  it('takes a reference link only when the title names the game', async () => {
    expect((await planSteamApps([pin('Apex Legends season', [], [link(3)])], lookup)).pins).toHaveLength(1);
    const other = await planSteamApps([pin('Another game', [], [link(3)])], lookup);
    expect(other.pins).toEqual([]);
    expect(other.review[0].why).toMatch(/reference/);
  });

  it('leaves out DLC and unlisted apps', async () => {
    const plan = await planSteamApps([pin('Outriders Worldslayer', [link(5), link(6)])], lookup);
    expect(plan.pins).toEqual([]);
    expect(plan.review.map((r) => r.appId)).toEqual([5, 6]);
  });
});

describe('candidatesSql', () => {
  it('narrows to recent pins only when asked', () => {
    expect(candidatesSql(14)).toContain('make_interval(days => 14)');
    expect(candidatesSql()).not.toContain('make_interval');
  });
});
