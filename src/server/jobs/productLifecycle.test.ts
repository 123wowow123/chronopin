import { expect, it, vi } from 'vitest';
import { syncProductLifecycle } from './productLifecycle';

const { query, setUserTags } = vi.hoisted(() => ({ query: vi.fn(), setUserTags: vi.fn() }));
vi.mock('../db', () => ({ query }));
vi.mock('../model/pinTag', () => ({ default: { setUserTags } }));
vi.mock('./pinApi', () => ({ prodBase: () => null }));

it.each([
  { names: ['Product', 'Released'], saved: true, tagged: 0, untagged: 1 },
  { names: ['Product'], saved: true, tagged: 1, untagged: 0 },
  { names: ['Product'], saved: false, tagged: 0, untagged: 0 },
])('counts only saved changes to upcoming product tags ($names, saved $saved)', async ({ names, saved, tagged, untagged }) => {
  query.mockResolvedValueOnce([{ id: 1, out: false }]).mockResolvedValueOnce(names.map((name) => ({ name })));
  setUserTags.mockClear().mockResolvedValueOnce(saved);

  expect(await syncProductLifecycle()).toEqual({ local: { goods: 1, tagged, untagged }, production: null });
  expect(setUserTags.mock.calls).toEqual([[1, ['Product', 'Announced']]]);
});
