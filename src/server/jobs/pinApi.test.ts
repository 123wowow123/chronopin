import { afterEach, describe, expect, it, vi } from 'vitest';
import * as db from '../db';
import { localForecastCopy, prodForecastCandidates, saveProdForecast, sponsoredTranslationRequest, apiBase, prodBase, pushEventInfo, pushModelPerf, pushSentiment, scrapeUrl, updatePin } from './pinApi';
import { sentimentHash } from '../model/pinSentiment';
import { productionWrite } from './productionWrites';

vi.mock('../db', () => ({ query: vi.fn() }));
vi.mock('./curators', () => ({ curatorId: async () => 7, isCurator: (h: string | null | undefined) => h === '@TechDesk' }));
vi.mock('../auth', () => ({ signToken: async () => 'local-token' }));
vi.mock('./productionWrites', () => ({ productionWrite: vi.fn(async (write: () => Promise<unknown>) => write()) }));

const env = { ...process.env };
afterEach(() => {
  process.env = { ...env };
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

describe('writing to production', () => {
  it('stays local unless JOBS_PROD_BASE is set', async () => {
    delete process.env.JOBS_PROD_BASE;
    expect(prodBase()).toBeNull();
    expect(await pushEventInfo(1, { fields: {}, source: 'claude' })).toBe(false);
  });

  it('pushes event info to the prod pin with the same sourceUrl, not the same id', async () => {
    process.env.JOBS_PROD_BASE = 'https://prod.example';
    process.env.JOBS_PROD_SESSION_SECRET = 'prod-secret';
    vi.mocked(db.query).mockImplementation(async (sql: string) => (sql.includes('"sourceUrl"') ? [{ sourceUrl: 'https://event.example/a' }] : [{ id: 1 }]) as never);
    const urls: string[] = [];
    vi.stubGlobal('fetch', async (url: string, init: any) => {
      urls.push(`${init.method} ${url}`);
      const body = url.includes('/api/admin/db/Pin') ? { rows: [{ id: 9 }] } : { id: 9, title: 'T', user: { userName: '@TechDesk' } };
      return new Response(JSON.stringify(body), { status: 200 });
    });

    expect(await pushEventInfo(5, { fields: { performers: [], lowPrice: 10 }, source: 'claude' })).toBe(true);
    expect(urls).toContain('PUT https://prod.example/api/pins/9/event-info');
    expect(urls.some((u) => u.includes('/api/pins/5'))).toBe(false);
  });

  it('resends prod\'s saved row, not blanks, when the pages stated nothing', async () => {
    process.env.JOBS_PROD_BASE = 'https://prod.example';
    process.env.JOBS_PROD_SESSION_SECRET = 'prod-secret';
    vi.mocked(db.query).mockImplementation(async (sql: string) => (sql.includes('"sourceUrl"') ? [{ sourceUrl: 'https://event.example/a' }] : [{ id: 1 }]) as never);
    const puts: any[] = [];
    vi.stubGlobal('fetch', async (url: string, init: any) => {
      if (init.method === 'PUT') puts.push(JSON.parse(init.body));
      const body = url.includes('/api/admin/db/Pin') ? { rows: [{ id: 9 }] } : url.endsWith('/event-info') ? { ticketUrl: 'https://tickets.example', source: 'claude' } : { id: 9, title: 'T', user: { userName: '@TechDesk' } };
      return new Response(JSON.stringify(body), { status: 200 });
    });
    expect(await pushEventInfo(5, { fields: { performers: [] }, source: 'claude' })).toBe(true);
    expect(puts[0]).toMatchObject({ ticketUrl: 'https://tickets.example', source: 'claude' });
    expect(puts[0].checkedAt).toBeTruthy();
  });

  it('needs the prod secret alongside the address', () => {
    process.env.JOBS_PROD_BASE = 'https://prod.example/';
    delete process.env.JOBS_PROD_SESSION_SECRET;
    expect(() => prodBase()).toThrow(/JOBS_PROD_SESSION_SECRET/);
  });

  it('pushes a score to prod as the pin author, only when the text there is what was scored', async () => {
    process.env.JOBS_PROD_BASE = 'https://prod.example/';
    process.env.JOBS_PROD_SESSION_SECRET = 'prod-secret';
    const calls: { method: string; url: string; auth?: string; body?: any }[] = [];
    vi.stubGlobal('fetch', async (url: string, init: any) => {
      calls.push({ method: init.method, url, auth: init.headers.Authorization, body: init.body && JSON.parse(init.body) });
      const body = url.includes('/api/admin/db/Pin') ? { rows: [{ id: 9 }] } : init.method === 'GET' ? { id: 9, title: 'T', description: 'D', user: { userName: '@TechDesk' }, references: [], media: [] } : { saved: 1, refused: [] };
      return new Response(JSON.stringify(body), { status: 200 });
    });

    vi.mocked(db.query).mockResolvedValue([{ id: 1, sourceUrl: 'https://event.example/a' }] as never);

    expect(await pushSentiment(5, 0.4, 'Widget', { title: 'T', description: 'D' })).toBe(true);
    const put = calls.find((c) => c.method === 'PUT')!;
    expect(put.url).toBe('https://prod.example/api/pins/sentiments');
    expect(put.auth).toMatch(/^Bearer ey/);
    expect(put.auth).not.toContain('local-token');
    expect(put.body).toEqual([{ id: 9, sentiment: 0.4, product: 'Widget', textHash: sentimentHash({ title: 'T', description: 'D' }) }]);
    expect(productionWrite).toHaveBeenCalledTimes(1);

    calls.length = 0;
    expect(await pushSentiment(5, 0.4, undefined, { title: 'T', description: 'changed' })).toBe(false);
    expect(calls.some((c) => c.method === 'PUT')).toBe(false);
  });

  it('sends an explicitly empty product and honors a server-side text-change refusal', async () => {
    process.env.JOBS_PROD_BASE = 'https://prod.example';
    process.env.JOBS_PROD_SESSION_SECRET = 'prod-secret';
    vi.mocked(db.query).mockResolvedValue([{ id: 1, sourceUrl: 'https://event.example/a' }] as never);
    const fetch = vi.fn(async (url: string, init: any) => new Response(JSON.stringify(url.includes('/api/admin/db/Pin') ? { rows: [{ id: 9 }] } : init.method === 'GET'
      ? { id: 9, title: 'T', description: 'D', user: { userName: '@TechDesk' } }
      : { saved: 0, refused: [{ id: 5, reason: 'text changed' }] })));
    vi.stubGlobal('fetch', fetch);
    expect(await pushSentiment(5, 0, '', { title: 'T', description: 'D' })).toBe(false);
    expect(JSON.parse(fetch.mock.calls[2][1].body)[0].product).toBe('');
    expect(fetch).toHaveBeenCalledTimes(3);
  });

  it('uses admin fallback for non-curator sentiment while retaining hash checks', async () => {
    process.env.JOBS_PROD_BASE = 'https://prod.example';
    process.env.JOBS_PROD_SESSION_SECRET = 'prod-secret';
    vi.mocked(db.query).mockResolvedValue([{ id: 1, sourceUrl: 'https://event.example/a' }] as never);
    const fetcher = vi.fn(async (url: string, init: any) => new Response(JSON.stringify(url.includes('/api/admin/db/Pin') ? { rows: [{ id: 9 }] } : init.method === 'GET'
      ? { id: 9, title: 'T', description: 'D', user: { id: 99, userName: '@Owner' } }
      : { saved: 1, refused: [] })));
    vi.stubGlobal('fetch', fetcher);
    expect(await pushSentiment(5, 0, '', { title: 'T', description: 'D' })).toBe(true);
    expect(fetcher.mock.calls[2][1].headers.Authorization).toMatch(/^Bearer ey/);
    expect(JSON.parse(fetcher.mock.calls[2][1].body)[0].textHash).toBe(sentimentHash({ title: 'T', description: 'D' }));
    expect(productionWrite).toHaveBeenCalledOnce();
  });

  it('reads and scrapes on this machine even when writing to prod', () => {
    process.env.JOBS_PROD_BASE = 'https://prod.example';
    expect(apiBase()).toMatch(/127\.0\.0\.1|localhost|JOBS_API_BASE/);
  });

  it('does not pace local scrapes or require the production secret for them', async () => {
    process.env.JOBS_PROD_BASE = 'https://prod.example';
    delete process.env.JOBS_PROD_SESSION_SECRET;
    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}')));
    await scrapeUrl('https://source.example', '@TechDesk');
    expect(fetch).toHaveBeenCalledWith(`${apiBase()}/api/scrape`, expect.objectContaining({ method: 'POST' }));
    expect(productionWrite).not.toHaveBeenCalled();
  });
});


describe('sponsored translation job API', () => {
  it('reads and writes the production ad API as admin, serializing writes', async () => {
    process.env.JOBS_PROD_BASE = 'https://prod.example';
    process.env.JOBS_PROD_SESSION_SECRET = 'prod-secret';
    vi.mocked(db.query).mockResolvedValue([{ id: 1 }]);
    const fetcher = vi.fn(async (_url: string, _init: any) => new Response(JSON.stringify({ saved: 1 }), { status: 200 }));
    vi.stubGlobal('fetch', fetcher);
    await sponsoredTranslationRequest('GET', '/api/admin/sponsored-ads/translations?after=0&limit=25');
    await sponsoredTranslationRequest('POST', '/api/admin/sponsored-ads/2/translations', { sourceHash: 'h', translations: {} });
    expect(fetcher.mock.calls[0][0]).toBe('https://prod.example/api/admin/sponsored-ads/translations?after=0&limit=25');
    expect(fetcher.mock.calls[1][1].headers.Authorization).toMatch(/^Bearer ey/);
    expect(productionWrite).toHaveBeenCalledOnce();
  });
  it('rejects unrelated admin endpoints and a missing admin account', async () => {
    await expect(sponsoredTranslationRequest('POST', '/api/admin/db/User', {})).rejects.toThrow(/Not a sponsored/);
    vi.mocked(db.query).mockResolvedValue([]);
    await expect(sponsoredTranslationRequest('GET', '/api/admin/sponsored-ads/translations')).rejects.toThrow(/No admin/);
  });
});


describe('routine maintenance across authors', () => {
  it('repairs a non-curator pin through admin, preserves its other fields and reads it back', async () => {
    delete process.env.JOBS_PROD_BASE;
    vi.mocked(db.query).mockResolvedValue([{ id: 1 }]);
    let pin = { id: 5, title: 'Hotel', company: 'Wrong company', user: { id: 99, userName: '@Owner' }, media: [{ originalUrl: 'https://images.example/hotel.jpg' }], references: [{ url: 'https://hotel.example' }] };
    const fetcher = vi.fn(async (_url: string, init: any) => {
      if (init.method === 'PUT') pin = { ...pin, ...JSON.parse(init.body) };
      return new Response(JSON.stringify(pin));
    });
    vi.stubGlobal('fetch', fetcher);
    const saved = await updatePin(5, { company: null, companyId: null });
    expect(saved.company).toBeNull();
    expect(saved.user?.id).toBe(99);
    expect(saved.media).toEqual([{ originalUrl: 'https://images.example/hotel.jpg' }]);
    expect(saved.references).toEqual([{ url: 'https://hotel.example' }]);
    expect(fetcher.mock.calls.map(call => call[1].method)).toEqual(['GET', 'PUT', 'GET']);
    expect(fetcher.mock.calls[1][1].headers.Authorization).toBe('Bearer local-token');
    expect(db.query).toHaveBeenCalledWith(expect.stringContaining('admin'));
  });

  it('does not silently accept an author change in the readback', async () => {
    delete process.env.JOBS_PROD_BASE;
    vi.mocked(db.query).mockResolvedValue([{ id: 1 }]);
    let reads = 0;
    vi.stubGlobal('fetch', vi.fn(async (_url: string, init: any) => {
      if (init.method === 'GET') reads++;
      return new Response(JSON.stringify({ id: 5, title: 'Hotel', user: { id: reads > 1 ? 1 : 99, userName: '@Owner' } }));
    }));
    await expect(updatePin(5, { company: null })).rejects.toThrow(/author changed/);
  });
});

describe('model enrichment production replay', () => {
  it('matches a non-curator pin by sourceUrl, preserves its author and verifies graphs', async () => {
    process.env.JOBS_PROD_BASE = 'https://prod.example';
    process.env.JOBS_PROD_SESSION_SECRET = 'prod-secret';
    vi.mocked(db.query).mockResolvedValueOnce([{ sourceUrl: 'https://maker.example/carbon' }]).mockResolvedValueOnce([{ id: 1 }]);
    const body = { charts: [{ title: 'Benchmark', unit: '%', bars: [{ label: 'Old', value: 50 }, { label: 'New', value: 60 }] }], tables: [] };
    const calls: { method: string; url: string }[] = [];
    vi.stubGlobal('fetch', async (url: string, init: any) => {
      calls.push({ method: init.method, url });
      const result = url.includes('/api/admin/db/Pin?') ? { rows: [{ id: 900 }] }
        : url.endsWith('/performance') ? { ...body, checkedAt: '2026-10-28' }
          : { id: 900, title: 'Carbon', user: { id: 55, userName: '@Owner' } };
      return new Response(JSON.stringify(result));
    });
    expect(await pushModelPerf(10, 'performance', body)).toBe(true);
    expect(calls.filter(c => c.method === 'PUT')).toEqual([{ method: 'PUT', url: 'https://prod.example/api/pins/900/performance' }]);
    expect(calls.some(c => c.url.includes('/api/pins/10/'))).toBe(false);
    expect(calls.filter(c => c.url.endsWith('/performance') && c.method === 'GET')).toHaveLength(2);
  });

  it('refuses ambiguous identity without writing and detects a failed saved readback', async () => {
    process.env.JOBS_PROD_BASE = 'https://prod.example';
    process.env.JOBS_PROD_SESSION_SECRET = 'prod-secret';
    vi.mocked(db.query).mockImplementation(async (sql) => String(sql).includes('sourceUrl') ? [{ sourceUrl: 'https://maker.example/carbon' }] as never : [{ id: 1 }] as never);
    const fetcher = vi.fn(async (_url: string, _init: any) => new Response(JSON.stringify({ rows: [{ id: 900 }, { id: 901 }] })));
    vi.stubGlobal('fetch', fetcher);
    await expect(pushModelPerf(10, 'performance', { charts: [], tables: [] })).rejects.toThrow(/ambiguous/);
    expect(fetcher.mock.calls.every(([, init]) => init.method === 'GET')).toBe(true);
    fetcher.mockImplementation(async (url: string) => new Response(JSON.stringify(url.includes('/api/admin/db/Pin?') ? { rows: [{ id: 900 }] } : url.endsWith('/performance') ? { charts: [], tables: [] } : { user: { userName: '@Owner' } })));
    await expect(pushModelPerf(10, 'performance', { charts: [{ title: 'Missing graph' }], tables: [] })).rejects.toThrow(/readback verification failed/);
  });
});

it('keeps production-only benchmark charts when replaying a table-only edit', async () => {
  process.env.JOBS_PROD_BASE = 'https://prod.example';
  process.env.JOBS_PROD_SESSION_SECRET = 'prod-secret';
  vi.mocked(db.query).mockResolvedValueOnce([{ sourceUrl: 'https://maker.example/model' }]).mockResolvedValueOnce([{ id: 1 }]);
  const chart = { title: 'Production benchmark', bars: [{ label: 'Model', value: 60 }] };
  let saved: any = { charts: [chart], tables: [] };
  vi.stubGlobal('fetch', async (url: string, init: any) => {
    if (init.method === 'PUT') saved = JSON.parse(init.body);
    return new Response(JSON.stringify(url.includes('/api/admin/db/Pin?') ? { rows: [{ id: 900 }] } : url.endsWith('/performance') ? saved : { user: { userName: '@Owner' } }));
  });
  const tables = [{ title: 'New specs' }];
  expect(await pushModelPerf(10, 'performance', { tables })).toBe(true);
  expect(saved).toEqual({ charts: [chart], tables });
});

describe('Chronopin predictions on production', () => {
  const useProd = () => {
    process.env.JOBS_PROD_BASE = 'https://prod.example';
    process.env.JOBS_PROD_SESSION_SECRET = 'prod-secret';
    vi.mocked(db.query).mockResolvedValue([{ id: 1 }]);
  };
  const forecast = { outcome: 'No', probability: 2, marketProbability: 5, reasoning: 'Why', evidence: [{ pinId: 9, note: 'Earlier talks' }], outcomes: [] };
  const market = { id: 5, title: 'Market', sourceUrl: 'https://polymarket.com/event/a' };

  it('lists production pins with no call first, then stale ones, soonest first', async () => {
    useProd();
    const now = Date.parse('2026-11-28T00:00:00Z');
    const pin = (id: number, day: string) => ({ id, title: `Pin ${id}`, description: null, utcStartDateTime: `${day}T00:00:00.000Z`, sourceUrl: 'https://polymarket.com/event/a' });
    const urls: string[] = [];
    vi.stubGlobal('fetch', async (url: string, init: any) => {
      expect(init.method).toBe('GET');
      urls.push(url);
      const rows = url.includes('/PinForecast?')
        ? [{ pinId: 1, checkedAt: '2026-11-20T00:00:00Z' }, { pinId: 2, checkedAt: '2026-11-27T00:00:00Z' }]
        : url.includes('polymarket') ? [pin(1, '2026-11-29'), pin(2, '2026-11-30'), pin(3, '2027-03-01'), pin(4, '2026-12-31'), pin(6, '2026-12-01')] : [];
      return new Response(JSON.stringify({ rows, total: rows.length }));
    });
    const result = await prodForecastCandidates(2, 3, [6], now);
    expect(result.candidates.map((c) => c.id)).toEqual([4, 3]);
    expect(result.remaining).toBe(1);
    expect(urls.every((u) => u.startsWith('https://prod.example/api/admin/db/'))).toBe(true);
  });

  it('saves on the production id and reads it back', async () => {
    useProd();
    const calls: string[] = [];
    let stored: unknown = null;
    vi.stubGlobal('fetch', async (url: string, init: any) => {
      calls.push(`${init.method} ${url.replace('https://prod.example', '')}`);
      if (init.method === 'PUT') stored = JSON.parse(init.body);
      const body = url.endsWith('/forecast') ? stored : url.endsWith('/5') ? market : { id: 9, title: 'Talks', sourceUrl: 'https://news.example/talks' };
      return new Response(JSON.stringify(body));
    });
    const result = await saveProdForecast(5, forecast);
    expect(result.evidencePins.map((p) => p.id)).toEqual([9]);
    expect(calls).toEqual(['GET /api/pins/5', 'GET /api/pins/9', 'PUT /api/pins/5/forecast', 'GET /api/pins/5/forecast']);
    expect(productionWrite).toHaveBeenCalledTimes(1);
  });

  it('writes nothing for a pin that is not a market, or evidence that is not there', async () => {
    useProd();
    vi.stubGlobal('fetch', async (url: string) => (url.endsWith('/9')
      ? new Response('Not Found', { status: 404 })
      : new Response(JSON.stringify(url.endsWith('/5') ? market : { id: 6, title: 'News', sourceUrl: 'https://news.example/a' }))));
    await expect(saveProdForecast(6, forecast)).rejects.toThrow(/not a Polymarket or Kalshi pin/);
    await expect(saveProdForecast(5, forecast)).rejects.toThrow(/Evidence pin 9 is not on production/);
    expect(productionWrite).not.toHaveBeenCalled();
  });

  it('copies a call here under local ids, leaving out evidence with no single match', async () => {
    vi.mocked(db.query).mockImplementation((async (_sql: string, [url]: unknown[]) => (url === market.sourceUrl ? [{ id: 50 }] : [{ id: 70 }, { id: 71 }])) as never);
    const copy = await localForecastCopy(market, [{ id: 9, title: 'Talks', sourceUrl: 'https://news.example/talks' }], forecast);
    expect(copy).toEqual({ pinId: 50, forecast: { ...forecast, evidence: [] } });
  });
});

