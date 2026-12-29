import { afterEach, describe, expect, it, vi } from 'vitest';
import { publicPage, sharedPage } from './timelineCache';

afterEach(() => {
  vi.unstubAllEnvs();
  vi.unstubAllGlobals();
});

describe('timeline response cache', () => {
  const scope = { signedIn: false, favorites: false, nearby: false, relativeWindow: false };
  it('only shares stable public requests', () => {
    expect(sharedPage(scope)).toBe(true);
    for (const field of Object.keys(scope)) expect(sharedPage({ ...scope, [field]: true })).toBe(false);
  });

  it('falls through on an unavailable sidecar', async () => {
    vi.stubEnv('TIMELINE_CACHE_URL', 'http://cache');
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new Error('offline')));
    const response = await publicPage(['a'], async () => new Response('original'));
    expect(await response.text()).toBe('original');
  });

  it('never stores a response that sets a cookie', async () => {
    vi.stubEnv('TIMELINE_CACHE_URL', 'http://cache');
    const fetcher = vi.fn(async () => new Response(null, { status: 404, headers: { 'x-generation': '12' } }));
    vi.stubGlobal('fetch', fetcher);
    await publicPage(['a'], async () => new Response('private', { headers: { 'set-cookie': 'a=b' } }));
    expect(fetcher).toHaveBeenCalledTimes(1);
  });

  it('retains pagination and Unicode without sharing extra headers', async () => {
    vi.stubEnv('TIMELINE_CACHE_URL', 'http://cache');
    let stored = '';
    const fetcher = vi.fn(async (_url: string, init: RequestInit) => {
      if (init.method === 'PUT') {
        stored = String(init.body);
        return new Response(null, { status: 204 });
      }
      return stored ? new Response(stored) : new Response(null, { status: 404, headers: { 'x-generation': '12' } });
    });
    vi.stubGlobal('fetch', fetcher);
    const load = vi.fn(async () => new Response('["🌎"]', { headers: { 'x-internal': 'private', link: 'next', 'x-range-count': '7' } }));
    const key = ['main', 'UTC', 'en'];
    expect((await publicPage(key, load)).headers.get('X-Timeline-Cache')).toBe('MISS');
    const hit = await publicPage(key, load);
    expect(await hit.text()).toBe('["🌎"]');
    expect(hit.headers.get('link')).toBe('next');
    expect(hit.headers.get('x-range-count')).toBe('7');
    expect(hit.headers.has('x-internal')).toBe(false);
    expect(load).toHaveBeenCalledTimes(1);
    await publicPage(['main', 'UTC', 'fr'], load);
    expect(fetcher.mock.calls[3][0]).not.toBe(fetcher.mock.calls[0][0]);
  });
});
